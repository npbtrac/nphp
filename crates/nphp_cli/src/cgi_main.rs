//! `nphp-cgi`: nphp as php-cgi (php-src's `sapi/cgi/cgi_main.c`).
//!
//! The binary runs as php-cgi when it is called `nphp-cgi` or `php-cgi`
//! (a link to `nphp`), or as `nphp cgi ...`. Like php-cgi it is:
//!
//! - a **CGI program**, when a web server runs it with the CGI variables
//!   in its environment (`SERVER_SOFTWARE`, `SERVER_NAME`,
//!   `GATEWAY_INTERFACE` or `REQUEST_METHOD`) and the body on standard
//!   input; `cgi.force_redirect` (on by default) refuses to run unless the
//!   server set `REDIRECT_STATUS` (or `cgi.redirect_status_env`);
//! - a **FastCGI server**, when standard input is a listening socket (the
//!   web server started it: lighttpd, Apache's mod_fcgid) or with
//!   `-b <address:port>|<port>|<path>`; `PHP_FCGI_CHILDREN` workers (one
//!   when unset; then, as php-cgi does, the process ends after
//!   `PHP_FCGI_MAX_REQUESTS`, 500 by default, and the web server starts a
//!   new one), `FCGI_WEB_SERVER_ADDRS` limits the clients;
//! - from a **shell**: `nphp-cgi [-q] [-C] [-f] <file> [args...]` runs a
//!   file and prints the CGI headers before its output (`-q` leaves them
//!   out), and the arguments after the options make the query string, as
//!   php-cgi does; `-l` checks files, `-v`, `-m`, `-i`, `-h`, `-T`.

use std::io::{Read, Write};
use std::process::ExitCode;
use std::sync::Arc;

use nphp_sapi::cgi_gateway::{
    GatewayContext, GatewayKind, GatewayRequest, ParameterEnvironment, format_cgi_head,
    read_configured_flag, run_gateway_request,
};
use nphp_sapi::response_channel::{
    OUTPUT_BUFFER_SIZE, ResponseChannel, ResponseHead, ResponseSink,
};
use nphp_sapi::sapi_module::CGI_EXTENSION;
use nphp_sapi::script_preparation::{PrepareFailure, ScriptSource, prepare_script};
use nphp_sapi::worker_pool::{
    ConnectionStream, PoolSetting as WorkerPoolSetting, ServerListener, run_worker_pool,
};
use nphp_syntax::PhpVersion;
use nphp_vm::VmSetting;

use crate::fpm_server::FastCgiWork;
use crate::ini_loading::IniSource;
use crate::php_cli::{CliOptionSpec, OptionParser, ParsedOption, spec_option};

/// php-cgi's `OPTIONS` table, in its order.
const CGI_OPTION_SPEC_ITEMS: &[CliOptionSpec] = &[
    spec_option(b'a', 0, "interactive"),
    spec_option(b'b', 1, "bindpath"),
    spec_option(b'C', 0, "no-chdir"),
    spec_option(b'c', 1, "php-ini"),
    spec_option(b'd', 1, "define"),
    spec_option(b'e', 0, "profile-info"),
    spec_option(b'f', 1, "file"),
    spec_option(b'h', 0, "help"),
    spec_option(b'i', 0, "info"),
    spec_option(b'l', 0, "syntax-check"),
    spec_option(b'm', 0, "modules"),
    spec_option(b'n', 0, "no-php-ini"),
    spec_option(b'q', 0, "no-header"),
    spec_option(b's', 0, "syntax-highlight"),
    spec_option(b's', 0, "syntax-highlighting"),
    spec_option(b'w', 0, "strip"),
    spec_option(b'?', 0, "usage"),
    spec_option(b'v', 0, "version"),
    spec_option(b'T', 1, "timing"),
];

/// The variables that tell php-cgi a web server runs it as a CGI program.
const CGI_VARIABLE_NAMES: [&str; 4] = [
    "SERVER_SOFTWARE",
    "SERVER_NAME",
    "GATEWAY_INTERFACE",
    "REQUEST_METHOD",
];

/// php-cgi's exit status for `return FAILURE` from `main()`.
const FAILURE_EXIT_CODE: u8 = 255;

const SECURITY_ALERT_TEXT: &str = "<b>Security Alert!</b> The PHP CGI cannot be accessed directly.\n\n\
<p>This PHP CGI binary was compiled with force-cgi-redirect enabled.  This\n\
means that a page will only be served up if the REDIRECT_STATUS CGI variable is\n\
set, e.g. via an Apache Action directive.</p>\n\
<p>For more information as to <i>why</i> this behaviour exists, see the <a href=\"https://www.php.net/security.cgi-bin\">\
manual page for CGI security</a>.</p>\n\
<p>For more information about changing this behaviour or re-enabling this webserver,\n\
consult the installation file that came with this distribution, or visit \n\
<a href=\"https://www.php.net/install.windows\">the manual page</a>.</p>\n";

/// Whether the program name makes `nphp` act as php-cgi
/// (`/usr/bin/nphp-cgi`, `php-cgi8.5`).
pub fn is_cgi_program_name(program_name: &[u8]) -> bool {
    let base_name = match program_name
        .iter()
        .rposition(|name_byte| *name_byte == b'/')
    {
        Some(slash_index) => &program_name[slash_index + 1..],
        None => program_name,
    };
    base_name.starts_with(b"nphp-cgi") || base_name.starts_with(b"php-cgi")
}

/// What a run from a shell does (php-cgi's `behavior`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum ShellBehavior {
    Standard,
    Lint,
    /// `-s` (nphp can't highlight source yet).
    Highlight,
    /// `-w` (nphp can't strip source yet).
    Strip,
}

/// The options of a run from a shell.
struct ShellOption {
    script_file: Option<Vec<u8>>,
    is_quiet: bool,
    is_no_chdir: bool,
    behavior: ShellBehavior,
    /// `-T warmup,repeats`.
    warmup_count: i64,
    repeat_count: i64,
    is_timing: bool,
}

/// `nphp-cgi ...` (`arg_items` without the program name).
pub fn run_cgi_command(program_name: &[u8], arg_items: &[Vec<u8>]) -> ExitCode {
    let is_fastcgi_socket = is_listening_socket(0);
    let is_cgi = !is_fastcgi_socket
        && CGI_VARIABLE_NAMES
            .iter()
            .any(|variable_name| std::env::var_os(variable_name).is_some());
    let is_skipping_options = is_option_injection();
    // Pass 1: the settings and the bind address.
    let mut ini_source = IniSource {
        is_server_sapi: true,
        sapi_ini_name: Some("php-cgi-fcgi.ini"),
        ..IniSource::default()
    };
    let mut bind_path: Option<String> = None;
    let mut is_highlighting = false;
    if !is_skipping_options {
        let mut option_parser =
            OptionParser::create_parser(arg_items, CGI_OPTION_SPEC_ITEMS, false);
        loop {
            match option_parser.parse_next_option() {
                ParsedOption::Finished => break,
                ParsedOption::Invalid => {}
                ParsedOption::Found(option_char, option_value) => {
                    let value_text = option_value
                        .map(|value_bytes| String::from_utf8_lossy(&value_bytes).into_owned());
                    match option_char {
                        b'c' => ini_source.path_override = value_text,
                        b'n' => ini_source.is_ignored = true,
                        b'd' => ini_source.define_items.push(value_text.unwrap_or_default()),
                        b'b' if !is_fastcgi_socket => bind_path = value_text,
                        b's' => is_highlighting = true,
                        _ => {}
                    }
                }
            }
        }
    }
    let is_fastcgi = is_fastcgi_socket || bind_path.is_some();
    let startup_setting = crate::php_cli::create_vm_setting(&ini_source);
    // php-cgi checks cgi.force_redirect after startup, before any request:
    // the alert is written as it is, without CGI headers.
    if is_cgi && read_configured_flag(&startup_setting, "cgi.force_redirect", true) {
        let status_variable = startup_setting
            .configured_ini_items
            .iter()
            .rev()
            .find(|(setting_name, _)| setting_name == "cgi.redirect_status_env")
            .map(|(_, setting_value)| setting_value.clone())
            .filter(|setting_value| !setting_value.is_empty())
            .unwrap_or_else(|| "REDIRECT_STATUS".to_string());
        if std::env::var_os(&status_variable).is_none() {
            print!("{SECURITY_ALERT_TEXT}");
            let _ = std::io::stdout().flush();
            return ExitCode::from(FAILURE_EXIT_CODE);
        }
    }
    let mut shell_option = ShellOption {
        script_file: None,
        is_quiet: false,
        is_no_chdir: false,
        behavior: if is_highlighting {
            ShellBehavior::Highlight
        } else {
            ShellBehavior::Standard
        },
        warmup_count: 0,
        repeat_count: 1,
        is_timing: false,
    };
    // Pass 2: -T, and help or a bad option (reported now).
    let pass_items: &[Vec<u8>] = if is_skipping_options { &[] } else { arg_items };
    let mut option_parser = OptionParser::create_parser(pass_items, CGI_OPTION_SPEC_ITEMS, true);
    loop {
        match option_parser.parse_next_option() {
            ParsedOption::Finished => break,
            ParsedOption::Invalid => {
                print_cgi_usage(program_name);
                return ExitCode::from(1);
            }
            ParsedOption::Found(b'h' | b'?', _) => {
                print_cgi_usage(program_name);
                return ExitCode::SUCCESS;
            }
            ParsedOption::Found(b'T', option_value) => {
                shell_option.is_timing = true;
                let timing_text =
                    String::from_utf8_lossy(&option_value.unwrap_or_default()).into_owned();
                match timing_text.split_once(',') {
                    Some((warmup_text, repeat_text)) => {
                        shell_option.warmup_count = parse_leading_number(warmup_text);
                        shell_option.repeat_count = parse_leading_number(repeat_text);
                    }
                    None => shell_option.repeat_count = parse_leading_number(&timing_text),
                }
            }
            ParsedOption::Found(..) => {}
        }
    }
    if is_fastcgi {
        return run_fastcgi_server(bind_path.as_deref(), ini_source);
    }
    // Pass 3, from a shell only: the mode and the script.
    let mut next_index = 0;
    if !is_cgi && !is_skipping_options {
        let mut option_parser =
            OptionParser::create_parser(arg_items, CGI_OPTION_SPEC_ITEMS, false);
        loop {
            let (option_char, option_value) = match option_parser.parse_next_option() {
                ParsedOption::Finished => break,
                ParsedOption::Invalid => continue,
                ParsedOption::Found(option_char, option_value) => (option_char, option_value),
            };
            match option_char {
                b'a' => {
                    print!("Interactive mode enabled\n\n");
                    let _ = std::io::stdout().flush();
                }
                b'C' => shell_option.is_no_chdir = true,
                b'f' => {
                    shell_option.script_file = option_value;
                    shell_option.is_quiet = true;
                }
                b'i' => {
                    let mut vm_setting = create_cgi_setting(&ini_source);
                    vm_setting.sapi_request.sapi_name = "cgi-fcgi".to_string();
                    return run_inline_source(
                        b"<?php phpinfo();".to_vec(),
                        "Command line code",
                        &vm_setting,
                        shell_option.is_quiet,
                    );
                }
                b'l' => {
                    shell_option.is_quiet = true;
                    shell_option.behavior = ShellBehavior::Lint;
                }
                b'm' => {
                    crate::php_cli::print_modules(&create_cgi_setting(&ini_source));
                    return ExitCode::SUCCESS;
                }
                b'q' => shell_option.is_quiet = true,
                b'v' => {
                    crate::php_cli::print_version("cgi-fcgi");
                    return ExitCode::SUCCESS;
                }
                b'w' => shell_option.behavior = ShellBehavior::Strip,
                _ => {}
            }
        }
        next_index = option_parser.arg_index;
    }
    let vm_setting = create_cgi_setting(&ini_source);
    match shell_option.behavior {
        ShellBehavior::Lint => {
            return lint_script_items(&shell_option, &arg_items[next_index..], &vm_setting);
        }
        ShellBehavior::Highlight | ShellBehavior::Strip => {
            eprintln!("nphp: not supported yet: this option of the php-cgi command");
            return ExitCode::from(crate::run_command::UNSUPPORTED_EXIT_CODE);
        }
        ShellBehavior::Standard => {}
    }
    run_cgi_requests(&shell_option, &arg_items[next_index..], is_cgi, &vm_setting)
}

/// Runs the request (or, with `-T`, the same request again and again).
fn run_cgi_requests(
    shell_option: &ShellOption,
    rest_items: &[Vec<u8>],
    is_cgi: bool,
    vm_setting: &VmSetting,
) -> ExitCode {
    use std::os::unix::ffi::OsStrExt;
    let mut parameter_environment = ParameterEnvironment::default();
    for (variable_name, variable_value) in std::env::vars_os() {
        parameter_environment.set_value(variable_name.as_bytes(), Some(variable_value.as_bytes()));
    }
    // The body: CONTENT_LENGTH bytes of standard input (a CGI program).
    let mut request_body = Vec::new();
    if is_cgi
        && let Some(content_length) = parameter_environment
            .find_value(b"CONTENT_LENGTH")
            .and_then(|length_bytes| std::str::from_utf8(length_bytes).ok())
            .and_then(|length_text| length_text.trim().parse::<u64>().ok())
    {
        let _ = std::io::stdin()
            .lock()
            .take(content_length)
            .read_to_end(&mut request_body);
    }
    // From a shell: the script named on the command line (after -f, or
    // the first argument), and every argument from there on (the script's
    // name too, as php-cgi does) joined with `&` as the query string.
    let mut script_override = shell_option.script_file.clone();
    let mut query_override = None;
    if !is_cgi {
        if script_override.is_none() {
            script_override = rest_items.first().cloned();
        }
        if !rest_items.is_empty() {
            query_override = Some(rest_items.join(&b'&'));
        }
    }
    let has_script_variable = parameter_environment
        .find_value(b"SCRIPT_FILENAME")
        .or_else(|| parameter_environment.find_value(b"PATH_TRANSLATED"))
        .is_some();
    // No script anywhere: php-cgi from a shell reads it from standard
    // input.
    let standard_input_code = if !is_cgi && script_override.is_none() && !has_script_variable {
        let mut source_code = Vec::new();
        let _ = std::io::stdin().lock().read_to_end(&mut source_code);
        Some(source_code)
    } else {
        None
    };
    let gateway_context = GatewayContext {
        gateway_kind: GatewayKind::CgiProgram,
        worker_count: 1,
        environment_items: Vec::new(),
        limit_extension_items: Vec::new(),
        pool_reporting: None,
        fastcgi_limit: nphp_sapi::fastcgi_connection::FastCgiLimit::default(),
    };
    let gateway_request = GatewayRequest {
        parameter_environment,
        request_body,
        script_override,
        query_override,
        standard_input_code,
        is_changing_dir: !shell_option.is_no_chdir,
    };
    nphp_sapi::locale_state::remember_start_locale();
    let started_at = std::time::Instant::now();
    let mut timing_start = started_at;
    let mut warmup_count = shell_option.warmup_count;
    let mut repeat_count = shell_option.repeat_count;
    let mut exit_code;
    loop {
        let standard_output_sink = StandardOutputSink {
            is_sending_head: !shell_option.is_quiet,
        };
        let (response_channel, sapi_response) =
            ResponseChannel::create_channel(Box::new(standard_output_sink), OUTPUT_BUFFER_SIZE);
        exit_code = run_gateway_request(
            &gateway_request,
            &response_channel,
            &gateway_context,
            vm_setting,
            None,
        );
        response_channel.end_response();
        drop(sapi_response);
        drop(response_channel);
        if !shell_option.is_timing {
            break;
        }
        if warmup_count > 0 {
            warmup_count -= 1;
            if warmup_count == 0 {
                timing_start = std::time::Instant::now();
            }
            continue;
        }
        repeat_count -= 1;
        if repeat_count <= 0 {
            break;
        }
    }
    if shell_option.is_timing {
        let elapsed_time = timing_start.elapsed();
        eprintln!(
            "\nElapsed time: {}.{:06} sec",
            elapsed_time.as_secs(),
            elapsed_time.subsec_micros()
        );
    }
    ExitCode::from(exit_code)
}

/// `-l`: checks the file of `-f` or the first argument, then each other
/// argument; stops at a file it can't open.
fn lint_script_items(
    shell_option: &ShellOption,
    rest_items: &[Vec<u8>],
    vm_setting: &VmSetting,
) -> ExitCode {
    use std::os::unix::ffi::OsStrExt;
    let mut file_items: Vec<Vec<u8>> = Vec::new();
    match &shell_option.script_file {
        Some(script_file) => file_items.push(script_file.clone()),
        None => file_items.extend(rest_items.iter().cloned()),
    }
    let mut exit_code = 0;
    if file_items.is_empty() {
        let mut source_code = Vec::new();
        let _ = std::io::stdin().lock().read_to_end(&mut source_code);
        if !lint_source(source_code, "Standard input code", vm_setting) {
            exit_code = FAILURE_EXIT_CODE;
        }
        return ExitCode::from(exit_code);
    }
    for file_bytes in &file_items {
        let Ok(source_code) = std::fs::read(std::ffi::OsStr::from_bytes(file_bytes)) else {
            println!("No input file specified.");
            let _ = std::io::stdout().flush();
            return ExitCode::from(FAILURE_EXIT_CODE);
        };
        if !lint_source(
            source_code,
            &String::from_utf8_lossy(file_bytes),
            vm_setting,
        ) {
            exit_code = FAILURE_EXIT_CODE;
        }
    }
    ExitCode::from(exit_code)
}

fn lint_source(source_code: Vec<u8>, display_name: &str, vm_setting: &VmSetting) -> bool {
    let script_source = ScriptSource {
        source_code,
        script_path: display_name.to_string(),
        skip_shebang: true,
    };
    let mut standard_output = std::io::stdout().lock();
    let is_valid = match prepare_script(
        &script_source,
        PhpVersion::LATEST_VERSION,
        vm_setting,
        display_name,
        &mut standard_output,
    ) {
        Ok(_) => {
            let _ = writeln!(
                standard_output,
                "No syntax errors detected in {display_name}"
            );
            true
        }
        Err(PrepareFailure::Stopped(_)) => {
            let _ = writeln!(standard_output, "Errors parsing {display_name}");
            false
        }
    };
    let _ = standard_output.flush();
    is_valid
}

/// Runs code (`-i`'s `phpinfo()`) as a request, with the CGI headers
/// unless `-q` came first.
fn run_inline_source(
    source_code: Vec<u8>,
    code_name: &str,
    vm_setting: &VmSetting,
    is_quiet: bool,
) -> ExitCode {
    let mut request_setting = vm_setting.clone();
    let (response_channel, sapi_response) = ResponseChannel::create_channel(
        Box::new(StandardOutputSink {
            is_sending_head: !is_quiet,
        }),
        OUTPUT_BUFFER_SIZE,
    );
    sapi_response
        .borrow_mut()
        .header_items
        .push(b"X-Powered-By: PHP/8.5.13".to_vec());
    request_setting.sapi_response = sapi_response.clone();
    let mut response_writer = response_channel.create_writer();
    let script_source = ScriptSource {
        source_code,
        script_path: code_name.to_string(),
        skip_shebang: false,
    };
    let mut exit_code = FAILURE_EXIT_CODE;
    if let Ok(compiled_script) = prepare_script(
        &script_source,
        PhpVersion::LATEST_VERSION,
        &request_setting,
        code_name,
        &mut response_writer,
    ) {
        exit_code = nphp_vm::run_script(
            Arc::new(compiled_script),
            code_name,
            &request_setting,
            &mut response_writer,
        )
        .exit_code;
    }
    let _ = response_writer.flush();
    response_channel.end_response();
    ExitCode::from(exit_code)
}

/// The setting of a php-cgi request: the configuration and php-cgi's
/// functions.
fn create_cgi_setting(ini_source: &IniSource) -> VmSetting {
    let mut vm_setting = crate::php_cli::create_vm_setting(ini_source);
    vm_setting.sapi_request.sapi_name = "cgi-fcgi".to_string();
    vm_setting.extension_items.push(&CGI_EXTENSION);
    vm_setting
}

/// A FastCGI server: on the socket of `-b`, or on the listening socket the
/// web server gave as standard input.
fn run_fastcgi_server(bind_path: Option<&str>, ini_source: IniSource) -> ExitCode {
    let max_request_count = match std::env::var("PHP_FCGI_MAX_REQUESTS") {
        Ok(count_text) => {
            let max_count = parse_leading_number(&count_text);
            if max_count < 0 {
                eprintln!("PHP_FCGI_MAX_REQUESTS is not valid");
                return ExitCode::from(FAILURE_EXIT_CODE);
            }
            max_count as usize
        }
        Err(_) => 500,
    };
    let child_count = match std::env::var("PHP_FCGI_CHILDREN") {
        Ok(count_text) => {
            let child_count = parse_leading_number(&count_text);
            if child_count < 0 {
                eprintln!("PHP_FCGI_CHILDREN is not valid");
                return ExitCode::from(FAILURE_EXIT_CODE);
            }
            child_count as usize
        }
        Err(_) => 0,
    };
    let server_listener = match bind_path {
        Some(bind_path) => match open_bind_listener(bind_path) {
            Some(server_listener) => server_listener,
            None => {
                eprintln!("Couldn't create FastCGI listen socket on port {bind_path}");
                return ExitCode::from(FAILURE_EXIT_CODE);
            }
        },
        None => take_standard_input_listener(),
    };
    crate::fpm_server::start_unit_cache(&ini_source);
    nphp_sapi::locale_state::remember_start_locale();
    use std::os::unix::ffi::OsStrExt;
    let environment_items = std::env::vars_os()
        .map(|(variable_name, variable_value)| {
            (
                variable_name.as_bytes().to_vec(),
                variable_value.as_bytes().to_vec(),
            )
        })
        .collect();
    let allowed_client_items = std::env::var("FCGI_WEB_SERVER_ADDRS")
        .map(|address_text| {
            address_text
                .split(',')
                .filter_map(|address_part| address_part.trim().parse().ok())
                .collect()
        })
        .unwrap_or_default();
    let fastcgi_work = Arc::new(FastCgiWork {
        server_listener: Arc::new(server_listener),
        gateway_context: GatewayContext {
            gateway_kind: GatewayKind::CgiFastCgi,
            // FCGI_MAX_CONNS: PHP_FCGI_CHILDREN, else 1.
            worker_count: child_count.max(1),
            environment_items,
            limit_extension_items: Vec::new(),
            pool_reporting: None,
            fastcgi_limit: nphp_sapi::fastcgi_connection::FastCgiLimit::default(),
        },
        ini_source,
        pool_name: "cgi".to_string(),
        allowed_client_items,
    });
    run_worker_pool(
        fastcgi_work,
        &WorkerPoolSetting {
            worker_count: child_count.max(1),
            max_request_count,
            thread_prefix: "nphp-cgi".to_string(),
            // Without PHP_FCGI_CHILDREN, php-cgi is a single process that
            // ends after PHP_FCGI_MAX_REQUESTS.
            is_ending_with_worker: child_count == 0,
            server_scoreboard: None,
        },
        &nphp_sapi::worker_pool::PoolControl::create_control(),
    );
    ExitCode::SUCCESS
}

/// php-src's `fcgi_listen()`: `host:port` (an empty host or `*`: every
/// address), a port, or the path of a Unix socket.
fn open_bind_listener(bind_path: &str) -> Option<ServerListener> {
    if let Some((host_name, port_text)) = bind_path.rsplit_once(':')
        && !bind_path.starts_with('/')
    {
        let port_number = parse_leading_number(port_text);
        if !(1..=65535).contains(&port_number) {
            return None;
        }
        let host_name = host_name.trim_start_matches('[').trim_end_matches(']');
        let bind_host = if host_name.is_empty() || host_name == "*" {
            "0.0.0.0"
        } else {
            host_name
        };
        return std::net::TcpListener::bind((bind_host, port_number as u16))
            .ok()
            .map(ServerListener::Tcp);
    }
    if !bind_path.is_empty()
        && bind_path
            .chars()
            .all(|path_char| path_char.is_ascii_digit())
    {
        let port_number = parse_leading_number(bind_path);
        return std::net::TcpListener::bind(("0.0.0.0", port_number as u16))
            .ok()
            .map(ServerListener::Tcp);
    }
    let socket_path = std::path::Path::new(bind_path);
    let _ = std::fs::remove_file(socket_path);
    std::os::unix::net::UnixListener::bind(socket_path)
        .ok()
        .map(ServerListener::Unix)
}

/// php-src's `fcgi_is_fastcgi()`: standard input is a socket that listens
/// (the web server started php-cgi as a FastCGI server).
fn is_listening_socket(socket_fd: libc::c_int) -> bool {
    let mut accepting_value: libc::c_int = 0;
    let mut value_size = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
    // SAFETY: getsockopt() writes at most `value_size` bytes into the int.
    let socket_result = unsafe {
        libc::getsockopt(
            socket_fd,
            libc::SOL_SOCKET,
            libc::SO_ACCEPTCONN,
            (&mut accepting_value as *mut libc::c_int).cast(),
            &mut value_size,
        )
    };
    socket_result == 0 && accepting_value != 0
}

/// The listening socket on standard input.
fn take_standard_input_listener() -> ServerListener {
    use std::os::fd::FromRawFd;
    // SAFETY: getsockname() fills the zeroed address; descriptor 0 is a
    // listening socket (is_listening_socket()) this process now owns.
    unsafe {
        let mut socket_address: libc::sockaddr_storage = std::mem::zeroed();
        let mut address_size = std::mem::size_of::<libc::sockaddr_storage>() as libc::socklen_t;
        libc::getsockname(
            0,
            (&mut socket_address as *mut libc::sockaddr_storage).cast(),
            &mut address_size,
        );
        if i32::from(socket_address.ss_family) == libc::AF_UNIX {
            ServerListener::Unix(std::os::unix::net::UnixListener::from_raw_fd(0))
        } else {
            ServerListener::Tcp(std::net::TcpListener::from_raw_fd(0))
        }
    }
}

/// php-cgi refuses its options when the query string (which Apache passes
/// as arguments when it has no `=`) starts with `-` once decoded: a
/// request can't hand it options.
fn is_option_injection() -> bool {
    let Some(query_string) = std::env::var_os("QUERY_STRING") else {
        return false;
    };
    use std::os::unix::ffi::OsStrExt;
    let query_bytes = query_string.as_bytes();
    if query_bytes.contains(&b'=') {
        return false;
    }
    let decoded_bytes = nphp_ext_api::sapi_request::decode_form_bytes(query_bytes);
    decoded_bytes
        .iter()
        .find(|decoded_byte| **decoded_byte > b' ')
        .is_some_and(|first_byte| *first_byte == b'-')
}

/// C's `atoi()`: the leading number, 0 when there is none.
fn parse_leading_number(number_text: &str) -> i64 {
    let trimmed_text = number_text.trim_start();
    let digit_end = trimmed_text
        .char_indices()
        .find(|(char_index, digit_char)| {
            !(digit_char.is_ascii_digit() || (*char_index == 0 && matches!(digit_char, '-' | '+')))
        })
        .map_or(trimmed_text.len(), |(char_index, _)| char_index);
    trimmed_text[..digit_end].parse::<i64>().unwrap_or(0)
}

/// php-cgi's usage text.
fn print_cgi_usage(program_name: &[u8]) {
    let program_text = match program_name
        .iter()
        .rposition(|name_byte| *name_byte == b'/')
    {
        Some(slash_index) => String::from_utf8_lossy(&program_name[slash_index + 1..]).into_owned(),
        None => "php-cgi".to_string(),
    };
    print!(
        "Usage: {program_text} [-q] [-h] [-s] [-v] [-i] [-f <file>]\n       \
{program_text} <file> [args...]\n  \
-a               Run interactively\n  \
-b <address:port>|<port> Bind Path for external FASTCGI Server mode\n  \
-C               Do not chdir to the script's directory\n  \
-c <path>|<file> Look for php.ini file in this directory\n  \
-n               No php.ini file will be used\n  \
-d foo[=bar]     Define INI entry foo with value 'bar'\n  \
-e               Generate extended information for debugger/profiler\n  \
-f <file>        Parse <file>.  Implies `-q'\n  \
-h               This help\n  \
-i               PHP information\n  \
-l               Syntax check only (lint)\n  \
-m               Show compiled in modules\n  \
-q               Quiet-mode.  Suppress HTTP Header output.\n  \
-s               Display colour syntax highlighted source.\n  \
-v               Version number\n  \
-w               Display source with stripped comments and whitespace.\n  \
-T <count>       Measure execution time of script repeated <count> times.\n"
    );
    let _ = std::io::stdout().flush();
}

/// A CGI program's response: the CGI headers (unless `-q`) and the body
/// on standard output; log messages on standard error.
struct StandardOutputSink {
    is_sending_head: bool,
}

impl ResponseSink for StandardOutputSink {
    fn send_output(
        &mut self,
        response_head: Option<&ResponseHead>,
        body_bytes: &[u8],
        _is_last: bool,
    ) -> bool {
        let mut standard_output = std::io::stdout().lock();
        if let Some(response_head) = response_head
            && self.is_sending_head
            && standard_output
                .write_all(&format_cgi_head(response_head))
                .is_err()
        {
            return false;
        }
        standard_output.write_all(body_bytes).is_ok() && standard_output.flush().is_ok()
    }

    fn send_log_message(&mut self, message_text: &str) {
        let _ = writeln!(std::io::stderr(), "{message_text}");
    }
}

/// A connection from a client `FCGI_WEB_SERVER_ADDRS` allows.
pub fn is_client_allowed(
    connection_stream: &ConnectionStream,
    allowed_client_items: &[std::net::IpAddr],
) -> bool {
    if allowed_client_items.is_empty() {
        return true;
    }
    match connection_stream {
        ConnectionStream::Tcp(tcp_stream) => tcp_stream
            .peer_addr()
            .is_ok_and(|peer_address| allowed_client_items.contains(&peer_address.ip())),
        ConnectionStream::Unix(_) => true,
    }
}
