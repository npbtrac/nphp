//! The HTTP servers: `nphp -S <addr>:<port> [-t docroot] [router.php]`
//! (PHP's built-in web server, php-src's `sapi/cli/php_cli_server.c`) and
//! `nphp serve` (a production web server). Both run on
//! `nphp_sapi::http_server`: a thread per connection, the scripts on a
//! worker-thread pool with the shared bytecode cache, responses streamed.
//!
//! `nphp -S` takes `PHP_CLI_SERVER_WORKERS` as its number of workers (php
//! forks that many processes; nphp runs threads), so a script can call
//! its own server (WordPress's loopback requests) and `php artisan serve`
//! works. `nphp request -S ...` (the request runner for tests) answers a
//! single request read from standard input instead, writing the raw
//! response to standard output.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use nphp_sapi::access_log::{HttpLogFormat, LogFile};
use nphp_sapi::http_server::{
    HttpAccessLog, HttpFlavor, HttpRequestLimit, HttpServer, HttpSetting, start_http_server,
    write_server_log,
};
use nphp_sapi::sapi_module::{
    CLI_SERVER_EXTENSION, SERVE_EXTENSION, SERVER_TEST_EXTENSION, is_test_hook_enabled,
};
use nphp_sapi::server_signal::{ControlSignal, install_control_handlers, wait_for_control_signal};
use nphp_sapi::status_page::StatusSetting;
use nphp_sapi::worker_pool::{ConnectionStream, PoolSetting};
use nphp_vm::VmSetting;

use crate::ini_loading::IniSource;

/// The largest request body `php -S` reads (php's has no limit).
const MAX_BODY_SIZE: usize = 512 * 1024 * 1024;

/// `nphp serve`'s default body limit: `post_max_size` (8M unless php.ini
/// says otherwise; 0 there means no limit), as nginx's
/// `client_max_body_size` is set to match it.
fn read_post_max_size(create_base_setting: &Arc<dyn Fn() -> VmSetting + Send + Sync>) -> usize {
    let base_setting = create_base_setting();
    let limit_value = base_setting
        .configured_ini_items
        .iter()
        .rev()
        .find(|(configured_name, _)| configured_name == "post_max_size")
        .map_or(8 * 1024 * 1024, |(_, configured_value)| {
            nphp_ext_api::ini_syntax::parse_quantity_with_error(configured_value.as_bytes(), false)
                .0
        });
    match usize::try_from(limit_value) {
        Ok(0) | Err(_) => usize::MAX,
        Ok(limit_size) => limit_size,
    }
}

const SERVE_USAGE_TEXT: &str = "\
Usage: nphp serve [options]

  --listen <address>    127.0.0.1:8080 (the default), [::1]:8080, or a port
                        (every address)
  --root <dir>          The document root (default: the current folder)
  --router <file>       A script every request runs first, as php -S's
                        router: the file is served when it returns false
  --workers <count>     Worker threads that run scripts (default: the
                        number of CPUs, at least 2)
  --max-requests <count>
                        Requests a worker serves before it is replaced
                        (default 0: never)
  --keep-alive-timeout <seconds>
                        How long an idle connection is kept (default 5)
  --max-connections <count>
                        Connections served at once (default 1024; 0: no
                        limit); the next ones wait in the socket's backlog
  --request-timeout <seconds>
                        How long a request's head may take to arrive, and
                        its body, plus a second for every 500 bytes that
                        arrived (default 60; then 408 Request Timeout)
  --max-body-size <size>
                        The largest request body (8M, 1G; default: php.ini's
                        post_max_size, 0: no limit); a larger one is
                        answered 413
  --max-header-size <size>
                        The largest request line and headers (default 64K);
                        past it 431
  --max-header-count <count>
                        The most request headers (default 100); past it 431
  --status-path <path>  Answer php-fpm's status page at this path (as
                        pm.status_path: ?json, ?xml, ?html, ?openmetrics,
                        ?full)
  --ping-path <path>    Answer --ping-response (default pong) at this path
  --ping-response <text>
  --access-log <file>   Log each request to this file (SIGUSR1 reopens it)
  --access-log-format <common|combined>
                        The access log's format (default combined)
  --process-control-timeout <seconds>
                        How long SIGQUIT waits for the running requests
                        (default 10; 0: no limit)
  --quiet               No line per request in the log
  -c <path>             Look for php.ini in this file or folder
  -n                    No php.ini file
  -d <name>=<value>     An INI setting
  --settings <file>     PHP settings as JSON, as in {\"memory_limit\": \"256M\"};
                        -d wins over them

Signals: SIGUSR2 starts new workers (php.ini is read again) and lets the
old ones finish, SIGUSR1 opens the access log again, SIGQUIT stops once
the running requests are done, SIGTERM and SIGINT stop at once.";

/// `nphp -S` (or `nphp request -S`, `is_single_request`).
pub fn run_cli_server(
    server_address: &[u8],
    document_root: Option<&[u8]>,
    router_path: Option<&[u8]>,
    ini_source: IniSource,
    is_single_request: bool,
) -> ExitCode {
    let address_text = String::from_utf8_lossy(server_address).into_owned();
    let Some((host_name, port_number)) = parse_server_address(&address_text) else {
        eprintln!("Invalid address: {address_text}");
        return ExitCode::from(1);
    };
    let document_root = match document_root {
        Some(root_bytes) => match check_document_root(&String::from_utf8_lossy(root_bytes)) {
            Ok(root_path) => root_path,
            Err(exit_code) => return exit_code,
        },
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
    let worker_count = if is_single_request {
        1
    } else {
        read_server_worker_count()
    };
    let mut http_setting = HttpSetting {
        http_flavor: HttpFlavor::BuiltinServer,
        server_name: bind_host.clone(),
        port_number,
        document_root,
        router_path,
        is_logging_pid: worker_count > 1,
        client_address_override: None,
        request_limit: HttpRequestLimit {
            max_head_size: nphp_sapi::http_server::DEFAULT_MAX_HEAD_SIZE,
            // php's built-in server counts no headers.
            max_header_count: usize::MAX,
            max_body_size: MAX_BODY_SIZE,
        },
        keep_alive_timeout: Duration::from_secs(5),
        is_logging_requests: true,
        max_connection_count: 0,
        request_timeout: Duration::from_secs(60),
        status_setting: None,
        access_log: None,
    };
    let create_base_setting = make_setting_factory(ini_source.clone(), HttpFlavor::BuiltinServer);
    if is_single_request {
        http_setting.client_address_override = Some("127.0.0.1:50000".to_string());
        http_setting.is_logging_requests = false;
        return answer_standard_input(http_setting, create_base_setting);
    }
    let tcp_listener = match std::net::TcpListener::bind((bind_host.as_str(), port_number)) {
        Ok(tcp_listener) => tcp_listener,
        Err(bind_error) => {
            write_server_log(
                &http_setting,
                &format!(
                    "Failed to listen on {host_name}:{port_number} (reason: {})",
                    describe_bind_error(&bind_error)
                ),
            );
            return ExitCode::from(1);
        }
    };
    http_setting.port_number = tcp_listener
        .local_addr()
        .map_or(port_number, |local_address| local_address.port());
    // Every request of this process runs the same files: keep them
    // compiled, as OPcache does under `php -S` (only the `cli` server API
    // is left out by `opcache.enable_cli=0`).
    crate::fpm_server::start_unit_cache(&ini_source);
    nphp_sapi::locale_state::remember_start_locale();
    let is_ipv6 = bind_host.contains(':');
    write_server_log(
        &http_setting,
        &format!(
            "PHP 8.5.13 Development Server (http://{}{bind_host}{}:{}) started",
            if is_ipv6 { "[" } else { "" },
            if is_ipv6 { "]" } else { "" },
            http_setting.port_number
        ),
    );
    let http_server = start_http_server(
        http_setting,
        PoolSetting {
            worker_count,
            max_request_count: 0,
            thread_prefix: "nphp-worker".to_string(),
            is_ending_with_worker: false,
            server_scoreboard: None,
        },
        create_base_setting,
    );
    http_server.run_accept_loop(tcp_listener);
    ExitCode::SUCCESS
}

/// `nphp serve ...`.
pub fn run_serve_command(arg_items: &[String]) -> ExitCode {
    let mut ini_source = IniSource {
        is_server_sapi: true,
        sapi_ini_name: Some("php-nphp-serve.ini"),
        ..IniSource::default()
    };
    let mut listen_text = "127.0.0.1:8080".to_string();
    let mut root_text: Option<String> = None;
    let mut router_text: Option<String> = None;
    let mut worker_count = std::thread::available_parallelism()
        .map_or(2, std::num::NonZero::get)
        .max(2);
    let mut max_request_count = 0;
    let mut keep_alive_seconds = 5;
    let mut is_quiet = false;
    let mut max_connection_count = 1024;
    let mut request_timeout_seconds = 60;
    let mut process_control_seconds = 10;
    let mut status_setting = StatusSetting {
        status_path: None,
        ping_path: None,
        ping_response: "pong".to_string(),
    };
    let mut access_log_path: Option<String> = None;
    let mut access_log_format = HttpLogFormat::Combined;
    let mut max_body_override: Option<usize> = None;
    let mut max_head_size = nphp_sapi::http_server::DEFAULT_MAX_HEAD_SIZE;
    let mut max_header_count = nphp_sapi::http_server::DEFAULT_MAX_HEADER_COUNT;
    let mut arg_iter = arg_items.iter();
    while let Some(arg_text) = arg_iter.next() {
        let mut take_value = |option_name: &str| -> Result<String, ExitCode> {
            arg_iter.next().cloned().ok_or_else(|| {
                eprintln!("error: {option_name} needs a value\n\n{SERVE_USAGE_TEXT}");
                ExitCode::from(2)
            })
        };
        let parse_count = |count_text: String| -> Result<usize, ExitCode> {
            count_text.trim().parse::<usize>().map_err(|_| {
                eprintln!("error: not a number: {count_text:?}\n\n{SERVE_USAGE_TEXT}");
                ExitCode::from(2)
            })
        };
        let option_result = match arg_text.as_str() {
            "--listen" => take_value("--listen").map(|listen_value| listen_text = listen_value),
            "--root" | "-t" => take_value("--root").map(|root_value| root_text = Some(root_value)),
            "--router" => {
                take_value("--router").map(|router_value| router_text = Some(router_value))
            }
            "--workers" => take_value("--workers")
                .and_then(parse_count)
                .map(|count_value| worker_count = count_value),
            "--max-requests" => take_value("--max-requests")
                .and_then(parse_count)
                .map(|count_value| max_request_count = count_value),
            "--keep-alive-timeout" => take_value("--keep-alive-timeout")
                .and_then(parse_count)
                .map(|count_value| keep_alive_seconds = count_value as u64),
            "--max-connections" => take_value("--max-connections")
                .and_then(parse_count)
                .map(|count_value| max_connection_count = count_value),
            "--request-timeout" => take_value("--request-timeout")
                .and_then(parse_count)
                .map(|count_value| request_timeout_seconds = count_value.max(1) as u64),
            "--max-body-size" => take_value("--max-body-size")
                .and_then(|size_text| crate::fpm_server::parse_size_option(&size_text))
                .map(|size_value| max_body_override = Some(size_value)),
            "--max-header-size" => take_value("--max-header-size")
                .and_then(|size_text| crate::fpm_server::parse_size_option(&size_text))
                .map(|size_value| max_head_size = size_value.max(64)),
            "--max-header-count" => take_value("--max-header-count")
                .and_then(parse_count)
                .map(|count_value| max_header_count = count_value),
            "--process-control-timeout" => take_value("--process-control-timeout")
                .and_then(parse_count)
                .map(|count_value| process_control_seconds = count_value as u64),
            "--status-path" => take_value("--status-path")
                .map(|path_value| status_setting.status_path = Some(path_value)),
            "--ping-path" => take_value("--ping-path")
                .map(|path_value| status_setting.ping_path = Some(path_value)),
            "--ping-response" => take_value("--ping-response")
                .map(|response_value| status_setting.ping_response = response_value),
            "--access-log" => {
                take_value("--access-log").map(|path_value| access_log_path = Some(path_value))
            }
            "--access-log-format" => take_value("--access-log-format").and_then(|format_value| {
                access_log_format = match format_value.as_str() {
                    "common" => HttpLogFormat::Common,
                    "combined" => HttpLogFormat::Combined,
                    _ => {
                        eprintln!(
                            "error: --access-log-format is common or combined\n\n{SERVE_USAGE_TEXT}"
                        );
                        return Err(ExitCode::from(2));
                    }
                };
                Ok(())
            }),
            "--quiet" => {
                is_quiet = true;
                Ok(())
            }
            "-c" => take_value("-c").map(|path_value| ini_source.path_override = Some(path_value)),
            "-n" => {
                ini_source.is_ignored = true;
                Ok(())
            }
            "-d" => take_value("-d").map(|define_text| ini_source.define_items.push(define_text)),
            "--settings" => take_value("--settings").and_then(|file_path| {
                ini_source
                    .read_setting_option(&file_path)
                    .map_err(|error_text| {
                        eprintln!("nphp serve: {error_text}");
                        ExitCode::FAILURE
                    })
            }),
            "-h" | "--help" => {
                println!("{SERVE_USAGE_TEXT}");
                return ExitCode::SUCCESS;
            }
            _ => {
                if let Some(define_text) = arg_text.strip_prefix("-d")
                    && !define_text.is_empty()
                {
                    ini_source.define_items.push(define_text.to_string());
                    Ok(())
                } else {
                    eprintln!("error: unexpected argument {arg_text:?}\n\n{SERVE_USAGE_TEXT}");
                    Err(ExitCode::from(2))
                }
            }
        };
        if let Err(exit_code) = option_result {
            return exit_code;
        }
    }
    if worker_count == 0 {
        eprintln!("error: --workers must be at least 1");
        return ExitCode::from(2);
    }
    let listen_text = if listen_text
        .chars()
        .all(|address_char| address_char.is_ascii_digit())
    {
        format!("0.0.0.0:{listen_text}")
    } else {
        listen_text
    };
    let Some((host_name, port_number)) = parse_server_address(&listen_text) else {
        eprintln!("error: invalid --listen address {listen_text:?}");
        return ExitCode::from(2);
    };
    let document_root = match root_text {
        Some(root_text) => match check_document_root(&root_text) {
            Ok(root_path) => root_path,
            Err(exit_code) => return exit_code,
        },
        None => std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
    };
    let router_path = router_text.map(|router_text| {
        let router_path = PathBuf::from(&router_text);
        std::fs::canonicalize(&router_path).unwrap_or(router_path)
    });
    let bind_host = host_name
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    let access_log = match &access_log_path {
        Some(access_log_path) => match LogFile::open_log(access_log_path) {
            Ok(log_file) => Some(HttpAccessLog {
                log_file: Arc::new(log_file),
                log_format: access_log_format,
            }),
            Err(open_error) => {
                eprintln!("error: cannot open the access log {access_log_path}: {open_error}");
                return ExitCode::from(1);
            }
        },
        None => None,
    };
    let create_base_setting =
        make_setting_factory(ini_source.clone(), HttpFlavor::ProductionServer);
    let mut http_setting = HttpSetting {
        http_flavor: HttpFlavor::ProductionServer,
        server_name: bind_host.clone(),
        port_number,
        document_root,
        router_path,
        is_logging_pid: false,
        client_address_override: None,
        request_limit: HttpRequestLimit {
            max_head_size,
            max_header_count,
            max_body_size: match max_body_override {
                Some(0) => usize::MAX,
                Some(max_size) => max_size,
                None => read_post_max_size(&create_base_setting),
            },
        },
        keep_alive_timeout: Duration::from_secs(keep_alive_seconds),
        is_logging_requests: !is_quiet,
        max_connection_count,
        request_timeout: Duration::from_secs(request_timeout_seconds),
        status_setting: (status_setting.status_path.is_some()
            || status_setting.ping_path.is_some())
        .then_some(status_setting),
        access_log,
    };
    let tcp_listener = match std::net::TcpListener::bind((bind_host.as_str(), port_number)) {
        Ok(tcp_listener) => tcp_listener,
        Err(bind_error) => {
            write_server_log(
                &http_setting,
                &format!(
                    "Failed to listen on {host_name}:{port_number} (reason: {})",
                    describe_bind_error(&bind_error)
                ),
            );
            return ExitCode::from(1);
        }
    };
    http_setting.port_number = tcp_listener
        .local_addr()
        .map_or(port_number, |local_address| local_address.port());
    crate::fpm_server::start_unit_cache(&ini_source);
    nphp_sapi::locale_state::remember_start_locale();
    let is_ipv6 = bind_host.contains(':');
    write_server_log(
        &http_setting,
        &format!(
            "nphp {} serving http://{}{bind_host}{}:{} (document root {}, {worker_count} workers)",
            env!("CARGO_PKG_VERSION"),
            if is_ipv6 { "[" } else { "" },
            if is_ipv6 { "]" } else { "" },
            http_setting.port_number,
            http_setting.document_root.display()
        ),
    );
    let http_server = start_http_server(
        http_setting,
        PoolSetting {
            worker_count,
            max_request_count,
            thread_prefix: "nphp-worker".to_string(),
            is_ending_with_worker: false,
            server_scoreboard: None,
        },
        create_base_setting,
    );
    {
        use std::os::fd::AsRawFd;
        let listen_fd = tcp_listener.as_raw_fd();
        http_server
            .get_scoreboard()
            .set_listen_queue_reader(Box::new(move || {
                nphp_sapi::worker_pool::read_listen_queue_of(listen_fd, true)
            }));
    }
    if let Err(install_error) = install_control_handlers() {
        eprintln!("error: cannot install the signal handlers: {install_error}");
        return ExitCode::from(1);
    }
    let accept_server = http_server.clone();
    let accept_thread = std::thread::spawn(move || accept_server.run_accept_loop(tcp_listener));
    serve_control_signals(&http_server, &ini_source, process_control_seconds);
    let _ = accept_thread.join();
    write_server_log(http_server.get_setting(), "exiting, bye-bye!");
    ExitCode::SUCCESS
}

/// The signals of `nphp serve`, as php-fpm takes them: `SIGUSR2` starts
/// new workers (which read php.ini again) and lets the old ones finish,
/// `SIGUSR1` opens the access log again, `SIGQUIT` stops once the running
/// requests are done (at most `process_control_seconds`, 0: no limit),
/// `SIGTERM` and `SIGINT` stop at once.
fn serve_control_signals(
    http_server: &Arc<HttpServer>,
    ini_source: &IniSource,
    process_control_seconds: u64,
) {
    let http_setting = http_server.get_setting();
    loop {
        match wait_for_control_signal(None) {
            None => {}
            Some(ControlSignal::ReopenLogs) => {
                if let Some(access_log) = &http_setting.access_log {
                    match access_log.log_file.reopen_log() {
                        Ok(()) => write_server_log(http_setting, "access log file re-opened"),
                        Err(open_error) => write_server_log(
                            http_setting,
                            &format!("unable to re-open the access log file: {open_error}"),
                        ),
                    }
                }
            }
            Some(ControlSignal::GracefulReload) => {
                write_server_log(http_setting, "Reloading in progress ...");
                if let Some(code_cache) = nphp_ext_api::code_cache::find_code_cache() {
                    code_cache.reset_code_cache();
                }
                crate::fpm_server::start_unit_cache(ini_source);
                http_server.reload_workers();
                write_server_log(http_setting, "ready to handle connections");
            }
            Some(ControlSignal::GracefulStop) => {
                write_server_log(http_setting, "Finishing ...");
                let wait_limit = if process_control_seconds == 0 {
                    Duration::from_secs(u64::from(u32::MAX))
                } else {
                    Duration::from_secs(process_control_seconds)
                };
                if !http_server.finish_requests(wait_limit) {
                    write_server_log(
                        http_setting,
                        "--process-control-timeout passed: the running requests are cut",
                    );
                }
                return;
            }
            Some(ControlSignal::FastStop) => {
                write_server_log(http_setting, "Terminating ...");
                http_server.stop_accepting();
                return;
            }
        }
    }
}

/// What a worker's requests start from: the configuration, and the
/// server's functions.
fn make_setting_factory(
    ini_source: IniSource,
    http_flavor: HttpFlavor,
) -> Arc<dyn Fn() -> VmSetting + Send + Sync> {
    Arc::new(move || {
        let mut vm_setting = crate::php_cli::create_vm_setting(&ini_source);
        match http_flavor {
            HttpFlavor::BuiltinServer => {
                vm_setting.sapi_request.sapi_name = "cli-server".to_string();
                vm_setting.extension_items.push(&CLI_SERVER_EXTENSION);
            }
            HttpFlavor::ProductionServer => {
                vm_setting.sapi_request.sapi_name = "nphp-serve".to_string();
                vm_setting.extension_items.push(&SERVE_EXTENSION);
            }
        }
        if is_test_hook_enabled() {
            vm_setting.extension_items.push(&SERVER_TEST_EXTENSION);
        }
        vm_setting
    })
}

/// php-src's `php_cli_server_startup_workers()`: `PHP_CLI_SERVER_WORKERS`
/// workers (php forks processes; nphp runs threads), 1 when unset or
/// below 2.
fn read_server_worker_count() -> usize {
    let Some(worker_text) = std::env::var_os("PHP_CLI_SERVER_WORKERS") else {
        return 1;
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
        return 1;
    }
    worker_count.min(1024) as usize
}

/// `-t`'s folder: it must exist and be a folder.
fn check_document_root(root_text: &str) -> Result<PathBuf, ExitCode> {
    let root_path = PathBuf::from(root_text);
    match std::fs::metadata(&root_path) {
        Err(_) => {
            eprintln!("Directory {root_text} does not exist.");
            Err(ExitCode::from(1))
        }
        Ok(root_metadata) if !root_metadata.is_dir() => {
            eprintln!("{root_text} is not a directory.");
            Err(ExitCode::from(1))
        }
        Ok(_) => Ok(std::fs::canonicalize(&root_path).unwrap_or(root_path)),
    }
}

/// `nphp request`: answers the request on standard input, as if it came
/// from 127.0.0.1, through the same server code (on one end of a socket
/// pair whose other end is standard input and output).
///
/// What the script writes to `php://stdout` goes to standard error, as a
/// server's own output goes to its log under `php -S`: standard output
/// carries only the response.
fn answer_standard_input(
    http_setting: HttpSetting,
    create_base_setting: Arc<dyn Fn() -> VmSetting + Send + Sync>,
) -> ExitCode {
    use std::os::fd::FromRawFd;
    // SAFETY: duplicating and redirecting the process's own descriptors.
    let response_fd = unsafe { libc::dup(libc::STDOUT_FILENO) };
    if response_fd < 0 || unsafe { libc::dup2(libc::STDERR_FILENO, libc::STDOUT_FILENO) } < 0 {
        return ExitCode::from(1);
    }
    // SAFETY: `response_fd` is the duplicate made above, owned here.
    let mut response_file = unsafe { std::fs::File::from_raw_fd(response_fd) };
    let Ok((client_end, server_end)) = std::os::unix::net::UnixStream::pair() else {
        return ExitCode::from(1);
    };
    let Ok(mut client_writer) = client_end.try_clone() else {
        return ExitCode::from(1);
    };
    // The request goes in; the end of standard input ends it.
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin().lock(), &mut client_writer);
        let _ = client_writer.shutdown(std::net::Shutdown::Write);
    });
    let mut client_reader = client_end;
    let response_thread = std::thread::spawn(move || {
        let mut response_bytes = Vec::new();
        let _ = client_reader.read_to_end(&mut response_bytes);
        response_bytes
    });
    nphp_sapi::locale_state::remember_start_locale();
    let http_server = start_http_server(
        http_setting,
        PoolSetting {
            worker_count: 1,
            max_request_count: 0,
            thread_prefix: "nphp-worker".to_string(),
            is_ending_with_worker: false,
            server_scoreboard: None,
        },
        create_base_setting,
    );
    http_server.serve_connection(ConnectionStream::Unix(server_end));
    let response_bytes = response_thread.join().unwrap_or_default();
    let _ = std::io::stdout().flush();
    if response_file.write_all(&response_bytes).is_err() || response_file.flush().is_err() {
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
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
