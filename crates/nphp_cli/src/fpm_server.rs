//! `nphp fpm`: a FastCGI server for nginx, Caddy or Apache, in place of
//! php-fpm (php-src's `sapi/fpm`).
//!
//! ```text
//! nphp fpm [--listen 127.0.0.1:9000 | --listen /run/nphp.sock]
//!          [-y fpm.conf] [--workers 5] [--max-requests 0]
//!          [-c php.ini] [-n] [-d name=value]... [-t]
//! ```
//!
//! One process serves a pool of worker threads (php-fpm forks worker
//! processes; nphp's compiled units are shared between threads, see
//! `nphp_vm::unit_cache`). Each worker runs one request at a time, with
//! its own engine state: a request starts from a fresh engine (no
//! globals, classes, constants, INI changes, output buffers, sessions or
//! resources of an earlier request), in its own working folder and file
//! mask (`unshare(CLONE_FS)` gives each thread its own). A Rust panic in
//! a request (a bug in nphp) ends only that worker: the connection is
//! closed without an answer (the web server answers 502, as when a
//! php-fpm child crashes), the worker's state is thrown away, and a new
//! worker takes its place. A worker is also replaced after
//! `pm.max_requests` requests.
//!
//! The configuration file follows php-fpm's: a `[global]` section
//! (`error_log`) and a pool section with `listen`, `listen.mode`,
//! `pm.max_children` (the number of workers), `pm.max_requests`,
//! `php_value[...]`, `php_admin_value[...]`, `php_flag[...]`,
//! `php_admin_flag[...]`, `env[...]`, `clear_env` and
//! `security.limit_extensions`. Command-line options win over it.

use std::io::Write;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, OnceLock, mpsc};

use crate::fpm_request::{
    ConnectionEnd, ConnectionStream, FPM_EXTENSION, FPM_TEST_EXTENSION, PoolContext, WorkerState,
    serve_connection,
};
use crate::ini_loading::IniSource;

const FPM_USAGE_TEXT: &str = "\
Usage: nphp fpm [options]

  --listen <address>    127.0.0.1:9000, [::1]:9000, 9000 (all addresses)
                        or the path of a Unix socket (default: the
                        configuration's, else 127.0.0.1:9000)
  -y, --fpm-config <file>
                        A php-fpm configuration file ([global] and one pool)
  --workers <count>     Worker threads (pm.max_children; default 5)
  --max-requests <count>
                        Requests a worker serves before it is replaced
                        (pm.max_requests; default 0: never)
  -c <path>             Look for php.ini in this file or folder
  -n                    No php.ini file
  -d <name>=<value>     An INI setting
  -t                    Check the configuration and exit";

/// The pool's settings, from the configuration file and the options.
#[derive(Debug, Clone)]
struct PoolSetting {
    pool_name: String,
    listen_address: String,
    listen_mode: u32,
    worker_count: usize,
    max_request_count: usize,
    clear_environment: bool,
    environment_items: Vec<(String, String)>,
    ini_define_items: Vec<String>,
    limit_extension_items: Vec<String>,
    error_log_path: Option<String>,
}

impl Default for PoolSetting {
    fn default() -> Self {
        Self {
            pool_name: "www".to_string(),
            listen_address: "127.0.0.1:9000".to_string(),
            listen_mode: 0o660,
            worker_count: 5,
            max_request_count: 0,
            clear_environment: true,
            environment_items: Vec::new(),
            ini_define_items: Vec::new(),
            limit_extension_items: vec![".php".to_string(), ".phar".to_string()],
            error_log_path: None,
        }
    }
}

/// The listening socket.
enum ServerListener {
    Tcp(std::net::TcpListener),
    Unix(std::os::unix::net::UnixListener),
}

impl ServerListener {
    fn accept_connection(&self) -> std::io::Result<ConnectionStream> {
        match self {
            ServerListener::Tcp(tcp_listener) => tcp_listener
                .accept()
                .map(|(tcp_stream, _)| ConnectionStream::Tcp(tcp_stream)),
            ServerListener::Unix(unix_listener) => unix_listener
                .accept()
                .map(|(unix_stream, _)| ConnectionStream::Unix(unix_stream)),
        }
    }
}

/// Why a worker thread ended.
enum WorkerExit {
    Retired(usize),
    Panicked(usize, String),
    Failed(usize),
}

/// `nphp fpm ...`.
pub fn run_fpm_command(arg_items: &[String]) -> ExitCode {
    let mut ini_source = IniSource {
        is_server_sapi: true,
        ..IniSource::default()
    };
    let mut config_path = None;
    let mut listen_override = None;
    let mut worker_override = None;
    let mut max_request_override = None;
    let mut is_test_only = false;
    let mut arg_iter = arg_items.iter();
    while let Some(arg_text) = arg_iter.next() {
        let mut take_value = |option_name: &str| -> Result<String, ExitCode> {
            arg_iter.next().cloned().ok_or_else(|| {
                eprintln!("error: {option_name} needs a value\n\n{FPM_USAGE_TEXT}");
                ExitCode::from(2)
            })
        };
        let option_result = match arg_text.as_str() {
            "--listen" => {
                take_value("--listen").map(|listen_value| listen_override = Some(listen_value))
            }
            "-y" | "--fpm-config" => {
                take_value("--fpm-config").map(|path_value| config_path = Some(path_value))
            }
            "--workers" => take_value("--workers").and_then(|count_text| {
                parse_count(&count_text).map(|worker_count| worker_override = Some(worker_count))
            }),
            "--max-requests" => take_value("--max-requests").and_then(|count_text| {
                parse_count(&count_text).map(|max_count| max_request_override = Some(max_count))
            }),
            "-c" => take_value("-c").map(|path_value| ini_source.path_override = Some(path_value)),
            "-n" => {
                ini_source.is_ignored = true;
                Ok(())
            }
            "-d" => take_value("-d").map(|define_text| ini_source.define_items.push(define_text)),
            "-t" | "--test" => {
                is_test_only = true;
                Ok(())
            }
            "-h" | "--help" => {
                println!("{FPM_USAGE_TEXT}");
                return ExitCode::SUCCESS;
            }
            _ => {
                if let Some(define_text) = arg_text.strip_prefix("-d")
                    && !define_text.is_empty()
                {
                    ini_source.define_items.push(define_text.to_string());
                    Ok(())
                } else {
                    eprintln!("error: unexpected argument {arg_text:?}\n\n{FPM_USAGE_TEXT}");
                    Err(ExitCode::from(2))
                }
            }
        };
        if let Err(exit_code) = option_result {
            return exit_code;
        }
    }
    let mut pool_setting = PoolSetting::default();
    if let Some(config_path) = &config_path {
        match std::fs::read_to_string(config_path) {
            Ok(config_text) => {
                if let Err(error_text) = read_pool_config(&config_text, &mut pool_setting) {
                    write_log_line(
                        "ERROR",
                        &format!("failed to load configuration file '{config_path}': {error_text}"),
                    );
                    return ExitCode::from(78);
                }
            }
            Err(read_error) => {
                write_log_line(
                    "ERROR",
                    &format!("failed to open configuration file '{config_path}': {read_error}"),
                );
                return ExitCode::from(78);
            }
        }
    }
    if let Some(listen_value) = listen_override {
        pool_setting.listen_address = listen_value;
    }
    if let Some(worker_count) = worker_override {
        pool_setting.worker_count = worker_count;
    }
    if let Some(max_count) = max_request_override {
        pool_setting.max_request_count = max_count;
    }
    if pool_setting.worker_count == 0 {
        write_log_line(
            "ERROR",
            &format!(
                "[pool {}] pm.max_children must be a positive value",
                pool_setting.pool_name
            ),
        );
        return ExitCode::from(78);
    }
    if let Some(error_log_path) = &pool_setting.error_log_path {
        open_log_file(error_log_path);
    }
    // The pool's `php_value`s come before `-d`, which wins.
    let mut define_items = pool_setting.ini_define_items.clone();
    define_items.append(&mut ini_source.define_items);
    ini_source.define_items = define_items;
    if is_test_only {
        write_log_line(
            "NOTICE",
            &format!(
                "configuration file {} test is successful",
                config_path.as_deref().unwrap_or("(none)")
            ),
        );
        return ExitCode::SUCCESS;
    }
    let server_listener = match open_listener(&pool_setting) {
        Ok(server_listener) => Arc::new(server_listener),
        Err(error_text) => {
            write_log_line("ERROR", &error_text);
            return ExitCode::from(78);
        }
    };
    // The bytecode cache, shared by every worker (OPcache's settings).
    let configured_setting = crate::php_cli::create_vm_setting(&ini_source);
    if nphp_vm::unit_cache::is_cache_configured_on(&configured_setting.configured_ini_items) {
        nphp_vm::unit_cache::enable_unit_cache_with(
            nphp_vm::unit_cache::UnitCacheSetting::read_configured_setting(
                &configured_setting.configured_ini_items,
            ),
        );
    }
    drop(configured_setting);
    let pool_context = Arc::new(PoolContext {
        pool_name: pool_setting.pool_name.clone(),
        worker_count: pool_setting.worker_count,
        environment_items: build_worker_environment(&pool_setting),
        limit_extension_items: pool_setting.limit_extension_items.clone(),
    });
    let ini_source = Arc::new(ini_source);
    crate::fpm_request::remember_start_locale();
    write_log_line(
        "NOTICE",
        &format!("fpm is running, pid {}", std::process::id()),
    );
    let (exit_sender, exit_receiver) = mpsc::channel();
    for worker_number in 0..pool_setting.worker_count {
        start_worker(
            worker_number,
            &server_listener,
            &pool_context,
            &ini_source,
            pool_setting.max_request_count,
            &exit_sender,
        );
    }
    write_log_line("NOTICE", "ready to handle connections");
    // The supervisor: a worker that ended is replaced.
    while let Ok(worker_exit) = exit_receiver.recv() {
        let worker_number = match worker_exit {
            WorkerExit::Retired(worker_number) => worker_number,
            WorkerExit::Panicked(worker_number, panic_text) => {
                write_log_line(
                    "WARNING",
                    &format!(
                        "[pool {}] worker {worker_number} panicked ({panic_text}); its state is discarded and a new worker started",
                        pool_context.pool_name
                    ),
                );
                worker_number
            }
            WorkerExit::Failed(worker_number) => {
                // accept() keeps failing (no more descriptors): wait
                // before trying again.
                std::thread::sleep(std::time::Duration::from_millis(100));
                worker_number
            }
        };
        start_worker(
            worker_number,
            &server_listener,
            &pool_context,
            &ini_source,
            pool_setting.max_request_count,
            &exit_sender,
        );
    }
    ExitCode::SUCCESS
}

fn parse_count(count_text: &str) -> Result<usize, ExitCode> {
    count_text.trim().parse::<usize>().map_err(|_| {
        eprintln!("error: not a number: {count_text:?}\n\n{FPM_USAGE_TEXT}");
        ExitCode::from(2)
    })
}

/// Reads a php-fpm configuration file into the pool's settings.
fn read_pool_config(config_text: &str, pool_setting: &mut PoolSetting) -> Result<(), String> {
    let mut section_name = String::new();
    for (line_index, raw_line) in config_text.lines().enumerate() {
        let line_text = raw_line.trim();
        if line_text.is_empty() || line_text.starts_with(';') || line_text.starts_with('#') {
            continue;
        }
        if let Some(section_text) = line_text
            .strip_prefix('[')
            .and_then(|rest_text| rest_text.strip_suffix(']'))
        {
            section_name = section_text.trim().to_string();
            if section_name != "global" {
                pool_setting.pool_name = section_name.clone();
            }
            continue;
        }
        let Some((setting_name, setting_value)) = line_text.split_once('=') else {
            return Err(format!("syntax error on line {}", line_index + 1));
        };
        let setting_name = setting_name.trim();
        let setting_value = strip_config_quotes(setting_value.trim());
        if section_name == "global" {
            if setting_name == "error_log" {
                pool_setting.error_log_path = Some(setting_value.to_string());
            }
            continue;
        }
        let bracket_key = setting_name
            .split_once('[')
            .and_then(|(prefix_name, rest_text)| Some((prefix_name, rest_text.strip_suffix(']')?)));
        match (setting_name, bracket_key) {
            (_, Some(("php_value" | "php_admin_value", ini_name))) => pool_setting
                .ini_define_items
                .push(format!("{ini_name}={setting_value}")),
            (_, Some(("php_flag" | "php_admin_flag", ini_name))) => {
                let flag_value = if is_config_true(setting_value) {
                    "1"
                } else {
                    "0"
                };
                pool_setting
                    .ini_define_items
                    .push(format!("{ini_name}={flag_value}"));
            }
            (_, Some(("env", variable_name))) => pool_setting
                .environment_items
                .push((variable_name.to_string(), setting_value.to_string())),
            ("listen", None) => pool_setting.listen_address = setting_value.to_string(),
            ("listen.mode", None) => {
                pool_setting.listen_mode = u32::from_str_radix(setting_value, 8)
                    .map_err(|_| format!("invalid listen.mode '{setting_value}'"))?;
            }
            ("pm.max_children", None) => {
                pool_setting.worker_count = setting_value
                    .parse()
                    .map_err(|_| format!("invalid pm.max_children '{setting_value}'"))?;
            }
            ("pm.max_requests", None) => {
                pool_setting.max_request_count = setting_value
                    .parse()
                    .map_err(|_| format!("invalid pm.max_requests '{setting_value}'"))?;
            }
            ("clear_env", None) => pool_setting.clear_environment = is_config_true(setting_value),
            ("security.limit_extensions", None) => {
                pool_setting.limit_extension_items = setting_value
                    .split_whitespace()
                    .map(str::to_string)
                    .collect();
            }
            // The process manager's other settings (pm, pm.start_servers,
            // user, group, ...) don't apply to a thread pool.
            _ => {}
        }
    }
    Ok(())
}

fn strip_config_quotes(value_text: &str) -> &str {
    value_text
        .strip_prefix('"')
        .and_then(|rest_text| rest_text.strip_suffix('"'))
        .unwrap_or(value_text)
}

fn is_config_true(value_text: &str) -> bool {
    matches!(
        value_text.to_ascii_lowercase().as_str(),
        "1" | "on" | "yes" | "true"
    )
}

/// php-fpm's `fpm_env_init_child()`: with `clear_env` (the default) the
/// worker's environment is only the pool's `env[...]`, then `USER` and
/// `HOME`; else the server's own environment and the pool's.
fn build_worker_environment(pool_setting: &PoolSetting) -> Vec<(Vec<u8>, Vec<u8>)> {
    use std::os::unix::ffi::OsStrExt;
    let mut environment_items: Vec<(Vec<u8>, Vec<u8>)> = if pool_setting.clear_environment {
        Vec::new()
    } else {
        std::env::vars_os()
            .map(|(variable_name, variable_value)| {
                (
                    variable_name.as_bytes().to_vec(),
                    variable_value.as_bytes().to_vec(),
                )
            })
            .collect()
    };
    let mut set_variable = |variable_name: &[u8], variable_value: &[u8]| match environment_items
        .iter_mut()
        .find(|(item_name, _)| item_name == variable_name)
    {
        Some(environment_item) => environment_item.1 = variable_value.to_vec(),
        None => environment_items.push((variable_name.to_vec(), variable_value.to_vec())),
    };
    for (variable_name, variable_value) in &pool_setting.environment_items {
        set_variable(variable_name.as_bytes(), variable_value.as_bytes());
    }
    if pool_setting.clear_environment {
        // SAFETY: getpwuid() reads the password database; its result is
        // copied out at once, before any other call.
        unsafe {
            let user_entry = libc::getpwuid(libc::getuid());
            if !user_entry.is_null() {
                let user_name = std::ffi::CStr::from_ptr((*user_entry).pw_name)
                    .to_bytes()
                    .to_vec();
                let home_dir = std::ffi::CStr::from_ptr((*user_entry).pw_dir)
                    .to_bytes()
                    .to_vec();
                set_variable(b"USER", &user_name);
                set_variable(b"HOME", &home_dir);
            }
        }
    }
    environment_items
}

/// Opens the listening socket: a Unix socket for a path, else TCP.
fn open_listener(pool_setting: &PoolSetting) -> Result<ServerListener, String> {
    let listen_address = pool_setting.listen_address.trim();
    if listen_address.contains('/') {
        use std::os::unix::fs::{FileTypeExt, PermissionsExt};
        let socket_path = std::path::Path::new(listen_address);
        if std::fs::symlink_metadata(socket_path)
            .is_ok_and(|path_metadata| path_metadata.file_type().is_socket())
        {
            let _ = std::fs::remove_file(socket_path);
        }
        let unix_listener =
            std::os::unix::net::UnixListener::bind(socket_path).map_err(|bind_error| {
                format!(
                    "unable to bind listening socket for address '{listen_address}': {bind_error}"
                )
            })?;
        let _ = std::fs::set_permissions(
            socket_path,
            std::fs::Permissions::from_mode(pool_setting.listen_mode),
        );
        return Ok(ServerListener::Unix(unix_listener));
    }
    let socket_address = if listen_address
        .chars()
        .all(|address_char| address_char.is_ascii_digit())
    {
        format!("0.0.0.0:{listen_address}")
    } else {
        listen_address.to_string()
    };
    let tcp_listener =
        std::net::TcpListener::bind(socket_address.as_str()).map_err(|bind_error| {
            format!("unable to bind listening socket for address '{listen_address}': {bind_error}")
        })?;
    Ok(ServerListener::Tcp(tcp_listener))
}

/// Starts a worker thread.
fn start_worker(
    worker_number: usize,
    server_listener: &Arc<ServerListener>,
    pool_context: &Arc<PoolContext>,
    ini_source: &Arc<IniSource>,
    max_request_count: usize,
    exit_sender: &mpsc::Sender<WorkerExit>,
) {
    let server_listener = server_listener.clone();
    let pool_name = pool_context.pool_name.clone();
    let pool_context = pool_context.clone();
    let ini_source = ini_source.clone();
    let exit_sender = exit_sender.clone();
    let spawn_result = std::thread::Builder::new()
        .name(format!("nphp-worker-{worker_number}"))
        // The engine runs deep PHP recursion on the heap, but parsing and
        // some built-in functions recurse on this stack.
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            let worker_exit = run_worker(
                worker_number,
                &server_listener,
                &pool_context,
                &ini_source,
                max_request_count,
            );
            let _ = exit_sender.send(worker_exit);
        });
    if spawn_result.is_err() {
        write_log_line(
            "ERROR",
            &format!("[pool {pool_name}] unable to start worker {worker_number}"),
        );
    }
}

/// A worker's life: its own working folder and file mask, its engine
/// setting, then connections until it retires or a request panics.
fn run_worker(
    worker_number: usize,
    server_listener: &ServerListener,
    pool_context: &PoolContext,
    ini_source: &IniSource,
    max_request_count: usize,
) -> WorkerExit {
    // SAFETY: unshare() and umask() change only this thread's file-system
    // attributes (after CLONE_FS is unshared).
    let start_umask = unsafe {
        #[cfg(target_os = "linux")]
        libc::unshare(libc::CLONE_FS);
        let current_umask = libc::umask(0o022);
        libc::umask(current_umask);
        current_umask
    };
    let mut base_setting = crate::php_cli::create_vm_setting(ini_source);
    base_setting.sapi_request.sapi_name = "fpm-fcgi".to_string();
    base_setting.extension_items.push(&FPM_EXTENSION);
    if std::env::var_os("NPHP_FPM_TEST_HOOKS").is_some_and(|hook_value| hook_value == "1") {
        base_setting.extension_items.push(&FPM_TEST_EXTENSION);
    }
    let mut worker_state = WorkerState {
        served_count: 0,
        max_request_count,
        base_setting,
        start_umask,
    };
    let mut failure_count = 0;
    loop {
        let connection_stream = match server_listener.accept_connection() {
            Ok(connection_stream) => connection_stream,
            Err(_) => {
                failure_count += 1;
                if failure_count > 100 {
                    return WorkerExit::Failed(worker_number);
                }
                continue;
            }
        };
        failure_count = 0;
        let serve_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            serve_connection(connection_stream, pool_context, &mut worker_state)
        }));
        match serve_result {
            Ok(ConnectionEnd::Closed) => {}
            Ok(ConnectionEnd::WorkerRetired) => {
                write_log_line(
                    "NOTICE",
                    &format!(
                        "[pool {}] worker {worker_number} served {} requests (pm.max_requests) and is replaced",
                        pool_context.pool_name, worker_state.served_count
                    ),
                );
                return WorkerExit::Retired(worker_number);
            }
            Err(panic_payload) => {
                let panic_text = panic_payload
                    .downcast_ref::<&str>()
                    .map(|panic_text| panic_text.to_string())
                    .or_else(|| panic_payload.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "unknown panic".to_string());
                return WorkerExit::Panicked(worker_number, panic_text);
            }
        }
    }
}

static LOG_FILE: OnceLock<Mutex<std::fs::File>> = OnceLock::new();

fn open_log_file(log_path: &str) {
    if let Ok(log_file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)
    {
        let _ = LOG_FILE.set(Mutex::new(log_file));
    }
}

/// A line of the server's log, as php-fpm writes it:
/// `[05-Dec-2026 15:19:15] NOTICE: message`, to the `error_log` file or
/// standard error.
pub fn write_log_line(level_label: &str, message_text: &str) {
    let log_line = format!(
        "[{}] {level_label}: {message_text}\n",
        format_fpm_log_time()
    );
    match LOG_FILE.get() {
        Some(log_file) => {
            let mut file_guard = log_file
                .lock()
                .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner());
            let _ = file_guard.write_all(log_line.as_bytes());
        }
        None => {
            let _ = std::io::stderr().write_all(log_line.as_bytes());
        }
    }
}

/// `05-Dec-2026 15:19:15`, local time.
fn format_fpm_log_time() -> String {
    const MONTH_NAME_ITEMS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let now_seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed_time| elapsed_time.as_secs() as libc::time_t);
    // SAFETY: localtime_r fills the zeroed struct.
    let local_time = unsafe {
        let mut local_time: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now_seconds, &mut local_time);
        local_time
    };
    format!(
        "{:02}-{}-{} {:02}:{:02}:{:02}",
        local_time.tm_mday,
        MONTH_NAME_ITEMS[local_time.tm_mon.clamp(0, 11) as usize],
        local_time.tm_year + 1900,
        local_time.tm_hour,
        local_time.tm_min,
        local_time.tm_sec
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_pool_config_is_read() {
        let mut pool_setting = PoolSetting::default();
        read_pool_config(
            "; comment\n[global]\nerror_log = /tmp/x.log\n[site]\nlisten = /run/site.sock\nlisten.mode = 0666\npm = static\npm.max_children = 8\npm.max_requests = 500\nphp_value[memory_limit] = 256M\nphp_admin_flag[display_errors] = off\nenv[APP_ENV] = \"production\"\nclear_env = no\nsecurity.limit_extensions = .php\n",
            &mut pool_setting,
        )
        .unwrap();
        assert_eq!(pool_setting.pool_name, "site");
        assert_eq!(pool_setting.listen_address, "/run/site.sock");
        assert_eq!(pool_setting.listen_mode, 0o666);
        assert_eq!(pool_setting.worker_count, 8);
        assert_eq!(pool_setting.max_request_count, 500);
        assert_eq!(
            pool_setting.ini_define_items,
            vec![
                "memory_limit=256M".to_string(),
                "display_errors=0".to_string()
            ]
        );
        assert_eq!(
            pool_setting.environment_items,
            vec![("APP_ENV".to_string(), "production".to_string())]
        );
        assert!(!pool_setting.clear_environment);
        assert_eq!(pool_setting.limit_extension_items, vec![".php".to_string()]);
        assert_eq!(pool_setting.error_log_path.as_deref(), Some("/tmp/x.log"));
        assert!(read_pool_config("[www]\nnot a setting\n", &mut pool_setting).is_err());
    }
}
