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

use std::process::ExitCode;
use std::sync::Arc;

use nphp_sapi::cgi_gateway::{GatewayContext, GatewayKind};
use nphp_sapi::fastcgi_connection::serve_fastcgi_connection;
use nphp_sapi::sapi_module::{FPM_EXTENSION, SERVER_TEST_EXTENSION, is_test_hook_enabled};
use nphp_sapi::server_log::{open_log_file, write_log_line};
use nphp_sapi::worker_pool::{
    ConnectionStream, JobEnd, PoolSetting as WorkerPoolSetting, PoolWork, ServerListener,
    WorkerEvent, WorkerState, run_worker_pool,
};
use nphp_vm::VmSetting;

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

/// `nphp fpm ...`.
pub fn run_fpm_command(arg_items: &[String]) -> ExitCode {
    let mut ini_source = IniSource {
        is_server_sapi: true,
        sapi_ini_name: Some("php-fpm-fcgi.ini"),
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
    let server_listener =
        match ServerListener::open_listener(&pool_setting.listen_address, pool_setting.listen_mode)
        {
            Ok(server_listener) => server_listener,
            Err(error_text) => {
                write_log_line("ERROR", &error_text);
                return ExitCode::from(78);
            }
        };
    start_unit_cache(&ini_source);
    nphp_sapi::locale_state::remember_start_locale();
    write_log_line(
        "NOTICE",
        &format!("fpm is running, pid {}", std::process::id()),
    );
    let fpm_work = Arc::new(FastCgiWork {
        server_listener,
        gateway_context: GatewayContext {
            gateway_kind: GatewayKind::ProcessManager,
            worker_count: pool_setting.worker_count,
            environment_items: build_worker_environment(&pool_setting),
            limit_extension_items: pool_setting.limit_extension_items.clone(),
        },
        ini_source,
        pool_name: pool_setting.pool_name.clone(),
        allowed_client_items: Vec::new(),
    });
    let worker_pool_setting = WorkerPoolSetting {
        worker_count: pool_setting.worker_count,
        max_request_count: pool_setting.max_request_count,
        thread_prefix: "nphp-worker".to_string(),
        is_ending_with_worker: false,
    };
    write_log_line("NOTICE", "ready to handle connections");
    run_worker_pool(fpm_work, &worker_pool_setting);
    ExitCode::SUCCESS
}

/// Starts the bytecode cache every worker shares, with OPcache's
/// settings.
pub fn start_unit_cache(ini_source: &IniSource) {
    let configured_setting = crate::php_cli::create_vm_setting(ini_source);
    if nphp_vm::unit_cache::is_cache_configured_on(&configured_setting.configured_ini_items) {
        nphp_vm::unit_cache::enable_unit_cache_with(
            nphp_vm::unit_cache::UnitCacheSetting::read_configured_setting(
                &configured_setting.configured_ini_items,
            ),
        );
    }
}

/// What a FastCGI server's workers do (`nphp fpm`, `nphp-cgi -b`): accept
/// a connection and serve its requests.
pub struct FastCgiWork {
    pub server_listener: ServerListener,
    pub gateway_context: GatewayContext,
    pub ini_source: IniSource,
    /// The pool's name in the log (`www`).
    pub pool_name: String,
    /// php-cgi's `FCGI_WEB_SERVER_ADDRS`: the only clients accepted (any
    /// when empty).
    pub allowed_client_items: Vec<std::net::IpAddr>,
}

impl PoolWork for FastCgiWork {
    type WorkJob = ConnectionStream;

    fn take_job(&self) -> std::io::Result<ConnectionStream> {
        loop {
            let connection_stream = self.server_listener.accept_connection()?;
            if crate::cgi_main::is_client_allowed(&connection_stream, &self.allowed_client_items) {
                return Ok(connection_stream);
            }
            eprintln!(
                "Connection disallowed: IP address '{}' has been dropped.",
                connection_stream.describe_peer().rsplit_once(':').map_or(
                    String::new(),
                    |(peer_host, _)| peer_host
                        .trim_start_matches('[')
                        .trim_end_matches(']')
                        .to_string()
                )
            );
        }
    }

    fn create_base_setting(&self) -> VmSetting {
        let mut base_setting = crate::php_cli::create_vm_setting(&self.ini_source);
        let gateway_kind = self.gateway_context.gateway_kind;
        base_setting.sapi_request.sapi_name = gateway_kind.get_sapi_name().to_string();
        base_setting
            .extension_items
            .push(if gateway_kind == GatewayKind::ProcessManager {
                &FPM_EXTENSION
            } else {
                &nphp_sapi::sapi_module::CGI_EXTENSION
            });
        if is_test_hook_enabled() {
            base_setting.extension_items.push(&SERVER_TEST_EXTENSION);
        }
        base_setting
    }

    fn serve_job(
        &self,
        connection_stream: ConnectionStream,
        worker_state: &mut WorkerState,
    ) -> JobEnd {
        serve_fastcgi_connection(connection_stream, &self.gateway_context, worker_state)
    }

    fn report_worker_event(&self, worker_event: &WorkerEvent) {
        if self.gateway_context.gateway_kind != GatewayKind::ProcessManager {
            // php-cgi has no log of its own: only what went wrong goes to
            // standard error.
            if let WorkerEvent::Panicked { panic_text, .. } = worker_event {
                eprintln!("nphp-cgi: a request panicked ({panic_text}); a new worker started");
            }
            return;
        }
        let pool_name = &self.pool_name;
        match worker_event {
            WorkerEvent::Retired {
                worker_number,
                served_count,
            } => write_log_line(
                "NOTICE",
                &format!(
                    "[pool {pool_name}] worker {worker_number} served {served_count} requests (pm.max_requests) and is replaced"
                ),
            ),
            WorkerEvent::Panicked {
                worker_number,
                panic_text,
            } => write_log_line(
                "WARNING",
                &format!(
                    "[pool {pool_name}] worker {worker_number} panicked ({panic_text}); its state is discarded and a new worker started"
                ),
            ),
            WorkerEvent::NotStarted { worker_number } => write_log_line(
                "ERROR",
                &format!("[pool {pool_name}] unable to start worker {worker_number}"),
            ),
        }
    }

    fn is_fastcgi_logging(&self, base_setting: &VmSetting) -> bool {
        nphp_sapi::cgi_gateway::read_configured_flag(base_setting, "fastcgi.logging", true)
    }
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
