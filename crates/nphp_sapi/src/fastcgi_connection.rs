//! One FastCGI connection, and the requests on it: php-src's
//! `main/fastcgi.c`, for `nphp fpm` and `nphp-cgi -b`.
//!
//! A request arrives as `FCGI_BEGIN_REQUEST`, `FCGI_PARAMS` records (the
//! CGI variables, ending with an empty one) and `FCGI_STDIN` records (the
//! body, ending with an empty one). The answer is `FCGI_STDOUT` records
//! (the CGI headers, then the body), `FCGI_STDERR` records for what is
//! logged, and `FCGI_END_REQUEST`. As php-src does:
//!
//! - one request at a time per connection (no multiplexing:
//!   `FCGI_MPXS_CONNS` is 0); with `FCGI_KEEP_CONN` the connection stays
//!   open for the next request, else it is closed after the answer;
//! - `FCGI_GET_VALUES` is answered with `FCGI_MAX_CONNS`, `FCGI_MAX_REQS`
//!   and `FCGI_MPXS_CONNS`;
//! - output is sent as it is written (8 KiB at a time, and at `flush()`);
//! - `fastcgi_finish_request()` ends the response and the script goes on.

use std::cell::RefCell;
use std::io::{Read, Write};
use std::rc::Rc;

use crate::cgi_gateway::{
    GatewayContext, GatewayKind, GatewayRequest, ParameterEnvironment, format_cgi_head,
    run_gateway_request,
};
use crate::fastcgi_record::{
    FCGI_ABORT_REQUEST, FCGI_AUTHORIZER, FCGI_BEGIN_REQUEST, FCGI_FILTER, FCGI_GET_VALUES,
    FCGI_GET_VALUES_RESULT, FCGI_KEEP_CONN, FCGI_PARAMS, FCGI_RESPONDER, FCGI_STDERR, FCGI_STDIN,
    FCGI_STDOUT, FastCgiRecord, append_end_request, append_name_value, append_record,
    parse_name_value_items, read_record,
};
use crate::locale_state::restore_start_locale;
use crate::response_channel::{OUTPUT_BUFFER_SIZE, ResponseChannel, ResponseHead, ResponseSink};
use crate::worker_pool::{ConnectionStream, JobEnd, WorkerState};

/// Serves the requests of one connection.
pub fn serve_fastcgi_connection(
    connection_stream: ConnectionStream,
    gateway_context: &GatewayContext,
    worker_state: &mut WorkerState,
) -> JobEnd {
    // php-src gives a new connection 5 seconds to start sending.
    connection_stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
    let client_address = connection_stream.describe_peer_ip();
    let connection_fd = connection_stream.get_raw_fd();
    let connection_stream = Rc::new(RefCell::new(connection_stream));
    let mut is_first_request = true;
    loop {
        // Waiting for the next request of a kept connection: a graceful
        // stop or reload ends the wait (php-fpm's children leave it on
        // `SIGQUIT`).
        let is_waiting_idle = !is_first_request;
        if is_waiting_idle && !worker_state.pool_control.enter_idle_wait(connection_fd) {
            close_gracefully(&connection_stream);
            return JobEnd::Done;
        }
        let incoming_request = {
            let mut stream_guard = connection_stream.borrow_mut();
            read_incoming_request(&mut stream_guard, gateway_context)
        };
        if is_waiting_idle {
            worker_state.pool_control.leave_idle_wait(connection_fd);
        }
        is_first_request = false;
        connection_stream.borrow().set_read_timeout(None);
        let Some(incoming_request) = incoming_request else {
            return JobEnd::Done;
        };
        if let Some(worker_slot) = &worker_state.worker_slot {
            worker_slot.begin_request();
        }
        let is_keeping = incoming_request.is_keeping_connection;
        let fastcgi_sink = FastCgiSink {
            connection_stream: connection_stream.clone(),
            request_id: incoming_request.request_id,
            has_logged: false,
            is_keeping_connection: is_keeping,
            is_logging_messages: gateway_context.gateway_kind == GatewayKind::ProcessManager
                || worker_state.is_fastcgi_logging,
            gateway_kind: gateway_context.gateway_kind,
        };
        let (response_channel, sapi_response) =
            ResponseChannel::create_channel(Box::new(fastcgi_sink), OUTPUT_BUFFER_SIZE);
        run_gateway_request(
            &incoming_request.gateway_request,
            &response_channel,
            gateway_context,
            &worker_state.base_setting,
            worker_state.worker_slot.as_deref(),
        );
        response_channel.end_response();
        let is_aborted = response_channel.is_aborted();
        if let Some(worker_slot) = &worker_state.worker_slot {
            let memory_peak = crate::server_scoreboard::round_memory_peak(
                nphp_ext_api::nphp_runtime::allocation_counter::read_peak_size().unwrap_or(0),
            );
            worker_slot.end_request(memory_peak);
            if let Some(pool_reporting) = &gateway_context.pool_reporting
                && let Some(access_setting) = &pool_reporting.access_setting
            {
                let sapi_state = sapi_response.borrow();
                write_access_line(
                    access_setting,
                    pool_reporting,
                    worker_slot,
                    &incoming_request.gateway_request.parameter_environment,
                    sapi_state.response_code.unwrap_or(200),
                    &sapi_state.header_items,
                    client_address.as_deref(),
                );
            }
        }
        // The response state holds the channel: both go now.
        drop(sapi_response);
        drop(response_channel);
        worker_state.finish_request();
        restore_start_locale();
        let is_retiring = worker_state.is_retiring();
        let is_stopping = worker_state.pool_control.is_stopping();
        if !is_keeping || is_aborted || is_retiring || is_stopping {
            close_gracefully(&connection_stream);
            return if is_retiring {
                JobEnd::WorkerRetired
            } else {
                JobEnd::Done
            };
        }
    }
}

/// php-fpm's `fpm_log_write()`: the request's line in the pool's access
/// log, unless `access.suppress_path[]` leaves it out.
fn write_access_line(
    access_setting: &crate::cgi_gateway::AccessSetting,
    pool_reporting: &crate::cgi_gateway::PoolReporting,
    worker_slot: &crate::server_scoreboard::WorkerSlot,
    parameter_environment: &crate::cgi_gateway::ParameterEnvironment,
    status_code: i64,
    header_items: &[Vec<u8>],
    client_address: Option<&str>,
) {
    let slot_state = worker_slot.read_state();
    let request_description = &slot_state.request_description;
    // php-fpm's `fpm_access_log_suppress()`.
    if request_description.query_string.is_empty()
        && matches!(request_description.request_method.as_str(), "GET" | "HEAD")
        && (200..=299).contains(&status_code)
        && request_description.content_length == 0
        && access_setting
            .suppress_path_items
            .contains(&request_description.request_uri)
    {
        return;
    }
    let find_parameter = |parameter_name: &str| {
        parameter_environment
            .find_value(parameter_name.as_bytes())
            .map(|parameter_value| {
                String::from_utf8_lossy(&crate::cgi_gateway::cut_at_nul(parameter_value))
                    .into_owned()
            })
    };
    let access_record = crate::access_log::AccessRecord {
        client_address,
        auth_user: &request_description.auth_user,
        request_method: &request_description.request_method,
        request_uri: &request_description.request_uri,
        query_string: &request_description.query_string,
        script_filename: &request_description.script_filename,
        status_code,
        content_length: request_description.content_length,
        accepted_epoch: slot_state.accepted_epoch,
        now_epoch: crate::server_scoreboard::read_epoch_seconds(),
        request_duration: slot_state.request_duration,
        request_memory: slot_state.request_memory,
        cpu_percent: crate::server_scoreboard::compute_cpu_percent(&slot_state),
        pool_name: &pool_reporting.pool_name,
        find_parameter: &find_parameter,
        header_items,
    };
    if let Ok(line_text) =
        crate::access_log::format_access_line(&access_setting.access_format, Some(&access_record))
    {
        access_setting.log_file.write_line(&line_text);
    }
}

/// php-src's `fcgi_close()` without force: no more writing, the rest of
/// what the web server sent is read and dropped, then the socket closes.
fn close_gracefully(connection_stream: &Rc<RefCell<ConnectionStream>>) {
    let mut stream_guard = connection_stream.borrow_mut();
    stream_guard.shut_write();
    stream_guard.set_read_timeout(Some(std::time::Duration::from_secs(1)));
    let mut drain_buffer = [0u8; 512];
    while matches!(stream_guard.read(&mut drain_buffer), Ok(read_size) if read_size > 0) {}
}

/// A request as read from the connection.
struct IncomingRequest {
    request_id: u16,
    is_keeping_connection: bool,
    gateway_request: GatewayRequest,
}

/// Reads the next request (php-src's `fcgi_read_request()`), answering
/// `FCGI_GET_VALUES` on the way. `None` when the connection is closed or
/// sends something php-src wouldn't accept.
fn read_incoming_request(
    connection_stream: &mut ConnectionStream,
    gateway_context: &GatewayContext,
) -> Option<IncomingRequest> {
    loop {
        let mut first_record = read_record(connection_stream).ok()??;
        // Empty `FCGI_STDIN` records before a request are skipped.
        while first_record.record_type == FCGI_STDIN && first_record.content_bytes.is_empty() {
            first_record = read_record(connection_stream).ok()??;
        }
        match first_record.record_type {
            FCGI_BEGIN_REQUEST if first_record.content_bytes.len() == 8 => {
                return read_request_body(connection_stream, &first_record);
            }
            FCGI_GET_VALUES => {
                answer_get_values(connection_stream, &first_record, gateway_context)?;
            }
            _ => return None,
        }
    }
}

fn read_request_body(
    connection_stream: &mut ConnectionStream,
    begin_record: &FastCgiRecord,
) -> Option<IncomingRequest> {
    let role_number =
        u16::from_be_bytes([begin_record.content_bytes[0], begin_record.content_bytes[1]]);
    let is_keeping_connection = begin_record.content_bytes[2] & FCGI_KEEP_CONN != 0;
    let role_name: &[u8] = match role_number {
        FCGI_RESPONDER => b"RESPONDER",
        FCGI_AUTHORIZER => b"AUTHORIZER",
        FCGI_FILTER => b"FILTER",
        _ => return None,
    };
    if is_keeping_connection {
        connection_stream.set_no_delay();
    }
    let mut parameter_environment = ParameterEnvironment::default();
    parameter_environment.set_value(b"FCGI_ROLE", Some(role_name));
    let make_request = |parameter_environment, request_body| IncomingRequest {
        request_id: begin_record.request_id,
        is_keeping_connection,
        gateway_request: GatewayRequest {
            parameter_environment,
            request_body,
            script_override: None,
            query_override: None,
            standard_input_code: None,
            is_changing_dir: true,
        },
    };
    loop {
        let parameter_record = read_record(connection_stream).ok()??;
        if parameter_record.record_type != FCGI_PARAMS || parameter_record.content_bytes.is_empty()
        {
            if parameter_record.record_type == FCGI_STDIN {
                // The body starts without the empty `FCGI_PARAMS` record.
                let mut request_body = parameter_record.content_bytes;
                if !request_body.is_empty() {
                    read_stdin_rest(connection_stream, &mut request_body)?;
                }
                return Some(make_request(parameter_environment, request_body));
            }
            break;
        }
        for (parameter_name, parameter_value) in
            parse_name_value_items(&parameter_record.content_bytes)?
        {
            parameter_environment.set_value(&parameter_name, Some(&parameter_value));
        }
    }
    let mut request_body = Vec::new();
    read_stdin_rest(connection_stream, &mut request_body)?;
    Some(make_request(parameter_environment, request_body))
}

/// Reads `FCGI_STDIN` records until the empty one. An aborted request
/// (`FCGI_ABORT_REQUEST`) or another record ends the connection.
fn read_stdin_rest(
    connection_stream: &mut ConnectionStream,
    request_body: &mut Vec<u8>,
) -> Option<()> {
    loop {
        let stdin_record = read_record(connection_stream).ok()??;
        match stdin_record.record_type {
            FCGI_STDIN if stdin_record.content_bytes.is_empty() => return Some(()),
            FCGI_STDIN => request_body.extend_from_slice(&stdin_record.content_bytes),
            FCGI_ABORT_REQUEST => return None,
            _ => return None,
        }
    }
}

/// `FCGI_GET_VALUES`: the asked variables php-src knows, in the order
/// asked (php-src's `fcgi_mgmt_vars`).
fn answer_get_values(
    connection_stream: &mut ConnectionStream,
    values_record: &FastCgiRecord,
    gateway_context: &GatewayContext,
) -> Option<()> {
    let asked_items = parse_name_value_items(&values_record.content_bytes)?;
    let worker_text = gateway_context.worker_count.to_string();
    let mut answer_bytes = Vec::new();
    // php-src walks its hash list, newest first.
    let mut seen_names: Vec<&[u8]> = Vec::new();
    for (asked_name, _) in asked_items.iter().rev() {
        if seen_names.contains(&asked_name.as_slice()) {
            continue;
        }
        seen_names.push(asked_name);
        let known_value: Option<&[u8]> = match asked_name.as_slice() {
            b"FCGI_MAX_CONNS" | b"FCGI_MAX_REQS" => Some(worker_text.as_bytes()),
            b"FCGI_MPXS_CONNS" => Some(b"0"),
            _ => None,
        };
        if let Some(known_value) = known_value {
            append_name_value(&mut answer_bytes, asked_name, known_value);
        }
    }
    let mut record_bytes = Vec::new();
    append_record(&mut record_bytes, FCGI_GET_VALUES_RESULT, 0, &answer_bytes);
    connection_stream.write_all(&record_bytes).ok()
}

/// A response as FastCGI records.
struct FastCgiSink {
    connection_stream: Rc<RefCell<ConnectionStream>>,
    request_id: u16,
    /// Whether a message went to the error stream (php-fpm joins the next
    /// one with `; `).
    has_logged: bool,
    is_keeping_connection: bool,
    /// php-fpm always sends the script's log messages to the web server;
    /// php-cgi with `fastcgi.logging` (on by default).
    is_logging_messages: bool,
    gateway_kind: GatewayKind,
}

impl FastCgiSink {
    fn write_records(&mut self, record_bytes: &[u8]) -> bool {
        if record_bytes.is_empty() {
            return true;
        }
        let mut stream_guard = self.connection_stream.borrow_mut();
        stream_guard.write_all(record_bytes).is_ok() && stream_guard.flush().is_ok()
    }
}

impl ResponseSink for FastCgiSink {
    fn send_output(
        &mut self,
        response_head: Option<&ResponseHead>,
        body_bytes: &[u8],
        is_last: bool,
    ) -> bool {
        let mut stdout_bytes = match response_head {
            Some(response_head) => format_cgi_head(response_head),
            None => Vec::new(),
        };
        stdout_bytes.extend_from_slice(body_bytes);
        let mut record_bytes = Vec::new();
        if !stdout_bytes.is_empty() {
            append_record(
                &mut record_bytes,
                FCGI_STDOUT,
                self.request_id,
                &stdout_bytes,
            );
        }
        if is_last {
            append_end_request(&mut record_bytes, self.request_id, 0);
        }
        self.write_records(&record_bytes)
    }

    /// php-fpm's `sapi_cgi_log_fastcgi()`: a message on the FastCGI error
    /// stream (the web server logs it), joined to the previous one with
    /// `; `.
    fn send_error_text(&mut self, error_text: &[u8]) -> bool {
        let mut message_bytes = Vec::new();
        if self.gateway_kind == GatewayKind::ProcessManager && self.has_logged {
            message_bytes.extend_from_slice(b"; ");
        }
        self.has_logged = true;
        message_bytes.extend_from_slice(error_text);
        let mut record_bytes = Vec::new();
        append_record(
            &mut record_bytes,
            FCGI_STDERR,
            self.request_id,
            &message_bytes,
        );
        self.write_records(&record_bytes)
    }

    /// php-fpm: `PHP message: ...` on the error stream; php-cgi: the
    /// message and a newline there (`fastcgi.logging`), else on standard
    /// error.
    fn send_log_message(&mut self, message_text: &str) {
        match self.gateway_kind {
            GatewayKind::ProcessManager => {
                self.send_error_text(format!("PHP message: {message_text}").as_bytes());
            }
            _ if self.is_logging_messages => {
                self.send_error_text(format!("{message_text}\n").as_bytes());
            }
            _ => {
                let _ = writeln!(std::io::stderr(), "{message_text}");
            }
        }
    }

    fn release_client(&mut self) {
        if !self.is_keeping_connection {
            self.connection_stream.borrow().shut_write();
        }
    }
}
