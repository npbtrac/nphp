//! `nphp -S <addr>:<port> [-t docroot] [router.php]`: PHP's built-in web
//! server (php-src's `sapi/cli/php_cli_server.c`).
//!
//! One process serves one request at a time over HTTP/1.1, closing the
//! connection after each response. A request for a `.php` file (or for a
//! folder with an `index.php`) runs that script with the request's
//! variables (`$_SERVER`, `$_GET`, `$_POST`, `$_COOKIE`, `$_FILES`,
//! `php://input`); another file is sent as it is, with the MIME type of
//! php-src's table. With a router script, every request runs the router
//! first, and the file is served only when the router returns `false`.
//! The log lines on standard error are PHP's.
//!
//! `nphp request -S ...` (the request runner for tests) answers a single
//! request read from standard input instead, writing the raw response to
//! standard output, with the same code and the same request variables.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use nphp_ext_api::sapi_request::{SapiRequest, SapiResponse};
use nphp_syntax::PhpVersion;
use nphp_vm::{VmSetting, run_script, unit_cache};

use crate::run_command::{PrepareFailure, ScriptSource, prepare_script};
use nphp_sapi::mime_type_map::find_mime_type;

/// The largest request head (request line and headers) read.
const MAX_HEAD_SIZE: usize = 64 * 1024;

/// The server's settings.
struct ServerContext {
    host_name: String,
    port_number: u16,
    document_root: PathBuf,
    router_path: Option<PathBuf>,
    vm_setting: VmSetting,
}

/// A parsed request.
struct HttpRequest {
    request_method: String,
    request_uri: String,
    protocol_version: (u32, u32),
    /// The headers in order, names as sent.
    header_items: Vec<(String, Vec<u8>)>,
    request_body: Vec<u8>,
}

impl HttpRequest {
    fn find_header(&self, header_name: &str) -> Option<&[u8]> {
        self.header_items
            .iter()
            .find(|(item_name, _)| item_name.eq_ignore_ascii_case(header_name))
            .map(|(_, header_value)| header_value.as_slice())
    }
}

/// Runs the server until it is stopped.
pub fn run_cli_server(
    server_address: &[u8],
    document_root: Option<&[u8]>,
    router_path: Option<&[u8]>,
    vm_setting: VmSetting,
    is_single_request: bool,
) -> ExitCode {
    let address_text = String::from_utf8_lossy(server_address).into_owned();
    let Some((host_name, port_number)) = parse_server_address(&address_text) else {
        eprintln!("Invalid address: {address_text}");
        return ExitCode::from(1);
    };
    let document_root = match document_root {
        Some(root_bytes) => {
            let root_text = String::from_utf8_lossy(root_bytes).into_owned();
            let root_path = PathBuf::from(&root_text);
            match std::fs::metadata(&root_path) {
                Err(_) => {
                    eprintln!("Directory {root_text} does not exist.");
                    return ExitCode::from(1);
                }
                Ok(root_metadata) if !root_metadata.is_dir() => {
                    eprintln!("{root_text} is not a directory.");
                    return ExitCode::from(1);
                }
                Ok(_) => std::fs::canonicalize(&root_path).unwrap_or(root_path),
            }
        }
        None => std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
    };
    let router_path = router_path.map(|router_bytes| {
        let router_path = PathBuf::from(String::from_utf8_lossy(router_bytes).into_owned());
        std::fs::canonicalize(&router_path).unwrap_or(router_path)
    });
    let bind_host = host_name
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    if is_single_request {
        let server_context = ServerContext {
            host_name: bind_host,
            port_number,
            document_root,
            router_path,
            vm_setting,
        };
        return answer_standard_input(&server_context);
    }
    let listener = match TcpListener::bind((bind_host.as_str(), port_number)) {
        Ok(listener) => listener,
        Err(bind_error) => {
            write_log_line(&format!(
                "Failed to listen on {host_name}:{port_number} (reason: {})",
                describe_bind_error(&bind_error)
            ));
            return ExitCode::from(1);
        }
    };
    let port_number = listener
        .local_addr()
        .map_or(port_number, |local_address| local_address.port());
    start_server_workers();
    // Every request of this process runs the same files: keep them
    // compiled, as OPcache does under `php -S` (only the `cli` server API
    // is left out by `opcache.enable_cli=0`).
    if unit_cache::is_cache_configured_on(&vm_setting.configured_ini_items) {
        unit_cache::enable_unit_cache_with(unit_cache::UnitCacheSetting::read_configured_setting(
            &vm_setting.configured_ini_items,
        ));
    }
    let is_ipv6 = bind_host.contains(':');
    write_log_line(&format!(
        "PHP 8.5.13 Development Server (http://{}{bind_host}{}:{port_number}) started",
        if is_ipv6 { "[" } else { "" },
        if is_ipv6 { "]" } else { "" },
    ));
    let server_context = ServerContext {
        host_name: bind_host,
        port_number,
        document_root,
        router_path,
        vm_setting,
    };
    for incoming_stream in listener.incoming() {
        let Ok(client_stream) = incoming_stream else {
            continue;
        };
        let client_address = client_stream
            .peer_addr()
            .map(|peer_address| peer_address.to_string())
            .unwrap_or_else(|_| "unknown".to_string());
        write_log_line(&format!("{client_address} Accepted"));
        serve_client(&server_context, client_stream, &client_address);
        write_log_line(&format!("{client_address} Closing"));
    }
    ExitCode::SUCCESS
}

/// php-src's `php_cli_server_startup_workers()`: with
/// `PHP_CLI_SERVER_WORKERS` above 1, that many child processes are forked
/// once the socket listens, and every process (this one too) accepts
/// requests on it, so a script can call its own server (WordPress's
/// loopback requests). A worker ends when the main process does.
fn start_server_workers() {
    let Some(worker_text) = std::env::var_os("PHP_CLI_SERVER_WORKERS") else {
        return;
    };
    let worker_text = worker_text.to_string_lossy();
    // ZEND_ATOL(): the leading digits, 0 when there are none.
    let trimmed_text = worker_text.trim_start();
    let digit_end = trimmed_text
        .char_indices()
        .find(|(char_index, digit_char)| {
            !(digit_char.is_ascii_digit() || (*char_index == 0 && matches!(digit_char, '-' | '+')))
        })
        .map_or(trimmed_text.len(), |(char_index, _)| char_index);
    let worker_count = trimmed_text[..digit_end].parse::<i64>().unwrap_or(0);
    if worker_count <= 1 {
        eprintln!("number of workers must be larger than 1");
        return;
    }
    // SAFETY: the process is single-threaded here, before any request
    // runs; a child only goes on with the same accept loop.
    let master_pid = unsafe { libc::getpid() };
    for _ in 0..worker_count {
        let fork_result = unsafe { libc::fork() };
        if fork_result < 0 {
            // No more forks allowed: work with what there is.
            return;
        }
        if fork_result == 0 {
            #[cfg(target_os = "linux")]
            unsafe {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            }
            if unsafe { libc::getppid() } != master_pid {
                std::process::exit(1);
            }
            return;
        }
    }
}

/// `nphp request`: answers the request on standard input, as if it came
/// from 127.0.0.1.
///
/// What the script writes to `php://stdout` goes to standard error, as a
/// server's own output goes to its log under `php -S`: standard output
/// carries only the response.
fn answer_standard_input(server_context: &ServerContext) -> ExitCode {
    use std::os::fd::FromRawFd;
    let client_address = "127.0.0.1:50000";
    let mut standard_input = std::io::stdin().lock();
    // SAFETY: duplicating and redirecting the process's own descriptors.
    let response_fd = unsafe { libc::dup(libc::STDOUT_FILENO) };
    if response_fd < 0 || unsafe { libc::dup2(libc::STDERR_FILENO, libc::STDOUT_FILENO) } < 0 {
        return ExitCode::from(1);
    }
    let response_bytes = match read_http_request(&mut standard_input) {
        Ok(Some(http_request)) => dispatch_request(server_context, &http_request, client_address),
        Ok(None) | Err(()) => build_error_page(server_context, None, 400, ""),
    };
    let _ = std::io::stdout().flush();
    // SAFETY: `response_fd` is the duplicate made above, owned here.
    let mut response_file = unsafe { std::fs::File::from_raw_fd(response_fd) };
    if response_file.write_all(&response_bytes).is_err() || response_file.flush().is_err() {
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

/// `expose_php`, as php.ini and `-d` set it (on by default).
fn is_expose_php(vm_setting: &VmSetting) -> bool {
    vm_setting
        .configured_ini_items
        .iter()
        .rev()
        .find(|(setting_name, _)| setting_name == "expose_php")
        .is_none_or(|(_, setting_value)| {
            !matches!(
                setting_value.trim().to_ascii_lowercase().as_str(),
                "0" | "" | "off" | "no" | "false" | "none"
            )
        })
}

/// `host:port`, `[v6]:port`.
fn parse_server_address(address_text: &str) -> Option<(String, u16)> {
    let (host_name, port_text) = if let Some(bracket_rest) = address_text.strip_prefix('[') {
        let (host_part, after_host) = bracket_rest.split_once(']')?;
        (format!("[{host_part}]"), after_host.strip_prefix(':')?)
    } else {
        let (host_part, port_part) = address_text.rsplit_once(':')?;
        (host_part.to_string(), port_part)
    };
    // Port 0 asks the system for a free port, as php's `-S` allows.
    let port_number = port_text.parse::<u16>().ok()?;
    if host_name.is_empty() {
        return None;
    }
    Some((host_name, port_number))
}

fn describe_bind_error(bind_error: &std::io::Error) -> String {
    match bind_error.kind() {
        std::io::ErrorKind::AddrInUse => "Address already in use".to_string(),
        std::io::ErrorKind::PermissionDenied => "Permission denied".to_string(),
        _ => bind_error.to_string(),
    }
}

/// `[Thu Dec  3 12:00:00 2026] message` on standard error.
fn write_log_line(message_text: &str) {
    eprintln!("[{}] {message_text}", format_log_time());
}

/// The local time as C's `asctime()` writes it.
fn format_log_time() -> String {
    let now_seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed_time| elapsed_time.as_secs() as libc::time_t)
        .unwrap_or(0);
    // SAFETY: localtime_r fills the zeroed struct; asctime_r writes at most
    // 26 bytes into the buffer.
    unsafe {
        let mut local_time: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now_seconds, &mut local_time).is_null() {
            return "unknown time, can't be fetched".to_string();
        }
        let mut time_buffer = [0 as libc::c_char; 52];
        if libc::asctime_r(&local_time, time_buffer.as_mut_ptr()).is_null() {
            return "unknown time, can't be fetched".to_string();
        }
        std::ffi::CStr::from_ptr(time_buffer.as_ptr())
            .to_string_lossy()
            .trim_end_matches('\n')
            .to_string()
    }
}

/// `Thu, 03 Dec 2026 12:00:00` (GMT), for the `Date` header.
fn format_http_date() -> String {
    let now_seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed_time| elapsed_time.as_secs() as libc::time_t)
        .unwrap_or(0);
    // SAFETY: gmtime_r fills the zeroed struct.
    let gmt_time = unsafe {
        let mut gmt_time: libc::tm = std::mem::zeroed();
        libc::gmtime_r(&now_seconds, &mut gmt_time);
        gmt_time
    };
    const DAY_NAME_ITEMS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTH_NAME_ITEMS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!(
        "{}, {:02} {} {} {:02}:{:02}:{:02}",
        DAY_NAME_ITEMS[gmt_time.tm_wday.clamp(0, 6) as usize],
        gmt_time.tm_mday,
        MONTH_NAME_ITEMS[gmt_time.tm_mon.clamp(0, 11) as usize],
        gmt_time.tm_year + 1900,
        gmt_time.tm_hour,
        gmt_time.tm_min,
        gmt_time.tm_sec
    )
}

/// Reads one request, answers it and closes the connection.
fn serve_client(
    server_context: &ServerContext,
    mut client_stream: TcpStream,
    client_address: &str,
) {
    let _ = client_stream.set_read_timeout(Some(std::time::Duration::from_secs(30)));
    let http_request = match read_http_request(&mut client_stream) {
        Ok(Some(http_request)) => http_request,
        Ok(None) => return,
        Err(()) => {
            let response_bytes = build_error_page(server_context, None, 400, "");
            let _ = client_stream.write_all(&response_bytes);
            write_log_line(&format!(
                "{client_address} Invalid request (Malformed HTTP request)"
            ));
            return;
        }
    };
    let response_bytes = dispatch_request(server_context, &http_request, client_address);
    let _ = client_stream.write_all(&response_bytes);
    let _ = client_stream.flush();
}

/// Reads the request head and its body (`Content-Length`). `Ok(None)`
/// when the client sent nothing.
fn read_http_request(client_stream: &mut dyn Read) -> Result<Option<HttpRequest>, ()> {
    let mut buffered_reader = BufReader::new(client_stream);
    let mut request_line = String::new();
    match buffered_reader.read_line(&mut request_line) {
        Ok(0) => return Ok(None),
        Ok(_) => {}
        Err(_) => return Ok(None),
    }
    let request_line = request_line.trim_end_matches(['\r', '\n']).to_string();
    let mut line_parts = request_line.split(' ');
    let request_method = line_parts.next().unwrap_or_default().to_string();
    let request_uri = line_parts.next().ok_or(())?.to_string();
    let protocol_text = line_parts.next().unwrap_or("HTTP/1.0");
    let protocol_version = protocol_text
        .strip_prefix("HTTP/")
        .and_then(|version_text| version_text.split_once('.'))
        .and_then(|(major_text, minor_text)| {
            Some((
                major_text.parse::<u32>().ok()?,
                minor_text.parse::<u32>().ok()?,
            ))
        })
        .ok_or(())?;
    if request_method.is_empty() || !request_uri.starts_with('/') && request_uri != "*" {
        return Err(());
    }
    let mut header_items = Vec::new();
    let mut head_size = request_line.len();
    loop {
        let mut header_line = Vec::new();
        match buffered_reader.read_until(b'\n', &mut header_line) {
            Ok(0) => break,
            Ok(line_size) => head_size += line_size,
            Err(_) => return Err(()),
        }
        if head_size > MAX_HEAD_SIZE {
            return Err(());
        }
        let header_line = header_line
            .strip_suffix(b"\n")
            .map(|line_bytes| line_bytes.strip_suffix(b"\r").unwrap_or(line_bytes))
            .unwrap_or(&header_line);
        if header_line.is_empty() {
            break;
        }
        let Some(colon_index) = header_line.iter().position(|line_byte| *line_byte == b':') else {
            return Err(());
        };
        let header_name = String::from_utf8_lossy(&header_line[..colon_index]).into_owned();
        let header_value = header_line[colon_index + 1..].trim_ascii().to_vec();
        header_items.push((header_name, header_value));
    }
    let content_length = header_items
        .iter()
        .find(|(header_name, _)| header_name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, header_value)| {
            String::from_utf8_lossy(header_value)
                .trim()
                .parse::<usize>()
                .ok()
        })
        .unwrap_or(0);
    let mut request_body = vec![0; content_length.min(512 * 1024 * 1024)];
    if !request_body.is_empty() && buffered_reader.read_exact(&mut request_body).is_err() {
        return Err(());
    }
    Ok(Some(HttpRequest {
        request_method,
        request_uri,
        protocol_version,
        header_items,
        request_body,
    }))
}

/// php-src's `normalize_vpath()`: the decoded path without `.`, `..` and
/// repeated slashes.
fn normalize_virtual_path(path_text: &str) -> String {
    let decoded_bytes = decode_raw_url(path_text.as_bytes());
    let decoded_text = String::from_utf8_lossy(&decoded_bytes).into_owned();
    let mut segment_items: Vec<&str> = Vec::new();
    for path_segment in decoded_text.split('/') {
        match path_segment {
            "" | "." => {}
            ".." => {
                segment_items.pop();
            }
            _ => segment_items.push(path_segment),
        }
    }
    let mut normalized_path = String::from("/");
    normalized_path.push_str(&segment_items.join("/"));
    if decoded_text.ends_with('/') && !segment_items.is_empty() {
        normalized_path.push('/');
    }
    normalized_path
}

/// `rawurldecode()`.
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

/// Where a request's path leads (php-src's
/// `php_cli_server_request_translate_vpath()`): the file (a folder's
/// `index.php` or `index.html`), the script's virtual path and the
/// path info after it.
struct TranslatedPath {
    file_path: Option<PathBuf>,
    virtual_path: String,
    path_info: Option<String>,
}

fn translate_virtual_path(document_root: &Path, virtual_path: &str) -> TranslatedPath {
    let mut current_path = virtual_path.trim_end_matches('/').to_string();
    let mut path_info = String::new();
    loop {
        let candidate_path = document_root.join(current_path.trim_start_matches('/'));
        if let Ok(candidate_metadata) = std::fs::metadata(&candidate_path) {
            if candidate_metadata.is_dir() {
                for index_name in ["index.php", "index.html"] {
                    let index_path = candidate_path.join(index_name);
                    if index_path.is_file() {
                        let mut index_virtual = current_path.clone();
                        index_virtual.push('/');
                        index_virtual.push_str(index_name);
                        return TranslatedPath {
                            file_path: Some(index_path),
                            virtual_path: index_virtual,
                            path_info: (!path_info.is_empty()).then_some(path_info),
                        };
                    }
                }
                return TranslatedPath {
                    file_path: None,
                    virtual_path: virtual_path.to_string(),
                    path_info: None,
                };
            }
            return TranslatedPath {
                file_path: Some(candidate_path),
                virtual_path: if current_path.is_empty() {
                    "/".to_string()
                } else {
                    current_path
                },
                path_info: (!path_info.is_empty()).then_some(path_info),
            };
        }
        match current_path.rfind('/') {
            Some(slash_index) if !current_path.is_empty() => {
                path_info = format!("{}{path_info}", &current_path[slash_index..]);
                current_path.truncate(slash_index);
            }
            _ => {
                return TranslatedPath {
                    file_path: None,
                    virtual_path: virtual_path.to_string(),
                    path_info: None,
                };
            }
        }
    }
}

/// Answers a request: a script, the router, or a static file.
fn dispatch_request(
    server_context: &ServerContext,
    http_request: &HttpRequest,
    client_address: &str,
) -> Vec<u8> {
    let (uri_path, query_string) = match http_request.request_uri.split_once('?') {
        Some((uri_path, query_string)) => (uri_path, Some(query_string)),
        None => (http_request.request_uri.as_str(), None),
    };
    let uri_path = uri_path.split('#').next().unwrap_or_default();
    let virtual_path = normalize_virtual_path(uri_path);
    let translated_path = translate_virtual_path(&server_context.document_root, &virtual_path);
    let file_extension = translated_path
        .file_path
        .as_ref()
        .and_then(|file_path| file_path.extension())
        .map(|file_extension| file_extension.to_string_lossy().into_owned())
        .unwrap_or_default();
    let is_script =
        translated_path.file_path.is_some() && file_extension.eq_ignore_ascii_case("php");
    if let Some(router_path) = &server_context.router_path {
        let script_request = ScriptRequest {
            http_request,
            query_string: query_string.unwrap_or_default(),
            translated_path: &translated_path,
            script_path: router_path,
            client_address,
        };
        let (response_bytes, is_declined, response_code) =
            run_request_script(server_context, &script_request, true);
        // PHP logs no line for a request the router answers.
        let _ = response_code;
        if !is_declined {
            return response_bytes;
        }
    }
    if is_script && let Some(script_path) = &translated_path.file_path {
        let script_request = ScriptRequest {
            http_request,
            query_string: query_string.unwrap_or_default(),
            translated_path: &translated_path,
            script_path,
            client_address,
        };
        let (response_bytes, _, response_code) =
            run_request_script(server_context, &script_request, false);
        log_response(client_address, response_code, http_request, None);
        return response_bytes;
    }
    send_static_file(
        server_context,
        http_request,
        &translated_path,
        &file_extension,
        client_address,
    )
}

/// A script to run for a request.
struct ScriptRequest<'request> {
    http_request: &'request HttpRequest,
    query_string: &'request str,
    translated_path: &'request TranslatedPath,
    script_path: &'request Path,
    client_address: &'request str,
}

/// Runs a script (or the router) for a request; returns the response,
/// whether a router declined it (returned `false`), and the status code.
fn run_request_script(
    server_context: &ServerContext,
    script_request: &ScriptRequest,
    is_router: bool,
) -> (Vec<u8>, bool, i64) {
    let http_request = script_request.http_request;
    let mut vm_setting = server_context.vm_setting.clone();
    vm_setting.sapi_request = build_sapi_request(server_context, script_request);
    let sapi_response = std::rc::Rc::new(std::cell::RefCell::new(SapiResponse {
        response_code: Some(200),
        header_items: if is_expose_php(&server_context.vm_setting) {
            vec![b"X-Powered-By: PHP/8.5.13".to_vec()]
        } else {
            Vec::new()
        },
        ..SapiResponse::default()
    }));
    vm_setting.sapi_response = sapi_response.clone();
    let script_text = script_request.script_path.display().to_string();
    let mut output_bytes = Vec::new();
    // A worker keeps compiled files between requests (see
    // `nphp_vm::unit_cache`).
    let (cached_unit, file_stamp) = unit_cache::find_cached_unit(script_request.script_path);
    let source_code = match cached_unit {
        Some(_) => Vec::new(),
        None => match std::fs::read(script_request.script_path) {
            Ok(source_code) => source_code,
            Err(_) => {
                return (
                    build_error_page(
                        server_context,
                        Some(http_request),
                        404,
                        &http_request.request_uri,
                    ),
                    false,
                    404,
                );
            }
        },
    };
    let script_source = ScriptSource {
        source_code,
        script_path: script_text.clone(),
        skip_shebang: true,
    };
    // A script runs from its own folder (not the router: its path may be
    // relative).
    let saved_dir = std::env::current_dir().ok();
    if !is_router && let Some(script_dir) = script_request.script_path.parent() {
        let _ = std::env::set_current_dir(script_dir);
    }
    let mut is_declined = false;
    let prepared_script = match cached_unit {
        Some(compiled_script) => Some(compiled_script),
        None => match unit_cache::measure_unit_size(|| {
            prepare_script(
                &script_source,
                PhpVersion::LATEST_VERSION,
                &vm_setting,
                &script_text,
                &mut output_bytes,
            )
            .map(std::sync::Arc::new)
        }) {
            (Ok(compiled_script), unit_size) => {
                if let Some(file_stamp) = file_stamp {
                    unit_cache::store_cached_unit(
                        script_request.script_path,
                        file_stamp,
                        compiled_script.clone(),
                        unit_size,
                    );
                }
                Some(compiled_script)
            }
            (Err(PrepareFailure::Stopped(_)), _) => None,
        },
    };
    if let Some(compiled_script) = prepared_script {
        let run_outcome = run_script(
            compiled_script,
            &script_text,
            &vm_setting,
            &mut output_bytes,
        );
        is_declined = is_router && run_outcome.returned_false;
    }
    if let Some(saved_dir) = saved_dir {
        let _ = std::env::set_current_dir(saved_dir);
    }
    for uploaded_path in &sapi_response.borrow().uploaded_path_items {
        use std::os::unix::ffi::OsStrExt;
        let _ = std::fs::remove_file(std::ffi::OsStr::from_bytes(uploaded_path));
    }
    if is_declined && output_bytes.is_empty() {
        return (Vec::new(), true, 200);
    }
    let response_state = sapi_response.borrow();
    let response_code = response_state.response_code.unwrap_or(200);
    let mut response_bytes = Vec::new();
    let status_line = format!(
        "HTTP/{}.{} {response_code} {}\r\n",
        http_request.protocol_version.0,
        http_request.protocol_version.1,
        find_status_text(response_code)
    );
    response_bytes.extend_from_slice(status_line.as_bytes());
    let has_date = response_state.header_items.iter().any(|header_line| {
        header_line.len() > 5 && header_line[..5].eq_ignore_ascii_case(b"date:")
    });
    append_essential_headers(server_context, http_request, !has_date, &mut response_bytes);
    let has_content_type = response_state.header_items.iter().any(|header_line| {
        header_line.len() >= 13 && header_line[..13].eq_ignore_ascii_case(b"content-type:")
    });
    for header_line in &response_state.header_items {
        response_bytes.extend_from_slice(header_line);
        response_bytes.extend_from_slice(b"\r\n");
    }
    if !has_content_type && response_code != 304 {
        response_bytes.extend_from_slice(b"Content-type: text/html; charset=UTF-8\r\n");
    }
    response_bytes.extend_from_slice(b"\r\n");
    if http_request.request_method != "HEAD" {
        response_bytes.extend_from_slice(&output_bytes);
    }
    (response_bytes, false, response_code)
}

/// The request's variables, as php-src's
/// `sapi_cli_server_register_variables()` makes them.
fn build_sapi_request(
    server_context: &ServerContext,
    script_request: &ScriptRequest,
) -> SapiRequest {
    let http_request = script_request.http_request;
    let translated_path = script_request.translated_path;
    let mut server_items: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    let mut add_item = |item_name: &str, item_value: &[u8]| {
        server_items.push((item_name.as_bytes().to_vec(), item_value.to_vec()));
    };
    add_item(
        "DOCUMENT_ROOT",
        server_context
            .document_root
            .display()
            .to_string()
            .as_bytes(),
    );
    let (remote_address, remote_port) = match script_request.client_address.rsplit_once(':') {
        Some((remote_address, remote_port)) => (
            remote_address.trim_start_matches('[').trim_end_matches(']'),
            remote_port,
        ),
        None => (script_request.client_address, ""),
    };
    add_item("REMOTE_ADDR", remote_address.as_bytes());
    add_item("REMOTE_PORT", remote_port.as_bytes());
    add_item("SERVER_SOFTWARE", b"PHP/8.5.13 (Development Server)");
    add_item(
        "SERVER_PROTOCOL",
        format!(
            "HTTP/{}.{}",
            http_request.protocol_version.0, http_request.protocol_version.1
        )
        .as_bytes(),
    );
    add_item("SERVER_NAME", server_context.host_name.as_bytes());
    add_item(
        "SERVER_PORT",
        server_context.port_number.to_string().as_bytes(),
    );
    add_item("REQUEST_URI", http_request.request_uri.as_bytes());
    add_item("REQUEST_METHOD", http_request.request_method.as_bytes());
    let script_name = translated_path.virtual_path.clone();
    add_item("SCRIPT_NAME", script_name.as_bytes());
    let script_filename = translated_path
        .file_path
        .as_ref()
        .map(|file_path| file_path.display().to_string())
        .unwrap_or_else(|| script_request.script_path.display().to_string());
    add_item("SCRIPT_FILENAME", script_filename.as_bytes());
    if let Some(path_info) = &translated_path.path_info {
        add_item("PATH_INFO", path_info.as_bytes());
        add_item("PHP_SELF", format!("{script_name}{path_info}").as_bytes());
    } else {
        add_item("PHP_SELF", script_name.as_bytes());
    }
    if !script_request.query_string.is_empty() || http_request.request_uri.contains('?') {
        add_item("QUERY_STRING", script_request.query_string.as_bytes());
    }
    for (header_name, header_value) in &http_request.header_items {
        let variable_name = match header_name.to_ascii_lowercase().as_str() {
            "content-type" => "CONTENT_TYPE".to_string(),
            "content-length" => "CONTENT_LENGTH".to_string(),
            _ => format!(
                "HTTP_{}",
                header_name.to_ascii_uppercase().replace('-', "_")
            ),
        };
        add_item(&variable_name, header_value);
    }
    SapiRequest {
        sapi_name: "cli-server".to_string(),
        argv_items: Vec::new(),
        server_variable_items: server_items,
        query_string: script_request.query_string.as_bytes().to_vec(),
        cookie_header: http_request
            .find_header("cookie")
            .unwrap_or_default()
            .to_vec(),
        content_type: http_request
            .find_header("content-type")
            .unwrap_or_default()
            .to_vec(),
        request_method: http_request.request_method.as_bytes().to_vec(),
        request_body: http_request.request_body.clone(),
        upload_dir: None,
        ..SapiRequest::default()
    }
}

/// `Host`, `Date` and `Connection` (php-src's `append_essential_headers()`).
fn append_essential_headers(
    server_context: &ServerContext,
    http_request: &HttpRequest,
    has_date: bool,
    response_bytes: &mut Vec<u8>,
) {
    let _ = server_context;
    if let Some(host_value) = http_request.find_header("host") {
        response_bytes.extend_from_slice(b"Host: ");
        response_bytes.extend_from_slice(host_value);
        response_bytes.extend_from_slice(b"\r\n");
    }
    if has_date {
        response_bytes
            .extend_from_slice(format!("Date: {} GMT\r\n", format_http_date()).as_bytes());
    }
    response_bytes.extend_from_slice(b"Connection: close\r\n");
}

/// Sends a file of the document root as it is.
fn send_static_file(
    server_context: &ServerContext,
    http_request: &HttpRequest,
    translated_path: &TranslatedPath,
    file_extension: &str,
    client_address: &str,
) -> Vec<u8> {
    if matches!(
        http_request.request_method.as_str(),
        "DELETE" | "PUT" | "PATCH"
    ) {
        log_response(client_address, 405, http_request, Some("Success"));
        return build_error_page(server_context, Some(http_request), 405, "");
    }
    let file_bytes = translated_path
        .file_path
        .as_ref()
        .and_then(|file_path| std::fs::read(file_path).ok());
    let Some(file_bytes) = file_bytes else {
        log_response(
            client_address,
            404,
            http_request,
            Some("No such file or directory"),
        );
        return build_error_page(
            server_context,
            Some(http_request),
            404,
            &http_request.request_uri,
        );
    };
    let mut response_bytes = format!(
        "HTTP/{}.{} 200 OK\r\n",
        http_request.protocol_version.0, http_request.protocol_version.1
    )
    .into_bytes();
    append_essential_headers(server_context, http_request, true, &mut response_bytes);
    if let Some(mime_type) = find_mime_type(file_extension) {
        response_bytes.extend_from_slice(b"Content-Type: ");
        response_bytes.extend_from_slice(mime_type.as_bytes());
        if mime_type.starts_with("text/") {
            response_bytes.extend_from_slice(b"; charset=UTF-8");
        }
        response_bytes.extend_from_slice(b"\r\n");
    }
    response_bytes
        .extend_from_slice(format!("Content-Length: {}\r\n\r\n", file_bytes.len()).as_bytes());
    if http_request.request_method != "HEAD" {
        response_bytes.extend_from_slice(&file_bytes);
    }
    log_response(client_address, 200, http_request, None);
    response_bytes
}

/// php-src's error pages (`php_cli_server_send_error_page()`).
fn build_error_page(
    server_context: &ServerContext,
    http_request: Option<&HttpRequest>,
    status_code: i64,
    request_uri: &str,
) -> Vec<u8> {
    let status_text = find_status_text(status_code);
    let content_text = match status_code {
        400 => format!(
            "<h1>{status_text}</h1><p>Your browser sent a request that this server could not understand.</p>"
        ),
        404 => format!(
            "<h1>{status_text}</h1><p>The requested resource <code class=\"url\">{}</code> was not found on this server.</p>",
            escape_html_text(request_uri)
        ),
        405 => format!("<h1>{status_text}</h1><p>Requested method not allowed.</p>"),
        501 => format!("<h1>{status_text}</h1><p>Request method not supported.</p>"),
        _ => format!("<h1>{status_text}</h1><p>The server is temporarily unavailable.</p>"),
    };
    let is_head = http_request.is_some_and(|http_request| http_request.request_method == "HEAD");
    let body_text = if is_head {
        String::new()
    } else {
        format!(
            "<!doctype html><html><head><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{status_code} {status_text}</title>{ERROR_PAGE_STYLE}</head><body>{content_text}</body></html>"
        )
    };
    let protocol_version =
        http_request.map_or((1, 1), |http_request| http_request.protocol_version);
    let mut response_bytes = format!(
        "HTTP/{}.{} {status_code} {status_text}\r\n",
        protocol_version.0, protocol_version.1
    )
    .into_bytes();
    if let Some(http_request) = http_request {
        append_essential_headers(server_context, http_request, true, &mut response_bytes);
    } else {
        response_bytes.extend_from_slice(b"Connection: close\r\n");
    }
    response_bytes.extend_from_slice(b"X-Powered-By: PHP/8.5.13\r\n");
    response_bytes.extend_from_slice(b"Content-Type: text/html; charset=UTF-8\r\n");
    response_bytes.extend_from_slice(format!("Content-Length: {}\r\n", body_text.len()).as_bytes());
    if status_code == 405 {
        response_bytes.extend_from_slice(b"Allow: GET, HEAD, POST\r\n");
    }
    response_bytes.extend_from_slice(b"\r\n");
    response_bytes.extend_from_slice(body_text.as_bytes());
    response_bytes
}

const ERROR_PAGE_STYLE: &str = "<style>\nbody { background-color: #fcfcfc; color: #333333; margin: 0; padding:0; }\nh1 { font-size: 1.5em; font-weight: normal; background-color: #9999cc; min-height:2em; line-height:2em; border-bottom: 1px inset black; margin: 0; }\nh1, p { padding-left: 10px; }\ncode.url { background-color: #eeeeee; font-family:monospace; padding:0 2px;}\n</style>\n";

/// `htmlspecialchars()` with `ENT_QUOTES`, not encoding entities again.
fn escape_html_text(raw_text: &str) -> String {
    let mut escaped_text = String::with_capacity(raw_text.len());
    for (char_index, raw_char) in raw_text.char_indices() {
        match raw_char {
            '&' => {
                let rest_text = &raw_text[char_index + 1..];
                let is_entity = rest_text.find(';').is_some_and(|semicolon_index| {
                    semicolon_index > 0
                        && rest_text[..semicolon_index]
                            .trim_start_matches('#')
                            .chars()
                            .all(|entity_char| entity_char.is_ascii_alphanumeric())
                });
                escaped_text.push_str(if is_entity { "&" } else { "&amp;" });
            }
            '<' => escaped_text.push_str("&lt;"),
            '>' => escaped_text.push_str("&gt;"),
            '"' => escaped_text.push_str("&quot;"),
            '\'' => escaped_text.push_str("&#039;"),
            _ => escaped_text.push(raw_char),
        }
    }
    escaped_text
}

/// `addr:port [status]: METHOD /uri` (and ` - message`).
fn log_response(
    client_address: &str,
    status_code: i64,
    http_request: &HttpRequest,
    message_text: Option<&str>,
) {
    let mut log_text = format!(
        "{client_address} [{status_code}]: {} {}",
        http_request.request_method, http_request.request_uri
    );
    if let Some(message_text) = message_text {
        log_text.push_str(" - ");
        log_text.push_str(message_text);
    }
    write_log_line(&log_text);
}

/// php-src's `http_status_map`.
pub fn find_status_text(status_code: i64) -> &'static str {
    match status_code {
        100 => "Continue",
        101 => "Switching Protocols",
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        203 => "Non-Authoritative Information",
        204 => "No Content",
        205 => "Reset Content",
        206 => "Partial Content",
        300 => "Multiple Choices",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        305 => "Use Proxy",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        402 => "Payment Required",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        407 => "Proxy Authentication Required",
        408 => "Request Timeout",
        409 => "Conflict",
        410 => "Gone",
        411 => "Length Required",
        412 => "Precondition Failed",
        413 => "Request Entity Too Large",
        414 => "Request-URI Too Long",
        415 => "Unsupported Media Type",
        416 => "Requested Range Not Satisfiable",
        417 => "Expectation Failed",
        426 => "Upgrade Required",
        428 => "Precondition Required",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        451 => "Unavailable For Legal Reasons",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        505 => "HTTP Version Not Supported",
        506 => "Variant Also Negotiates",
        511 => "Network Authentication Required",
        _ => "Unknown Status Code",
    }
}
