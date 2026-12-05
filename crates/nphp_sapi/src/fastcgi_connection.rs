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
    FCGI_AUTHORIZER, FCGI_BEGIN_REQUEST, FCGI_FILTER, FCGI_GET_VALUES, FCGI_GET_VALUES_RESULT,
    FCGI_KEEP_CONN, FCGI_PARAMS, FCGI_RESPONDER, FCGI_STDERR, FCGI_STDIN, FCGI_STDOUT,
    FastCgiRecord, append_end_request, append_name_value, append_record, parse_name_value_items,
    read_record,
};
use crate::locale_state::restore_start_locale;
use crate::read_pacing::{PacedStream, PacingSetting, ReadPacing};
use crate::response_channel::{OUTPUT_BUFFER_SIZE, ResponseChannel, ResponseHead, ResponseSink};
use crate::worker_pool::{ConnectionStream, JobEnd, WorkerState};

/// Serves the requests of one connection.
pub fn serve_fastcgi_connection(
    connection_stream: ConnectionStream,
    gateway_context: &GatewayContext,
    worker_state: &mut WorkerState,
) -> JobEnd {
    let fastcgi_limit = gateway_context.fastcgi_limit;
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
            // A kept connection waits for its next request as long as the
            // web server keeps it (php-fpm's children do).
            let mut pacing_setting = fastcgi_limit.pacing_setting;
            if is_waiting_idle {
                pacing_setting.idle_timeout = None;
            }
            let mut paced_stream = PacedStream::create_stream(&mut *stream_guard, pacing_setting);
            read_incoming_request(
                &mut paced_stream,
                gateway_context.worker_count,
                &fastcgi_limit,
            )
        };
        if is_waiting_idle {
            worker_state.pool_control.leave_idle_wait(connection_fd);
        }
        is_first_request = false;
        connection_stream.borrow().set_read_timeout(None);
        let Some(incoming_request) = incoming_request else {
            return JobEnd::Done;
        };
        if incoming_request.is_body_too_large {
            answer_body_too_large(
                &mut connection_stream.borrow_mut(),
                incoming_request.request_id,
            );
            close_gracefully(&connection_stream);
            return JobEnd::Done;
        }
        if incoming_request.is_keeping_connection {
            connection_stream.borrow().set_no_delay();
        }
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
                nphp_ext_api::nphp_runtime::allocation_counter::read_reported_peak_size()
                    .unwrap_or(0),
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

/// nphp's limits on what a FastCGI client sends (php-fpm has none of
/// its own: the web server in front sets them, as nginx's
/// `client_max_body_size`). They keep a hostile or broken client from
/// taking a worker's memory or time.
#[derive(Debug, Clone, Copy)]
pub struct FastCgiLimit {
    /// The most bytes of `FCGI_PARAMS` content in one request (1 MiB):
    /// past it the connection is closed, as for a malformed request.
    pub max_param_size: usize,
    /// The largest body (`--max-body-size`, 512 MiB by default): a larger
    /// one is answered `413 Request Entity Too Large` without running the
    /// script, and the connection is closed.
    pub max_body_size: usize,
    /// How long a client may take to send a request.
    pub pacing_setting: PacingSetting,
}

impl Default for FastCgiLimit {
    fn default() -> Self {
        Self {
            max_param_size: DEFAULT_MAX_PARAM_SIZE,
            max_body_size: DEFAULT_MAX_BODY_SIZE,
            pacing_setting: PacingSetting {
                // php-src gives a new connection 5 seconds to start sending.
                idle_timeout: Some(std::time::Duration::from_secs(5)),
                head_timeout: std::time::Duration::from_secs(60),
                body_timeout: std::time::Duration::from_secs(60),
            },
        }
    }
}

/// [`FastCgiLimit::max_param_size`]'s default.
pub const DEFAULT_MAX_PARAM_SIZE: usize = 1024 * 1024;
/// [`FastCgiLimit::max_body_size`]'s default.
pub const DEFAULT_MAX_BODY_SIZE: usize = 512 * 1024 * 1024;

/// A request as read.
pub struct IncomingRequest {
    pub request_id: u16,
    pub is_keeping_connection: bool,
    /// The body was larger than [`FastCgiLimit::max_body_size`]: the
    /// request is answered 413 and the rest of the body isn't read.
    pub is_body_too_large: bool,
    pub gateway_request: GatewayRequest,
}

/// Reads the next request (php-src's `fcgi_read_request()`), answering
/// `FCGI_GET_VALUES` on the way (`worker_count` is `FCGI_MAX_CONNS`).
/// `None` when the connection is closed, too slow, or sends something
/// php-src wouldn't accept or past [`FastCgiLimit`].
pub fn read_incoming_request<StreamType: Read + Write + ReadPacing>(
    connection_stream: &mut StreamType,
    worker_count: usize,
    fastcgi_limit: &FastCgiLimit,
) -> Option<IncomingRequest> {
    loop {
        let mut first_record = read_record(connection_stream).ok()??;
        connection_stream.begin_head_phase();
        // Empty `FCGI_STDIN` records before a request are skipped.
        while first_record.record_type == FCGI_STDIN && first_record.content_bytes.is_empty() {
            first_record = read_record(connection_stream).ok()??;
        }
        match first_record.record_type {
            FCGI_BEGIN_REQUEST if first_record.content_bytes.len() == 8 => {
                return read_request_body(connection_stream, &first_record, fastcgi_limit);
            }
            FCGI_GET_VALUES => {
                answer_get_values(connection_stream, &first_record, worker_count)?;
            }
            _ => return None,
        }
    }
}

fn read_request_body<StreamType: Read + ReadPacing>(
    connection_stream: &mut StreamType,
    begin_record: &FastCgiRecord,
    fastcgi_limit: &FastCgiLimit,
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
    let mut parameter_environment = ParameterEnvironment::default();
    parameter_environment.set_value(b"FCGI_ROLE", Some(role_name));
    let make_request = |parameter_environment, request_body, is_body_too_large| IncomingRequest {
        request_id: begin_record.request_id,
        is_keeping_connection,
        is_body_too_large,
        gateway_request: GatewayRequest {
            parameter_environment,
            request_body,
            script_override: None,
            query_override: None,
            standard_input_code: None,
            is_changing_dir: true,
        },
    };
    let mut param_size = 0usize;
    let mut first_stdin_record = None;
    loop {
        let parameter_record = read_record(connection_stream).ok()??;
        if parameter_record.record_type != FCGI_PARAMS || parameter_record.content_bytes.is_empty()
        {
            if parameter_record.record_type == FCGI_STDIN {
                // The body starts without the empty `FCGI_PARAMS` record.
                first_stdin_record = Some(parameter_record);
            }
            break;
        }
        param_size += parameter_record.content_bytes.len();
        if param_size > fastcgi_limit.max_param_size {
            return None;
        }
        for (parameter_name, parameter_value) in
            parse_name_value_items(&parameter_record.content_bytes)?
        {
            parameter_environment.set_value(&parameter_name, Some(&parameter_value));
        }
    }
    connection_stream.begin_body_phase();
    // A body announced larger than the limit isn't read at all.
    let announced_size = parameter_environment
        .find_value(b"CONTENT_LENGTH")
        .and_then(|length_bytes| std::str::from_utf8(length_bytes).ok())
        .and_then(|length_text| length_text.trim().parse::<u64>().ok())
        .unwrap_or(0);
    if announced_size > fastcgi_limit.max_body_size as u64 {
        return Some(make_request(parameter_environment, Vec::new(), true));
    }
    let mut request_body = Vec::new();
    let is_body_complete = match first_stdin_record {
        // An empty first `FCGI_STDIN` record ends an empty body.
        Some(stdin_record) if stdin_record.content_bytes.is_empty() => true,
        Some(stdin_record) => {
            request_body = stdin_record.content_bytes;
            false
        }
        None => false,
    };
    if !is_body_complete {
        let is_within_limit = read_stdin_rest(connection_stream, &mut request_body, fastcgi_limit)?;
        if !is_within_limit {
            return Some(make_request(parameter_environment, Vec::new(), true));
        }
    }
    Some(make_request(parameter_environment, request_body, false))
}

/// Reads `FCGI_STDIN` records until the empty one: `Some(false)` when the
/// body grew past the limit (the rest isn't read). An aborted request
/// (`FCGI_ABORT_REQUEST`) or another record ends the connection.
fn read_stdin_rest<StreamType: Read>(
    connection_stream: &mut StreamType,
    request_body: &mut Vec<u8>,
    fastcgi_limit: &FastCgiLimit,
) -> Option<bool> {
    loop {
        if request_body.len() > fastcgi_limit.max_body_size {
            return Some(false);
        }
        let stdin_record = read_record(connection_stream).ok()??;
        match stdin_record.record_type {
            FCGI_STDIN if stdin_record.content_bytes.is_empty() => {
                return Some(request_body.len() <= fastcgi_limit.max_body_size);
            }
            FCGI_STDIN => request_body.extend_from_slice(&stdin_record.content_bytes),
            _ => return None,
        }
    }
}

/// `FCGI_GET_VALUES`: the asked variables php-src knows, in the order
/// asked (php-src's `fcgi_mgmt_vars`).
fn answer_get_values<StreamType: Write>(
    connection_stream: &mut StreamType,
    values_record: &FastCgiRecord,
    worker_count: usize,
) -> Option<()> {
    let asked_items = parse_name_value_items(&values_record.content_bytes)?;
    let worker_text = worker_count.to_string();
    let mut answer_bytes = Vec::new();
    // php-src walks its hash list, newest first.
    let mut seen_names: std::collections::HashSet<&[u8]> = std::collections::HashSet::new();
    for (asked_name, _) in asked_items.iter().rev() {
        if !seen_names.insert(asked_name.as_slice()) {
            continue;
        }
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

/// The answer to a body over [`FastCgiLimit::max_body_size`]: what nginx
/// answers past its `client_max_body_size`, with a line for the web
/// server's error log.
fn answer_body_too_large(connection_stream: &mut ConnectionStream, request_id: u16) {
    let mut record_bytes = Vec::new();
    append_record(
        &mut record_bytes,
        FCGI_STDERR,
        request_id,
        b"Request body larger than the server's limit (nphp fpm --max-body-size)",
    );
    append_record(
        &mut record_bytes,
        FCGI_STDOUT,
        request_id,
        b"Status: 413 Request Entity Too Large\r\nContent-type: text/html; charset=UTF-8\r\n\r\nRequest Entity Too Large",
    );
    append_end_request(&mut record_bytes, request_id, 0);
    let _ = connection_stream.write_all(&record_bytes);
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
