//! One FastCGI connection of `nphp fpm`, and the requests on it: the
//! FastCGI side of php-fpm's `fpm_main.c` and php-src's `main/fastcgi.c`.
//!
//! A request arrives as `FCGI_BEGIN_REQUEST`, `FCGI_PARAMS` records (the
//! CGI variables, ending with an empty one) and `FCGI_STDIN` records (the
//! body, ending with an empty one). The answer is `FCGI_STDOUT` records
//! (the CGI headers, then the body), `FCGI_STDERR` records for what is
//! logged, and `FCGI_END_REQUEST`. As php-fpm does:
//!
//! - one request at a time per connection (no multiplexing:
//!   `FCGI_MPXS_CONNS` is 0); with `FCGI_KEEP_CONN` the connection stays
//!   open for the next request, else it is closed after the answer;
//! - `FCGI_GET_VALUES` is answered with `FCGI_MAX_CONNS`, `FCGI_MAX_REQS`
//!   and `FCGI_MPXS_CONNS`;
//! - the script's path is worked out from `SCRIPT_FILENAME`, `PATH_INFO`,
//!   `SCRIPT_NAME` and `DOCUMENT_ROOT` with `cgi.fix_pathinfo` (php-fpm's
//!   `init_request_info()`), so nginx's standard `fastcgi_params` work;
//!   `$_SERVER` is the worker's environment, then the parameters (in
//!   php-fpm's order), then `PHP_SELF`;
//! - output is sent as it is written (8 KiB at a time, and at `flush()`);
//!   the headers go first, with `Status:` when the code isn't 200;
//! - `fastcgi_finish_request()` ends the response and the script goes on.

use std::cell::{Cell, RefCell};
use std::io::{Read, Write};
use std::rc::Rc;

use nphp_ext_api::sapi_request::{
    SapiConnection, SapiConnectionHandle, SapiRequest, SapiResponse, SapiState,
};
use nphp_ext_api::{
    ArrayKey, ExtensionModule, NativeContext, NativeHandler, NativeResult, PhpArray, PhpString,
    PhpValue,
};
use nphp_syntax::PhpVersion;
use nphp_vm::{VmSetting, run_script, unit_cache};

use crate::fastcgi_record::{
    FCGI_ABORT_REQUEST, FCGI_AUTHORIZER, FCGI_BEGIN_REQUEST, FCGI_FILTER, FCGI_GET_VALUES,
    FCGI_GET_VALUES_RESULT, FCGI_KEEP_CONN, FCGI_PARAMS, FCGI_RESPONDER, FCGI_STDERR, FCGI_STDIN,
    FCGI_STDOUT, FastCgiRecord, append_end_request, append_name_value, append_record,
    parse_name_value_items, read_record,
};
use crate::run_command::{PrepareFailure, ScriptSource, prepare_script};

/// The `cgi-fcgi` module php-fpm adds: `fastcgi_finish_request()`,
/// `apache_request_headers()` (and `getallheaders()`) and
/// `fpm_get_status()`.
pub static FPM_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "cgi-fcgi",
    extension_version: "8.5.13",
    stub_source: include_str!("fpm_main.stub.php"),
    function_items: FPM_FUNCTION_ITEMS,
    method_items: &[],
    class_items: &[],
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

/// A function only the server's own tests use (`NPHP_FPM_TEST_HOOKS=1`):
/// `nphp_fpm_test_panic()` makes the worker's Rust code panic, to check
/// that the server and its other requests carry on.
pub static FPM_TEST_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "nphp-fpm-test",
    extension_version: "8.5.13",
    stub_source: "<?php\nfunction nphp_fpm_test_panic(): void {}\n",
    function_items: &[("nphp_fpm_test_panic", run_test_panic)],
    method_items: &[],
    class_items: &[],
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

const FPM_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("fastcgi_finish_request", run_fastcgi_finish_request),
    ("apache_request_headers", run_apache_request_headers),
    ("getallheaders", run_apache_request_headers),
    ("fpm_get_status", run_fpm_get_status),
];

/// The size of php-src's FastCGI output buffer: output is sent when this
/// much is waiting.
const OUTPUT_BUFFER_SIZE: usize = 8 * 1024;

/// What the pool gives every request.
pub struct PoolContext {
    pub pool_name: String,
    pub worker_count: usize,
    /// The worker's environment (`clear_env` and `env[...]`).
    pub environment_items: Vec<(Vec<u8>, Vec<u8>)>,
    /// `security.limit_extensions`.
    pub limit_extension_items: Vec<String>,
}

/// A connection to the web server.
pub enum ConnectionStream {
    Tcp(std::net::TcpStream),
    Unix(std::os::unix::net::UnixStream),
}

impl ConnectionStream {
    fn shut_write(&self) {
        let _ = match self {
            ConnectionStream::Tcp(tcp_stream) => tcp_stream.shutdown(std::net::Shutdown::Write),
            ConnectionStream::Unix(unix_stream) => unix_stream.shutdown(std::net::Shutdown::Write),
        };
    }

    fn set_read_timeout(&self, read_timeout: Option<std::time::Duration>) {
        let _ = match self {
            ConnectionStream::Tcp(tcp_stream) => tcp_stream.set_read_timeout(read_timeout),
            ConnectionStream::Unix(unix_stream) => unix_stream.set_read_timeout(read_timeout),
        };
    }
}

impl Read for ConnectionStream {
    fn read(&mut self, read_buffer: &mut [u8]) -> std::io::Result<usize> {
        match self {
            ConnectionStream::Tcp(tcp_stream) => tcp_stream.read(read_buffer),
            ConnectionStream::Unix(unix_stream) => unix_stream.read(read_buffer),
        }
    }
}

impl Write for ConnectionStream {
    fn write(&mut self, write_bytes: &[u8]) -> std::io::Result<usize> {
        match self {
            ConnectionStream::Tcp(tcp_stream) => tcp_stream.write(write_bytes),
            ConnectionStream::Unix(unix_stream) => unix_stream.write(write_bytes),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            ConnectionStream::Tcp(tcp_stream) => tcp_stream.flush(),
            ConnectionStream::Unix(unix_stream) => unix_stream.flush(),
        }
    }
}

/// How a connection ended.
pub enum ConnectionEnd {
    /// Closed after its requests.
    Closed,
    /// The worker reached `pm.max_requests`.
    WorkerRetired,
}

/// A worker's state across its requests.
pub struct WorkerState {
    pub served_count: usize,
    pub max_request_count: usize,
    /// The setting every request starts from (extensions, php.ini, `-d`
    /// and the pool's `php_value`).
    pub base_setting: VmSetting,
    /// The file-creation mask the worker started with, given back after
    /// each request (`umask()` changes it for the request only).
    pub start_umask: libc::mode_t,
}

/// Serves the requests of one connection.
pub fn serve_connection(
    connection_stream: ConnectionStream,
    pool_context: &PoolContext,
    worker_state: &mut WorkerState,
) -> ConnectionEnd {
    // php-src gives a new connection 5 seconds to start sending.
    connection_stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
    let connection_stream = Rc::new(RefCell::new(connection_stream));
    loop {
        let incoming_request = {
            let mut stream_guard = connection_stream.borrow_mut();
            read_incoming_request(&mut stream_guard, pool_context)
        };
        connection_stream.borrow().set_read_timeout(None);
        let Some(incoming_request) = incoming_request else {
            return ConnectionEnd::Closed;
        };
        let is_keeping = incoming_request.is_keeping_connection;
        // The response state holds the channel (for the engine's
        // functions); the channel only refers back to it, so both go when
        // the request ends, even when a panic ends it.
        let sapi_response = Rc::new(RefCell::new(SapiResponse::default()));
        let response_channel = Rc::new(ResponseChannel {
            connection_stream: connection_stream.clone(),
            request_id: incoming_request.request_id,
            stdout_bytes: RefCell::new(Vec::new()),
            is_ended: Cell::new(false),
            is_aborted: Cell::new(false),
            is_ignoring_abort: Cell::new(false),
            has_logged: Cell::new(false),
            is_keeping_connection: is_keeping,
            sapi_response: Rc::downgrade(&sapi_response),
        });
        run_fastcgi_request(
            &incoming_request,
            &response_channel,
            pool_context,
            worker_state,
        );
        response_channel.end_response(0);
        // The file mask a script set was for its request only.
        // SAFETY: umask() changes only this worker's file-system
        // attributes.
        unsafe {
            libc::umask(worker_state.start_umask);
        }
        restore_start_locale();
        worker_state.served_count += 1;
        let is_retiring = worker_state.max_request_count > 0
            && worker_state.served_count >= worker_state.max_request_count;
        if !is_keeping || response_channel.is_aborted.get() || is_retiring {
            close_gracefully(&connection_stream);
            return if is_retiring {
                ConnectionEnd::WorkerRetired
            } else {
                ConnectionEnd::Closed
            };
        }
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
    parameter_environment: ParameterEnvironment,
    request_body: Vec<u8>,
}

/// Reads the next request (php-src's `fcgi_read_request()`), answering
/// `FCGI_GET_VALUES` on the way. `None` when the connection is closed or
/// sends something php-fpm wouldn't accept.
fn read_incoming_request(
    connection_stream: &mut ConnectionStream,
    pool_context: &PoolContext,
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
                answer_get_values(connection_stream, &first_record, pool_context)?;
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
    if let ConnectionStream::Tcp(tcp_stream) = connection_stream
        && is_keeping_connection
    {
        let _ = tcp_stream.set_nodelay(true);
    }
    let mut parameter_environment = ParameterEnvironment::default();
    parameter_environment.set_value(b"FCGI_ROLE", Some(role_name));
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
                return Some(IncomingRequest {
                    request_id: begin_record.request_id,
                    is_keeping_connection,
                    parameter_environment,
                    request_body,
                });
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
    Some(IncomingRequest {
        request_id: begin_record.request_id,
        is_keeping_connection,
        parameter_environment,
        request_body,
    })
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

/// `FCGI_GET_VALUES`: the asked variables php-fpm knows, in the order
/// asked (php-src's `fcgi_mgmt_vars`).
fn answer_get_values(
    connection_stream: &mut ConnectionStream,
    values_record: &FastCgiRecord,
    pool_context: &PoolContext,
) -> Option<()> {
    let asked_items = parse_name_value_items(&values_record.content_bytes)?;
    let worker_text = pool_context.worker_count.to_string();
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

/// php-src's `fcgi_hash` of a request's parameters: a name keeps its
/// place when set again; a removed one leaves its place empty; a new one
/// goes after the others. `$_SERVER` lists them newest first.
#[derive(Default)]
struct ParameterEnvironment {
    entry_items: Vec<(Vec<u8>, Option<Vec<u8>>)>,
}

impl ParameterEnvironment {
    fn find_value(&self, entry_name: &[u8]) -> Option<&[u8]> {
        self.entry_items
            .iter()
            .find(|(item_name, item_value)| item_name == entry_name && item_value.is_some())
            .and_then(|(_, item_value)| item_value.as_deref())
    }

    fn find_owned(&self, entry_name: &[u8]) -> Option<Vec<u8>> {
        self.find_value(entry_name).map(<[u8]>::to_vec)
    }

    /// php-src's `FCGI_PUTENV()`: `None` removes.
    fn set_value(&mut self, entry_name: &[u8], entry_value: Option<&[u8]>) {
        let existing_entry = self
            .entry_items
            .iter_mut()
            .find(|(item_name, item_value)| item_name == entry_name && item_value.is_some());
        match (existing_entry, entry_value) {
            (Some(existing_entry), Some(entry_value)) => {
                existing_entry.1 = Some(entry_value.to_vec())
            }
            (Some(existing_entry), None) => existing_entry.1 = None,
            (None, Some(entry_value)) => self
                .entry_items
                .push((entry_name.to_vec(), Some(entry_value.to_vec()))),
            (None, None) => {}
        }
    }

    /// The parameters as `$_SERVER` lists them: newest first, values cut
    /// at a NUL byte (php-src reads them as C strings).
    fn collect_listed_items(&self) -> Vec<(Vec<u8>, Vec<u8>)> {
        self.entry_items
            .iter()
            .rev()
            .filter_map(|(item_name, item_value)| {
                let item_value = item_value.as_ref()?;
                Some((cut_at_nul(item_name), cut_at_nul(item_value)))
            })
            .collect()
    }
}

fn cut_at_nul(text_bytes: &[u8]) -> Vec<u8> {
    text_bytes[..text_bytes
        .iter()
        .position(|text_byte| *text_byte == 0)
        .unwrap_or(text_bytes.len())]
        .to_vec()
}

/// What php-fpm's `init_request_info()` works out.
struct RequestInfo {
    /// The script to run (`SG(request_info).path_translated`).
    path_translated: Option<Vec<u8>>,
    /// `SG(request_info).request_uri`: the script's name, for `PHP_SELF`.
    request_uri: Option<Vec<u8>>,
    request_method: Option<Vec<u8>>,
    query_string: Vec<u8>,
    content_type: Vec<u8>,
    response_code: i64,
}

/// php-src's `is_valid_path()`: no `..` path segment.
fn is_valid_path(path_bytes: &[u8]) -> bool {
    !path_bytes
        .split(|path_byte| *path_byte == b'/' || *path_byte == b'\\')
        .any(|path_segment| path_segment == b"..")
}

fn is_regular_file(path_bytes: &[u8]) -> bool {
    use std::os::unix::ffi::OsStrExt;
    std::fs::metadata(std::ffi::OsStr::from_bytes(path_bytes))
        .is_ok_and(|file_metadata| file_metadata.is_file())
}

fn has_real_path(path_bytes: &[u8]) -> bool {
    use std::os::unix::ffi::OsStrExt;
    std::fs::canonicalize(std::ffi::OsStr::from_bytes(path_bytes)).is_ok()
}

/// php-src's `php_raw_url_decode()`.
fn decode_raw_url(encoded_bytes: &[u8]) -> Vec<u8> {
    let mut decoded_bytes = Vec::with_capacity(encoded_bytes.len());
    let mut byte_index = 0;
    while byte_index < encoded_bytes.len() {
        if encoded_bytes[byte_index] == b'%'
            && byte_index + 2 < encoded_bytes.len()
            && let (Some(high_digit), Some(low_digit)) = (
                (encoded_bytes[byte_index + 1] as char).to_digit(16),
                (encoded_bytes[byte_index + 2] as char).to_digit(16),
            )
        {
            decoded_bytes.push((high_digit * 16 + low_digit) as u8);
            byte_index += 3;
            continue;
        }
        decoded_bytes.push(encoded_bytes[byte_index]);
        byte_index += 1;
    }
    decoded_bytes
}

/// php-fpm's `init_request_info()`: the script's path and name, worked
/// out from the CGI variables as `cgi.fix_pathinfo` says (the variables
/// it corrects are changed in `parameter_environment`, keeping the
/// originals as `ORIG_*`).
fn init_request_info(
    parameter_environment: &mut ParameterEnvironment,
    is_fixing_pathinfo: bool,
    is_discarding_path: bool,
    document_root_setting: Option<&[u8]>,
) -> RequestInfo {
    let mut request_info = RequestInfo {
        path_translated: None,
        request_uri: None,
        request_method: parameter_environment.find_owned(b"REQUEST_METHOD"),
        query_string: Vec::new(),
        content_type: Vec::new(),
        response_code: 200,
    };
    let mut env_script_filename = parameter_environment.find_owned(b"SCRIPT_FILENAME");
    let env_path_translated = parameter_environment.find_owned(b"PATH_TRANSLATED");
    let mut script_path_translated = env_script_filename
        .clone()
        .or_else(|| env_path_translated.clone());
    let Some(mut translated_path) = script_path_translated.take() else {
        return request_info;
    };
    let mut env_path_info = parameter_environment.find_owned(b"PATH_INFO");
    let mut env_script_name = parameter_environment.find_owned(b"SCRIPT_NAME");
    let mut is_path_info_changed = false;
    // The IIS hack: its PATH_INFO starts with SCRIPT_NAME.
    if let (Some(server_software), Some(script_name), Some(path_info)) = (
        parameter_environment.find_owned(b"SERVER_SOFTWARE"),
        env_script_name.as_ref(),
        env_path_info.clone(),
    ) && server_software.starts_with(b"Microsoft-IIS")
        && path_info.starts_with(script_name)
    {
        parameter_environment.set_value(b"ORIG_PATH_INFO", Some(&path_info));
        let rest_info = path_info[script_name.len()..].to_vec();
        env_path_info = (!rest_info.is_empty()).then_some(rest_info);
        parameter_environment.set_value(b"PATH_INFO", env_path_info.as_deref());
        is_path_info_changed = true;
    }
    // Apache's mod_proxy_fcgi: `proxy:fcgi://host:port/path?query`.
    let mut is_apache_proxy = false;
    if let Some(script_filename) = env_script_filename.clone() {
        for proxy_prefix in [&b"proxy:fcgi://"[..], b"proxy:balancer://"] {
            let current_filename = env_script_filename
                .clone()
                .unwrap_or(script_filename.clone());
            if current_filename.len() >= proxy_prefix.len()
                && current_filename[..proxy_prefix.len()].eq_ignore_ascii_case(proxy_prefix)
            {
                let mut new_filename = current_filename.clone();
                if let Some(slash_offset) = current_filename[proxy_prefix.len()..]
                    .iter()
                    .position(|path_byte| *path_byte == b'/')
                {
                    new_filename = current_filename[proxy_prefix.len() + slash_offset..].to_vec();
                    is_apache_proxy = true;
                }
                if let Some(query_index) =
                    new_filename.iter().position(|path_byte| *path_byte == b'?')
                {
                    new_filename.truncate(query_index);
                }
                parameter_environment.set_value(b"SCRIPT_FILENAME", Some(&new_filename));
                env_script_filename = Some(new_filename);
            }
        }
        if is_apache_proxy && let Some(script_filename) = &env_script_filename {
            let decoded_filename = decode_raw_url(script_filename);
            parameter_environment.set_value(b"SCRIPT_FILENAME", Some(&decoded_filename));
            env_script_filename = Some(decoded_filename);
        }
        if let Some(script_filename) = &env_script_filename {
            translated_path = script_filename.clone();
        }
    }
    if is_fixing_pathinfo {
        let env_redirect_url = parameter_environment.find_owned(b"REDIRECT_URL");
        let mut env_document_root = parameter_environment.find_owned(b"DOCUMENT_ROOT");
        let orig_path_translated = env_path_translated.clone();
        let orig_path_info = env_path_info.clone();
        let orig_script_name = env_script_name.clone();
        let orig_script_filename = env_script_filename.clone();
        let mut is_script_name_changed = false;
        if env_document_root.is_none()
            && let Some(document_root) =
                document_root_setting.filter(|root_bytes| !root_bytes.is_empty())
        {
            parameter_environment.set_value(b"DOCUMENT_ROOT", Some(document_root));
            env_document_root = Some(document_root.to_vec());
        }
        if !is_apache_proxy
            && let (Some(path_translated), Some(redirect_url)) =
                (&env_path_translated, &env_redirect_url)
            && *path_translated != translated_path
        {
            translated_path = path_translated.clone();
            env_script_name = Some(redirect_url.clone());
            is_script_name_changed = true;
        }
        if !translated_path.is_empty()
            && (translated_path.ends_with(b"/") || !has_real_path(&translated_path))
        {
            // The file doesn't exist: look for the script by cutting
            // `/...` off the end (`/info.php/test`).
            let full_length = translated_path.len();
            let mut base_path = translated_path.clone();
            let mut is_found = false;
            loop {
                let slash_index = base_path
                    .iter()
                    .rposition(|path_byte| *path_byte == b'/')
                    .or_else(|| base_path.iter().rposition(|path_byte| *path_byte == b'\\'));
                let Some(slash_index) = slash_index else {
                    break;
                };
                base_path.truncate(slash_index);
                if !is_regular_file(&base_path) {
                    continue;
                }
                is_found = true;
                let stripped_length = full_length - base_path.len();
                let path_info_length = env_path_info.as_ref().map_or(0, Vec::len);
                let (new_path_info, is_new_path_info) = if is_apache_proxy {
                    let new_path_info = translated_path[base_path.len()..].to_vec();
                    let is_new = stripped_length != 0
                        && orig_path_info
                            .as_ref()
                            .is_none_or(|orig_info| *orig_info != new_path_info);
                    (Some(new_path_info), is_new)
                } else {
                    match &env_path_info {
                        Some(path_info) if path_info_length > stripped_length => {
                            let info_offset = path_info_length - stripped_length;
                            (
                                Some(path_info[info_offset..].to_vec()),
                                info_offset != 0 || is_path_info_changed,
                            )
                        }
                        _ => (None, false),
                    }
                };
                if is_new_path_info && let Some(new_path_info) = &new_path_info {
                    if let Some(orig_info) = &orig_path_info {
                        parameter_environment.set_value(b"ORIG_PATH_INFO", Some(orig_info));
                        let current_info = env_path_info.clone().unwrap_or_default();
                        let script_part = if current_info.ends_with(new_path_info) {
                            current_info[..current_info.len() - new_path_info.len()].to_vec()
                        } else {
                            current_info
                        };
                        if orig_script_name
                            .as_ref()
                            .is_none_or(|orig_name| *orig_name != script_part)
                        {
                            if let Some(orig_name) = &orig_script_name {
                                parameter_environment
                                    .set_value(b"ORIG_SCRIPT_NAME", Some(orig_name));
                            }
                            parameter_environment.set_value(b"SCRIPT_NAME", Some(&script_part));
                            request_info.request_uri = Some(script_part);
                        } else {
                            request_info.request_uri = orig_script_name.clone();
                        }
                    } else if is_apache_proxy
                        && let Some(script_name) = &env_script_name
                        && script_name.len() > stripped_length
                        && script_name.ends_with(new_path_info)
                    {
                        if let Some(orig_name) = &orig_script_name {
                            parameter_environment.set_value(b"ORIG_SCRIPT_NAME", Some(orig_name));
                        }
                        let cut_name =
                            script_name[..script_name.len() - new_path_info.len()].to_vec();
                        parameter_environment.set_value(b"SCRIPT_NAME", Some(&cut_name));
                        request_info.request_uri = Some(cut_name);
                    }
                    parameter_environment.set_value(b"PATH_INFO", Some(new_path_info));
                    env_path_info = Some(new_path_info.clone());
                }
                if orig_script_filename
                    .as_ref()
                    .is_none_or(|orig_filename| *orig_filename != base_path)
                {
                    if let Some(orig_filename) = &orig_script_filename {
                        parameter_environment
                            .set_value(b"ORIG_SCRIPT_FILENAME", Some(orig_filename));
                    }
                    parameter_environment.set_value(b"SCRIPT_FILENAME", Some(&base_path));
                }
                translated_path = base_path.clone();
                // PATH_TRANSLATED = DOCUMENT_ROOT + PATH_INFO, or the
                // script's path without SCRIPT_NAME, plus PATH_INFO.
                let path_info_bytes = env_path_info.clone().unwrap_or_default();
                let new_translated = if let Some(document_root) = &env_document_root {
                    let mut root_bytes = document_root.clone();
                    if root_bytes.ends_with(b"/") {
                        root_bytes.pop();
                    }
                    root_bytes.extend_from_slice(&path_info_bytes);
                    Some(root_bytes)
                } else if let Some(script_name) = &env_script_name
                    && nphp_ext_api::sapi_request::find_bytes(&base_path, script_name, 0).is_some()
                {
                    let mut prefix_bytes =
                        base_path[..base_path.len() - script_name.len()].to_vec();
                    prefix_bytes.extend_from_slice(&path_info_bytes);
                    Some(prefix_bytes)
                } else {
                    None
                };
                if let Some(new_translated) = new_translated {
                    if let Some(orig_translated) = &orig_path_translated {
                        parameter_environment
                            .set_value(b"ORIG_PATH_TRANSLATED", Some(orig_translated));
                    }
                    parameter_environment.set_value(b"PATH_TRANSLATED", Some(&new_translated));
                }
                break;
            }
            if !is_found {
                if let Some(orig_filename) = &orig_script_filename {
                    parameter_environment.set_value(b"ORIG_SCRIPT_FILENAME", Some(orig_filename));
                }
                parameter_environment.set_value(b"SCRIPT_FILENAME", None);
                translated_path.clear();
                request_info.response_code = 404;
            }
            if request_info.request_uri.is_none() {
                if orig_script_name != env_script_name {
                    if let Some(orig_name) = &orig_script_name {
                        parameter_environment.set_value(b"ORIG_SCRIPT_NAME", Some(orig_name));
                    }
                    parameter_environment.set_value(b"SCRIPT_NAME", env_script_name.as_deref());
                }
                request_info.request_uri = env_script_name.clone();
            }
            if !is_found {
                request_info.query_string = parameter_environment
                    .find_owned(b"QUERY_STRING")
                    .unwrap_or_default();
                request_info.content_type = parameter_environment
                    .find_owned(b"CONTENT_TYPE")
                    .unwrap_or_default();
                return request_info;
            }
        } else {
            if orig_script_filename
                .as_ref()
                .is_none_or(|orig_filename| *orig_filename != translated_path)
            {
                if let Some(orig_filename) = &orig_script_filename {
                    parameter_environment.set_value(b"ORIG_SCRIPT_FILENAME", Some(orig_filename));
                }
                parameter_environment.set_value(b"SCRIPT_FILENAME", Some(&translated_path));
            }
            if !is_apache_proxy && env_redirect_url.is_some() {
                if let Some(orig_info) = &orig_path_info {
                    parameter_environment.set_value(b"ORIG_PATH_INFO", Some(orig_info));
                    parameter_environment.set_value(b"PATH_INFO", None);
                }
                if let Some(orig_translated) = &orig_path_translated {
                    parameter_environment.set_value(b"ORIG_PATH_TRANSLATED", Some(orig_translated));
                    parameter_environment.set_value(b"PATH_TRANSLATED", None);
                }
            }
            if is_script_name_changed {
                if let Some(orig_name) = &orig_script_name {
                    parameter_environment.set_value(b"ORIG_SCRIPT_NAME", Some(orig_name));
                }
                parameter_environment.set_value(b"SCRIPT_NAME", env_script_name.as_deref());
            }
            request_info.request_uri = env_script_name.clone();
        }
    } else {
        request_info.request_uri = env_path_info.clone().or_else(|| env_script_name.clone());
        if !is_discarding_path && let Some(path_translated) = &env_path_translated {
            translated_path = path_translated.clone();
        }
    }
    if is_valid_path(&translated_path) && !translated_path.is_empty() {
        request_info.path_translated = Some(cut_at_nul(&translated_path));
    }
    request_info.query_string = parameter_environment
        .find_owned(b"QUERY_STRING")
        .unwrap_or_default();
    request_info.content_type = parameter_environment
        .find_owned(b"CONTENT_TYPE")
        .unwrap_or_default();
    request_info
}

/// The response of one request, going to the connection as it is
/// written.
struct ResponseChannel {
    connection_stream: Rc<RefCell<ConnectionStream>>,
    request_id: u16,
    /// Output waiting to be sent (php-src's 8 KiB `out_buf`).
    stdout_bytes: RefCell<Vec<u8>>,
    /// `FCGI_END_REQUEST` was sent (`fastcgi_finish_request()`).
    is_ended: Cell<bool>,
    is_aborted: Cell<bool>,
    is_ignoring_abort: Cell<bool>,
    /// Whether a message went to the error stream (the next one is
    /// joined with `; `).
    has_logged: Cell<bool>,
    is_keeping_connection: bool,
    sapi_response: std::rc::Weak<RefCell<SapiResponse>>,
}

impl ResponseChannel {
    /// The request's response state (made by [`serve_connection`], which
    /// keeps it for the whole request).
    fn find_response_state(&self) -> Rc<RefCell<SapiResponse>> {
        self.sapi_response.upgrade().unwrap_or_default()
    }

    /// php-fpm's `sapi_cgi_send_headers()`: `Status:` first when the
    /// code isn't 200 (and no `Status:` header was set), then the headers
    /// in order, then the default content type.
    fn send_headers(&self) {
        let response_state = self.find_response_state();
        let mut sapi_response = response_state.borrow_mut();
        if sapi_response.are_headers_sent {
            return;
        }
        sapi_response.are_headers_sent = true;
        let response_code = sapi_response.response_code.unwrap_or(200);
        let mut header_bytes = Vec::new();
        let is_status_header = |header_line: &Vec<u8>| {
            header_line.len() > 7 && header_line[..7].eq_ignore_ascii_case(b"status:")
        };
        let mut is_status_sent = false;
        if response_code != 200 && !sapi_response.header_items.iter().any(is_status_header) {
            match find_status_text(response_code) {
                Some(status_text) => header_bytes.extend_from_slice(
                    format!("Status: {response_code} {status_text}\r\n").as_bytes(),
                ),
                None => header_bytes
                    .extend_from_slice(format!("Status: {response_code}\r\n").as_bytes()),
            }
            is_status_sent = true;
        }
        let mut has_content_type = false;
        for header_line in &sapi_response.header_items {
            if header_line.is_empty() {
                continue;
            }
            let is_content_type =
                header_line.len() > 13 && header_line[..13].eq_ignore_ascii_case(b"content-type:");
            has_content_type |= is_content_type;
            if is_status_header(header_line) {
                if is_status_sent {
                    continue;
                }
                is_status_sent = true;
            } else if response_code == 304 && is_content_type {
                continue;
            }
            header_bytes.extend_from_slice(header_line);
            header_bytes.extend_from_slice(b"\r\n");
        }
        if !has_content_type && response_code != 304 {
            header_bytes.extend_from_slice(b"Content-type: text/html; charset=UTF-8\r\n");
        }
        header_bytes.extend_from_slice(b"\r\n");
        drop(sapi_response);
        let mut stdout_bytes = self.stdout_bytes.borrow_mut();
        let mut joined_bytes = header_bytes;
        joined_bytes.extend_from_slice(&stdout_bytes);
        *stdout_bytes = joined_bytes;
    }

    /// Sends the waiting output as `FCGI_STDOUT` records, and
    /// `extra_bytes` (other records) after it.
    fn send_waiting_output(&self, extra_bytes: &[u8]) -> bool {
        let stdout_bytes = std::mem::take(&mut *self.stdout_bytes.borrow_mut());
        let mut record_bytes = Vec::new();
        if !stdout_bytes.is_empty() {
            append_record(
                &mut record_bytes,
                FCGI_STDOUT,
                self.request_id,
                &stdout_bytes,
            );
        }
        record_bytes.extend_from_slice(extra_bytes);
        if record_bytes.is_empty() || self.is_aborted.get() {
            return !self.is_aborted.get();
        }
        let is_sent = {
            let mut stream_guard = self.connection_stream.borrow_mut();
            stream_guard.write_all(&record_bytes).is_ok() && stream_guard.flush().is_ok()
        };
        if !is_sent {
            self.is_aborted.set(true);
        }
        is_sent
    }

    /// php-src's `fcgi_end()`: the headers and the rest of the output,
    /// then `FCGI_END_REQUEST`. False when it was already sent.
    fn end_response(&self, app_status: u32) -> bool {
        if self.is_ended.replace(true) {
            return false;
        }
        self.send_headers();
        let mut end_bytes = Vec::new();
        append_end_request(&mut end_bytes, self.request_id, app_status);
        self.send_waiting_output(&end_bytes);
        true
    }
}

impl SapiConnection for ResponseChannel {
    fn finish_response(&self) -> bool {
        if !self.end_response(0) {
            return false;
        }
        if !self.is_keeping_connection {
            self.connection_stream.borrow().shut_write();
        }
        true
    }

    fn is_connection_aborted(&self) -> bool {
        self.is_aborted.get()
    }

    fn set_ignore_user_abort(&self, is_ignored: bool) {
        self.is_ignoring_abort.set(is_ignored);
    }

    /// php-fpm's `sapi_cgi_log_message()`: `PHP message: ...` on the
    /// error stream.
    fn write_log_message(&self, message_text: &str) {
        self.write_error_stream(&format!("PHP message: {message_text}"));
    }
}

impl ResponseChannel {
    /// php-fpm's `sapi_cgi_log_fastcgi()`: a message on the FastCGI error
    /// stream (the web server logs it), joined to the previous one with
    /// `; `.
    fn write_error_stream(&self, message_text: &str) {
        if self.is_ended.get() || message_text.is_empty() {
            return;
        }
        let mut message_bytes = Vec::new();
        if self.has_logged.replace(true) {
            message_bytes.extend_from_slice(b"; ");
        }
        message_bytes.extend_from_slice(message_text.as_bytes());
        let mut record_bytes = Vec::new();
        append_record(
            &mut record_bytes,
            FCGI_STDERR,
            self.request_id,
            &message_bytes,
        );
        self.send_waiting_output(&record_bytes);
    }
}

/// What the script writes: the response body.
struct ResponseWriter {
    response_channel: Rc<ResponseChannel>,
}

impl Write for ResponseWriter {
    fn write(&mut self, write_bytes: &[u8]) -> std::io::Result<usize> {
        let response_channel = &self.response_channel;
        if response_channel.is_ended.get() || write_bytes.is_empty() {
            return Ok(write_bytes.len());
        }
        if response_channel.is_aborted.get() {
            return self.report_abort(write_bytes.len());
        }
        response_channel.send_headers();
        response_channel
            .stdout_bytes
            .borrow_mut()
            .extend_from_slice(write_bytes);
        if response_channel.stdout_bytes.borrow().len() >= OUTPUT_BUFFER_SIZE
            && !response_channel.send_waiting_output(&[])
        {
            return self.report_abort(write_bytes.len());
        }
        Ok(write_bytes.len())
    }

    /// `flush()`: the headers and what is waiting go now.
    fn flush(&mut self) -> std::io::Result<()> {
        let response_channel = &self.response_channel;
        if response_channel.is_ended.get() {
            return Ok(());
        }
        response_channel.send_headers();
        if !response_channel.send_waiting_output(&[]) {
            return self.report_abort(0).map(|_| ());
        }
        Ok(())
    }
}

impl ResponseWriter {
    /// php-src's `php_handle_aborted_connection()`: the client is gone;
    /// unless `ignore_user_abort` is on, the script stops.
    fn report_abort(&self, written_size: usize) -> std::io::Result<usize> {
        if self.response_channel.is_ignoring_abort.get() {
            return Ok(written_size);
        }
        Err(std::io::ErrorKind::BrokenPipe.into())
    }
}

/// php-src's `http_status_map` (the text of a `Status:` line).
fn find_status_text(status_code: i64) -> Option<&'static str> {
    let status_text = crate::cli_server::find_status_text(status_code);
    (status_text != "Unknown Status Code").then_some(status_text)
}

/// Runs one request: works out the script, then runs it with the
/// request's variables, the response going to the connection.
fn run_fastcgi_request(
    incoming_request: &IncomingRequest,
    response_channel: &Rc<ResponseChannel>,
    pool_context: &PoolContext,
    worker_state: &WorkerState,
) {
    let base_setting = &worker_state.base_setting;
    let read_flag = |setting_name: &str, default_value: bool| {
        base_setting
            .configured_ini_items
            .iter()
            .rev()
            .find(|(configured_name, _)| configured_name == setting_name)
            .map_or(default_value, |(_, configured_value)| {
                !matches!(
                    configured_value.trim().to_ascii_lowercase().as_str(),
                    "0" | "" | "off" | "no" | "false" | "none"
                )
            })
    };
    let is_fixing_pathinfo = read_flag("cgi.fix_pathinfo", true);
    let is_discarding_path = read_flag("cgi.discard_path", false);
    let document_root_setting = base_setting
        .configured_ini_items
        .iter()
        .rev()
        .find(|(configured_name, _)| configured_name == "doc_root")
        .map(|(_, configured_value)| configured_value.as_bytes().to_vec());
    let mut parameter_environment = ParameterEnvironment {
        entry_items: incoming_request.parameter_environment.entry_items.clone(),
    };
    let request_info = init_request_info(
        &mut parameter_environment,
        is_fixing_pathinfo,
        is_discarding_path,
        document_root_setting.as_deref(),
    );
    let mut vm_setting = base_setting.clone();
    // PHP_VALUE and PHP_ADMIN_VALUE: settings for this request, one per
    // line.
    for value_name in [&b"PHP_VALUE"[..], b"PHP_ADMIN_VALUE"] {
        if let Some(setting_lines) = parameter_environment.find_value(value_name) {
            for setting_line in String::from_utf8_lossy(setting_lines).lines() {
                if let Some((setting_name, setting_value)) = setting_line.split_once('=') {
                    let setting_value = setting_value.trim().trim_matches('"');
                    vm_setting.apply_ini_setting(setting_name.trim(), setting_value);
                }
            }
        }
    }
    let is_expose_php = vm_setting
        .configured_ini_items
        .iter()
        .rev()
        .find(|(setting_name, _)| setting_name == "expose_php")
        .is_none_or(|(_, setting_value)| {
            !matches!(
                setting_value.trim().to_ascii_lowercase().as_str(),
                "0" | "" | "off" | "no" | "false" | "none"
            )
        });
    {
        let response_state = response_channel.find_response_state();
        let mut sapi_response = response_state.borrow_mut();
        sapi_response.response_code = Some(request_info.response_code);
        sapi_response.sapi_connection =
            SapiConnectionHandle(Some(response_channel.clone() as Rc<dyn SapiConnection>));
        // A body over `post_max_size` is reported while php-src reads it
        // (`sapi_activate()`), before `X-Powered-By` is added: a shown
        // warning sends the headers without it.
        let is_warning_shown_early = request_info.request_method.as_deref() == Some(b"POST")
            && is_body_over_limit(&vm_setting, incoming_request.request_body.len())
            && vm_setting.error_display != nphp_vm::error_output::ErrorDisplay::Hidden;
        if is_expose_php && !is_warning_shown_early {
            sapi_response
                .header_items
                .push(b"X-Powered-By: PHP/8.5.13".to_vec());
        }
    }
    let Some(request_method) = request_info.request_method.clone() else {
        // Not an HTTP request: the empty answer.
        return;
    };
    let mut writer = ResponseWriter {
        response_channel: response_channel.clone(),
    };
    let Some(script_path) = request_info.path_translated.clone() else {
        response_channel.write_error_stream("Primary script unknown");
        response_channel
            .find_response_state()
            .borrow_mut()
            .response_code = Some(404);
        let _ = writer.write_all(b"File not found.\n");
        return;
    };
    let script_text = String::from_utf8_lossy(&script_path).into_owned();
    if !pool_context.limit_extension_items.is_empty()
        && !pool_context
            .limit_extension_items
            .iter()
            .any(|extension_text| script_text.ends_with(extension_text.as_str()))
    {
        response_channel.write_error_stream(&format!(
            "Access to the script '{script_text}' has been denied (see security.limit_extensions)"
        ));
        response_channel
            .find_response_state()
            .borrow_mut()
            .response_code = Some(403);
        let _ = writer.write_all(b"Access denied.\n");
        return;
    }
    let script_file_path = std::path::PathBuf::from(&script_text);
    let (cached_unit, file_stamp) = unit_cache::find_cached_unit(&script_file_path);
    let source_code = match cached_unit {
        Some(_) => Vec::new(),
        None => match std::fs::read(&script_file_path) {
            Ok(source_code) => source_code,
            Err(read_error) => {
                let is_denied = read_error.kind() == std::io::ErrorKind::PermissionDenied;
                response_channel.write_error_stream(&format!(
                    "Unable to open primary script: {script_text} ({})",
                    describe_os_error(&read_error)
                ));
                let response_state = response_channel.find_response_state();
                let mut sapi_response = response_state.borrow_mut();
                sapi_response.response_code = Some(if is_denied { 403 } else { 404 });
                drop(sapi_response);
                let _ = writer.write_all(if is_denied {
                    b"Access denied.\n"
                } else {
                    b"No input file specified.\n"
                });
                return;
            }
        },
    };
    vm_setting.sapi_request = build_sapi_request(
        &parameter_environment,
        &request_info,
        request_method,
        incoming_request,
        pool_context,
    );
    vm_setting.sapi_response = response_channel.find_response_state();
    // php-src's `php_execute_script()` runs a script from its own folder.
    if let Some(script_dir) = script_file_path.parent() {
        let _ = std::env::set_current_dir(script_dir);
    }
    nphp_ext_api::nphp_runtime::allocation_counter::reset_peak_size();
    let prepared_script = match cached_unit {
        Some(compiled_script) => Some(compiled_script),
        None => {
            let script_source = ScriptSource {
                source_code,
                script_path: script_text.clone(),
                skip_shebang: true,
            };
            match unit_cache::measure_unit_size(|| {
                prepare_script(
                    &script_source,
                    PhpVersion::LATEST_VERSION,
                    &vm_setting,
                    &script_text,
                    &mut writer,
                )
                .map(std::sync::Arc::new)
            }) {
                (Ok(compiled_script), unit_size) => {
                    if let Some(file_stamp) = file_stamp {
                        unit_cache::store_cached_unit(
                            &script_file_path,
                            file_stamp,
                            compiled_script.clone(),
                            unit_size,
                        );
                    }
                    Some(compiled_script)
                }
                (Err(PrepareFailure::Stopped(_)), _) => None,
            }
        }
    };
    if let Some(compiled_script) = prepared_script {
        let _ = run_script(compiled_script, &script_text, &vm_setting, &mut writer);
    }
    let _ = writer.flush();
    for uploaded_path in &response_channel
        .find_response_state()
        .borrow()
        .uploaded_path_items
    {
        use std::os::unix::ffi::OsStrExt;
        let _ = std::fs::remove_file(std::ffi::OsStr::from_bytes(uploaded_path));
    }
}

/// Whether a body of `body_size` bytes is over `post_max_size`.
fn is_body_over_limit(vm_setting: &VmSetting, body_size: usize) -> bool {
    let post_max_size = vm_setting
        .configured_ini_items
        .iter()
        .rev()
        .find(|(setting_name, _)| setting_name == "post_max_size")
        .map_or(8 * 1024 * 1024, |(_, setting_value)| {
            nphp_ext_api::ini_syntax::parse_quantity_with_error(setting_value.as_bytes(), false).0
        });
    post_max_size > 0 && body_size as i64 > post_max_size
}

/// The request for the engine: `$_SERVER` is the worker's environment,
/// the parameters (newest first) and `PHP_SELF` (php-fpm's
/// `sapi_cgi_register_variables()`), then the user and password of an
/// `Authorization: Basic` header.
fn build_sapi_request(
    parameter_environment: &ParameterEnvironment,
    request_info: &RequestInfo,
    request_method: Vec<u8>,
    incoming_request: &IncomingRequest,
    pool_context: &PoolContext,
) -> SapiRequest {
    let listed_items = parameter_environment.collect_listed_items();
    let mut server_items = pool_context.environment_items.clone();
    server_items.extend(listed_items.iter().cloned());
    let mut php_self = request_info.request_uri.clone().unwrap_or_default();
    if let Some(path_info) = parameter_environment.find_value(b"PATH_INFO") {
        php_self.extend_from_slice(&cut_at_nul(path_info));
    }
    server_items.push((b"PHP_SELF".to_vec(), php_self));
    if let Some(authorization_value) = parameter_environment.find_value(b"HTTP_AUTHORIZATION")
        && let Some((user_name, user_password)) = decode_basic_authorization(authorization_value)
    {
        server_items.push((b"PHP_AUTH_USER".to_vec(), user_name));
        server_items.push((b"PHP_AUTH_PW".to_vec(), user_password));
    }
    SapiRequest {
        sapi_name: "fpm-fcgi".to_string(),
        argv_items: Vec::new(),
        server_variable_items: server_items,
        query_string: request_info.query_string.clone(),
        cookie_header: parameter_environment
            .find_owned(b"HTTP_COOKIE")
            .unwrap_or_default(),
        content_type: request_info.content_type.clone(),
        request_method,
        request_body: incoming_request.request_body.clone(),
        upload_dir: None,
        sapi_environment_items: listed_items,
        process_environment_items: Some(pool_context.environment_items.clone()),
    }
}

/// php-src's `php_handle_auth_data()` for `Basic`: the user and the
/// password, base64-decoded.
fn decode_basic_authorization(authorization_value: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    if authorization_value.len() < 6 || !authorization_value[..6].eq_ignore_ascii_case(b"basic ") {
        return None;
    }
    let decoded_bytes = decode_base64(&authorization_value[6..])?;
    let colon_index = decoded_bytes
        .iter()
        .position(|decoded_byte| *decoded_byte == b':')?;
    Some((
        decoded_bytes[..colon_index].to_vec(),
        decoded_bytes[colon_index + 1..].to_vec(),
    ))
}

fn decode_base64(encoded_bytes: &[u8]) -> Option<Vec<u8>> {
    let mut decoded_bytes = Vec::new();
    let mut bit_buffer = 0u32;
    let mut bit_count = 0;
    for encoded_byte in encoded_bytes {
        let sextet_value = match encoded_byte {
            b'A'..=b'Z' => encoded_byte - b'A',
            b'a'..=b'z' => encoded_byte - b'a' + 26,
            b'0'..=b'9' => encoded_byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        bit_buffer = (bit_buffer << 6) | u32::from(sextet_value);
        bit_count += 6;
        if bit_count >= 8 {
            bit_count -= 8;
            decoded_bytes.push((bit_buffer >> bit_count) as u8);
        }
    }
    Some(decoded_bytes)
}

static START_LOCALE: std::sync::OnceLock<std::ffi::CString> = std::sync::OnceLock::new();

/// Notes the locale the server starts with (PHP's: `LC_CTYPE` is
/// `C.UTF-8`, the rest `C`), before the workers start.
pub fn remember_start_locale() {
    // SAFETY: the locale names are NUL-terminated; setlocale() with a null
    // name only reads.
    unsafe {
        if libc::setlocale(libc::LC_CTYPE, c"C.UTF-8".as_ptr()).is_null() {
            libc::setlocale(libc::LC_CTYPE, c"C".as_ptr());
        }
        let locale_pointer = libc::setlocale(libc::LC_ALL, std::ptr::null());
        if !locale_pointer.is_null() {
            let _ = START_LOCALE.set(std::ffi::CStr::from_ptr(locale_pointer).to_owned());
        }
    }
}

/// php-src's `basic_functions` request shutdown: a locale a script set
/// with `setlocale()` is undone. The C library's locale belongs to the
/// process, so while one request has changed it, requests running at the
/// same time on other workers see it too (nphp's own string functions
/// don't depend on it).
fn restore_start_locale() {
    let Some(start_locale) = START_LOCALE.get() else {
        return;
    };
    // SAFETY: as above.
    unsafe {
        let locale_pointer = libc::setlocale(libc::LC_ALL, std::ptr::null());
        if locale_pointer.is_null()
            || std::ffi::CStr::from_ptr(locale_pointer) != start_locale.as_c_str()
        {
            libc::setlocale(libc::LC_ALL, start_locale.as_ptr());
        }
    }
}

/// C's `strerror()` for an error: "Permission denied", without Rust's
/// "(os error 13)".
fn describe_os_error(io_error: &std::io::Error) -> String {
    let error_text = io_error.to_string();
    match error_text.find(" (os error") {
        Some(suffix_index) => error_text[..suffix_index].to_string(),
        None => error_text,
    }
}

fn find_response_channel(native_context: &mut dyn NativeContext) -> Option<Rc<dyn SapiConnection>> {
    native_context
        .get_extension_state()
        .get_state::<SapiState>()
        .sapi_response
        .borrow()
        .sapi_connection
        .0
        .clone()
}

/// `fastcgi_finish_request(): bool`: the output buffers are flushed, the
/// response is sent and ended, and the script goes on (its output goes
/// nowhere).
fn run_fastcgi_finish_request(native_context: &mut dyn NativeContext) -> NativeResult {
    let Some(sapi_connection) = find_response_channel(native_context) else {
        return Ok(PhpValue::Bool(false));
    };
    native_context.end_output_buffers();
    native_context.flush_standard_output();
    Ok(PhpValue::Bool(sapi_connection.finish_response()))
}

/// `apache_request_headers(): array`: the request's headers, from the
/// `HTTP_*` parameters (`HTTP_X_FOO` as `X-Foo`) and the content type and
/// length (php-src's `sapi_add_request_header()`).
fn run_apache_request_headers(native_context: &mut dyn NativeContext) -> NativeResult {
    let sapi_request = native_context
        .get_extension_state()
        .get_state::<SapiState>()
        .sapi_request
        .clone();
    let mut header_array = PhpArray::create_empty();
    for (variable_name, variable_value) in &sapi_request.sapi_environment_items {
        let header_name = if variable_name.len() > 5 && variable_name.starts_with(b"HTTP_") {
            let mut header_name = Vec::with_capacity(variable_name.len() - 5);
            let mut is_word_start = true;
            for name_byte in &variable_name[5..] {
                if *name_byte == b'_' {
                    header_name.push(b'-');
                    is_word_start = true;
                } else if is_word_start {
                    header_name.push(*name_byte);
                    is_word_start = false;
                } else {
                    header_name.push(name_byte.to_ascii_lowercase());
                }
            }
            header_name
        } else if variable_name == b"CONTENT_TYPE" {
            b"Content-Type".to_vec()
        } else if variable_name == b"CONTENT_LENGTH" {
            b"Content-Length".to_vec()
        } else {
            continue;
        };
        header_array.set_value(
            ArrayKey::create_from_string(PhpString::from(header_name)),
            PhpValue::String(PhpString::from(variable_value.as_slice())),
        );
    }
    Ok(PhpValue::Array(header_array))
}

/// `fpm_get_status(): array|false`: nphp has no status page yet.
fn run_fpm_get_status(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(false))
}

fn run_test_panic(_native_context: &mut dyn NativeContext) -> NativeResult {
    panic!("nphp_fpm_test_panic() was called");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_environment(entry_items: &[(&str, &str)]) -> ParameterEnvironment {
        let mut parameter_environment = ParameterEnvironment::default();
        for (entry_name, entry_value) in entry_items {
            parameter_environment.set_value(entry_name.as_bytes(), Some(entry_value.as_bytes()));
        }
        parameter_environment
    }

    #[test]
    fn check_path_info_is_split_off() {
        let root_dir = std::env::temp_dir().join(format!("nphp-fpm-info-{}", std::process::id()));
        std::fs::create_dir_all(&root_dir).unwrap();
        std::fs::write(root_dir.join("info.php"), "<?php").unwrap();
        let root_text = root_dir.display().to_string();
        let mut parameter_environment = make_environment(&[
            (
                "SCRIPT_FILENAME",
                &format!("{root_text}/info.php/test/more"),
            ),
            ("SCRIPT_NAME", "/info.php/test/more"),
            ("PATH_INFO", "/info.php/test/more"),
            ("DOCUMENT_ROOT", &root_text),
            ("REQUEST_METHOD", "GET"),
        ]);
        let request_info = init_request_info(&mut parameter_environment, true, false, None);
        assert_eq!(
            request_info.path_translated.as_deref(),
            Some(format!("{root_text}/info.php").as_bytes())
        );
        assert_eq!(request_info.request_uri.as_deref(), Some(&b"/info.php"[..]));
        assert_eq!(
            parameter_environment.find_value(b"PATH_INFO"),
            Some(&b"/test/more"[..])
        );
        assert_eq!(
            parameter_environment.find_value(b"ORIG_SCRIPT_FILENAME"),
            Some(format!("{root_text}/info.php/test/more").as_bytes())
        );
        std::fs::remove_dir_all(&root_dir).unwrap();
    }

    #[test]
    fn check_missing_script_and_dot_dot() {
        let mut parameter_environment = make_environment(&[
            ("SCRIPT_FILENAME", "/no/such/dir/x.php"),
            ("REQUEST_METHOD", "GET"),
        ]);
        let request_info = init_request_info(&mut parameter_environment, true, false, None);
        assert!(request_info.path_translated.is_none());
        assert_eq!(request_info.response_code, 404);
        assert!(!is_valid_path(b"/var/www/../etc/passwd"));
        assert!(is_valid_path(b"/var/www/a..b/c.php"));
    }

    #[test]
    fn check_basic_authorization() {
        assert_eq!(
            decode_basic_authorization(b"Basic dXNlcjpwYXNz"),
            Some((b"user".to_vec(), b"pass".to_vec()))
        );
        assert_eq!(decode_basic_authorization(b"Bearer abc"), None);
        assert_eq!(decode_basic_authorization(b"Basic !!!"), None);
    }
}
