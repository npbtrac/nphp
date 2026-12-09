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
//! (`error_log`, `process_control_timeout`) and a pool section with
//! `listen`, `listen.mode`, `pm.max_children` (the number of workers),
//! `pm.max_requests`, `pm.status_path`, `pm.status_listen`, `ping.path`,
//! `ping.response`, `access.log`, `access.format`,
//! `access.suppress_path[]`, `slowlog`, `request_slowlog_timeout`,
//! `request_slowlog_trace_depth`, `php_value[...]`,
//! `php_admin_value[...]`, `php_flag[...]`, `php_admin_flag[...]`,
//! `env[...]`, `clear_env` and `security.limit_extensions`. Command-line
//! options win over it.
//!
//! The master takes php-fpm's signals: `SIGUSR2` reads the configuration
//! again and starts new workers on the same socket while the old ones
//! finish their requests (php-fpm's `process_control_timeout` can cut
//! them; nphp's threads always finish), `SIGUSR1` opens the logs again,
//! `SIGQUIT` stops once the running requests are done (at most
//! `process_control_timeout`; 0, the default, waits for them), `SIGTERM`
//! and `SIGINT` stop at once.

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use nphp_sapi::access_log::{DEFAULT_ACCESS_FORMAT, LogFile, check_access_format};
use nphp_sapi::cgi_gateway::{AccessSetting, GatewayContext, GatewayKind, PoolReporting};
use nphp_sapi::fastcgi_connection::serve_fastcgi_connection;
use nphp_sapi::sapi_module::{FPM_EXTENSION, SERVER_TEST_EXTENSION, is_test_hook_enabled};
use nphp_sapi::server_log::{open_log_file, reopen_log_file, write_log_line};
use nphp_sapi::server_scoreboard::{ServerScoreboard, set_current_scoreboard};
use nphp_sapi::server_signal::{
    ControlSignal, install_control_handlers, parse_time_setting, wait_for_control_signal,
};
use nphp_sapi::slow_log::{
    SlowLogSetting, install_trace_sink, set_monitor_setting, set_terminate_setting,
    spawn_slow_monitor, spawn_terminate_monitor,
};
use nphp_sapi::status_page::StatusSetting;
use nphp_sapi::worker_pool::{
    ConnectionStream, JobEnd, JobTake, PoolControl, PoolSetting as WorkerPoolSetting, PoolWork,
    ServerListener, WorkerEvent, WorkerState, spawn_worker_pool,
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
  --max-body-size <size>
                        The largest request body read (8M, 1G; default
                        512M); a larger one is answered 413
  -c <path>             Look for php.ini in this file or folder
  -n                    No php.ini file
  -d <name>=<value>     An INI setting
  --settings <file>     PHP settings as JSON, as in {\"memory_limit\": \"256M\"};
                        -d wins over them
  -t                    Check the configuration and exit

Signals: SIGUSR2 reloads the configuration gracefully, SIGUSR1 opens the
log files again, SIGQUIT stops once the running requests are done,
SIGTERM and SIGINT stop at once.";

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
    /// `[global] process_control_timeout`: how long a graceful stop waits
    /// for the running requests (0: as long as they take).
    process_control_timeout: Duration,
    /// `pm.status_path`, `ping.path`, `ping.response`.
    status_setting: StatusSetting,
    /// `pm.status_listen`: a second socket that answers the status page
    /// (php-fpm's `<pool>_status` pool, two workers).
    status_listen_address: Option<String>,
    /// `access.log`.
    access_log_path: Option<String>,
    /// `access.format`.
    access_format: Option<String>,
    /// `access.suppress_path[]`.
    suppress_path_items: Vec<String>,
    /// `slowlog`.
    slowlog_path: Option<String>,
    /// `request_slowlog_timeout` (0: no slow log).
    slowlog_timeout: Duration,
    /// `request_slowlog_trace_depth`.
    trace_depth: usize,
    /// `request_terminate_timeout` (0: none): a request running longer
    /// is ended, as php-fpm kills its child.
    terminate_timeout: Duration,
    /// `--max-body-size`: the largest request body read.
    max_body_size: usize,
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
            process_control_timeout: Duration::ZERO,
            status_setting: StatusSetting {
                status_path: None,
                ping_path: None,
                ping_response: "pong".to_string(),
            },
            status_listen_address: None,
            access_log_path: None,
            access_format: None,
            suppress_path_items: Vec::new(),
            slowlog_path: None,
            slowlog_timeout: Duration::ZERO,
            trace_depth: 20,
            terminate_timeout: Duration::ZERO,
            max_body_size: nphp_sapi::fastcgi_connection::DEFAULT_MAX_BODY_SIZE,
        }
    }
}

/// What the command line says, kept for a reload.
struct FpmOption {
    ini_source: IniSource,
    config_path: Option<String>,
    listen_override: Option<String>,
    worker_override: Option<usize>,
    max_request_override: Option<usize>,
    max_body_override: Option<usize>,
}

/// The pools of one configuration: a reload starts new ones and stops
/// these.
struct FpmGeneration {
    pool_control_items: Vec<Arc<PoolControl>>,
}

/// What every generation shares: the sockets, the scoreboard and the
/// access log.
struct FpmShared {
    server_listener: Arc<ServerListener>,
    status_listener: Option<Arc<ServerListener>>,
    server_scoreboard: Arc<ServerScoreboard>,
    /// The access log, with the path it was opened from.
    access_log: Option<Arc<LogFile>>,
}

/// `nphp fpm ...`.
pub fn run_fpm_command(arg_items: &[String]) -> ExitCode {
    let mut fpm_option = FpmOption {
        ini_source: IniSource {
            is_server_sapi: true,
            sapi_ini_name: Some("php-fpm-fcgi.ini"),
            ..IniSource::default()
        },
        config_path: None,
        listen_override: None,
        worker_override: None,
        max_request_override: None,
        max_body_override: None,
    };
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
            "--listen" => take_value("--listen")
                .map(|listen_value| fpm_option.listen_override = Some(listen_value)),
            "-y" | "--fpm-config" => take_value("--fpm-config")
                .map(|path_value| fpm_option.config_path = Some(path_value)),
            "--workers" => take_value("--workers").and_then(|count_text| {
                parse_count(&count_text)
                    .map(|worker_count| fpm_option.worker_override = Some(worker_count))
            }),
            "--max-requests" => take_value("--max-requests").and_then(|count_text| {
                parse_count(&count_text)
                    .map(|max_count| fpm_option.max_request_override = Some(max_count))
            }),
            "--max-body-size" => take_value("--max-body-size").and_then(|size_text| {
                parse_size_option(&size_text)
                    .map(|size_value| fpm_option.max_body_override = Some(size_value))
            }),
            "-c" => take_value("-c")
                .map(|path_value| fpm_option.ini_source.path_override = Some(path_value)),
            "-n" => {
                fpm_option.ini_source.is_ignored = true;
                Ok(())
            }
            "-d" => take_value("-d")
                .map(|define_text| fpm_option.ini_source.define_items.push(define_text)),
            "--settings" => take_value("--settings").and_then(|file_path| {
                fpm_option
                    .ini_source
                    .read_setting_option(&file_path)
                    .map_err(|error_text| {
                        eprintln!("nphp fpm: {error_text}");
                        ExitCode::FAILURE
                    })
            }),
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
                    fpm_option
                        .ini_source
                        .define_items
                        .push(define_text.to_string());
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
    let Some(pool_setting) = load_pool_setting(&fpm_option) else {
        return ExitCode::from(78);
    };
    // As php-fpm's `-t`, the check opens the error log too.
    if let Some(error_log_path) = &pool_setting.error_log_path
        && let Err(open_error) = open_log_file(error_log_path)
    {
        write_log_line(
            "ERROR",
            &format!("failed to open error_log ({error_log_path}): {open_error}"),
        );
        return ExitCode::from(78);
    }
    if is_test_only {
        write_log_line(
            "NOTICE",
            &format!(
                "configuration file {} test is successful",
                fpm_option.config_path.as_deref().unwrap_or("(none)")
            ),
        );
        return ExitCode::SUCCESS;
    }
    let open_listener = |listen_address: &str| match ServerListener::open_listener(
        listen_address,
        pool_setting.listen_mode,
    ) {
        Ok(server_listener) => Some(Arc::new(server_listener)),
        Err(error_text) => {
            write_log_line("ERROR", &error_text);
            None
        }
    };
    let Some(server_listener) = open_listener(&pool_setting.listen_address) else {
        return ExitCode::from(78);
    };
    let status_listener = match &pool_setting.status_listen_address {
        Some(status_address) => match open_listener(status_address) {
            Some(status_listener) => Some(status_listener),
            None => return ExitCode::from(78),
        },
        None => None,
    };
    let access_log = match open_access_log(&pool_setting) {
        Ok(access_log) => access_log,
        Err(()) => return ExitCode::from(78),
    };
    let ini_source = build_pool_ini_source(&fpm_option, &pool_setting);
    start_unit_cache(&ini_source);
    nphp_sapi::locale_state::remember_start_locale();
    let server_scoreboard = ServerScoreboard::create_scoreboard(&pool_setting.pool_name);
    {
        let queue_listener = server_listener.clone();
        server_scoreboard
            .set_listen_queue_reader(Box::new(move || queue_listener.read_listen_queue()));
    }
    set_current_scoreboard(Some(server_scoreboard.clone()));
    set_monitor_setting(build_slow_setting(&pool_setting), &pool_setting.pool_name);
    spawn_slow_monitor(server_scoreboard.clone());
    set_terminate_setting(
        (!pool_setting.terminate_timeout.is_zero()).then_some(pool_setting.terminate_timeout),
        &pool_setting.pool_name,
    );
    spawn_terminate_monitor(server_scoreboard.clone());
    if let Err(install_error) = install_control_handlers() {
        write_log_line(
            "ERROR",
            &format!("failed to install the signal handlers: {install_error}"),
        );
        return ExitCode::from(78);
    }
    let mut fpm_shared = FpmShared {
        server_listener,
        status_listener,
        server_scoreboard,
        access_log,
    };
    write_log_line(
        "NOTICE",
        &format!("fpm is running, pid {}", std::process::id()),
    );
    let mut current_generation = start_fpm_generation(&pool_setting, ini_source, &fpm_shared);
    write_log_line("NOTICE", "ready to handle connections");
    let mut current_setting = pool_setting;
    loop {
        match wait_for_control_signal(None) {
            None => {}
            Some(ControlSignal::ReopenLogs) => reopen_fpm_logs(&fpm_shared),
            Some(ControlSignal::GracefulReload) => {
                write_log_line("NOTICE", "Reloading in progress ...");
                let Some(new_setting) = load_pool_setting(&fpm_option) else {
                    write_log_line(
                        "ERROR",
                        "the configuration could not be loaded: the running pool goes on",
                    );
                    continue;
                };
                if let Some(next_generation) =
                    reload_fpm_pool(&fpm_option, &current_setting, &new_setting, &mut fpm_shared)
                {
                    let old_generation =
                        std::mem::replace(&mut current_generation, next_generation);
                    // The old workers finish the requests they have (a
                    // thread can't be killed, so they always do), then
                    // end; the kept-alive connections they wait on close.
                    stop_fpm_generation(&old_generation);
                    current_setting = new_setting;
                    write_log_line(
                        "NOTICE",
                        &format!("fpm is running, pid {}", std::process::id()),
                    );
                    write_log_line("NOTICE", "ready to handle connections");
                }
            }
            Some(ControlSignal::GracefulStop) => {
                write_log_line("NOTICE", "Finishing ...");
                stop_fpm_generation(&current_generation);
                let wait_limit = (!current_setting.process_control_timeout.is_zero())
                    .then_some(current_setting.process_control_timeout);
                for pool_control in &current_generation.pool_control_items {
                    if !pool_control.wait_for_workers(wait_limit) {
                        write_log_line(
                            "WARNING",
                            "process_control_timeout passed: the running requests are cut",
                        );
                        break;
                    }
                }
                break;
            }
            Some(ControlSignal::FastStop) => {
                write_log_line("NOTICE", "Terminating ...");
                stop_fpm_generation(&current_generation);
                break;
            }
        }
    }
    for listen_address in std::iter::once(&current_setting.listen_address)
        .chain(current_setting.status_listen_address.iter())
    {
        if listen_address.starts_with('/') {
            let _ = std::fs::remove_file(listen_address);
        }
    }
    write_log_line("NOTICE", "exiting, bye-bye!");
    ExitCode::SUCCESS
}

/// Reads the configuration file and applies the command line's options;
/// `None` (the error logged) when it is wrong.
fn load_pool_setting(fpm_option: &FpmOption) -> Option<PoolSetting> {
    let mut pool_setting = PoolSetting::default();
    if let Some(config_path) = &fpm_option.config_path {
        match std::fs::read_to_string(config_path) {
            Ok(config_text) => {
                if let Err(error_text) = read_pool_config(&config_text, &mut pool_setting) {
                    write_log_line(
                        "ERROR",
                        &format!("failed to load configuration file '{config_path}': {error_text}"),
                    );
                    return None;
                }
            }
            Err(read_error) => {
                write_log_line(
                    "ERROR",
                    &format!("failed to open configuration file '{config_path}': {read_error}"),
                );
                return None;
            }
        }
    }
    if let Some(listen_value) = &fpm_option.listen_override {
        pool_setting.listen_address = listen_value.clone();
    }
    if let Some(worker_count) = fpm_option.worker_override {
        pool_setting.worker_count = worker_count;
    }
    if let Some(max_count) = fpm_option.max_request_override {
        pool_setting.max_request_count = max_count;
    }
    if let Some(max_size) = fpm_option.max_body_override {
        pool_setting.max_body_size = max_size;
    }
    let pool_name = &pool_setting.pool_name;
    if pool_setting.worker_count == 0 {
        write_log_line(
            "ERROR",
            &format!("[pool {pool_name}] pm.max_children must be a positive value"),
        );
        return None;
    }
    if let Some(access_format) = &pool_setting.access_format
        && let Err(error_text) = check_access_format(access_format)
    {
        write_log_line("ERROR", &format!("[pool {pool_name}] {error_text}"));
        write_log_line(
            "ERROR",
            &format!("[pool {pool_name}] wrong format for access.format '{access_format}'"),
        );
        return None;
    }
    if !pool_setting.slowlog_timeout.is_zero() && pool_setting.slowlog_path.is_none() {
        write_log_line(
            "ERROR",
            &format!(
                "[pool {pool_name}] 'slowlog' must be specified for use with 'request_slowlog_timeout'"
            ),
        );
        return None;
    }
    // php-fpm's `pm.status_listen` answers the status page at `/` when
    // `pm.status_path` isn't set.
    if pool_setting.status_listen_address.is_some()
        && pool_setting.status_setting.status_path.is_none()
    {
        pool_setting.status_setting.status_path = Some("/".to_string());
    }
    Some(pool_setting)
}

/// The pool's `php_value`s come before `-d`, which wins.
fn build_pool_ini_source(fpm_option: &FpmOption, pool_setting: &PoolSetting) -> IniSource {
    let mut ini_source = fpm_option.ini_source.clone();
    let mut define_items = pool_setting.ini_define_items.clone();
    define_items.append(&mut ini_source.define_items);
    ini_source.define_items = define_items;
    ini_source
}

/// The access log of a pool, opened (`Err` when it can't be, logged).
fn open_access_log(pool_setting: &PoolSetting) -> Result<Option<Arc<LogFile>>, ()> {
    let Some(access_log_path) = &pool_setting.access_log_path else {
        return Ok(None);
    };
    match LogFile::open_log(access_log_path) {
        Ok(log_file) => Ok(Some(Arc::new(log_file))),
        Err(open_error) => {
            write_log_line(
                "ERROR",
                &format!(
                    "[pool {}] cannot open access log ({access_log_path}): {open_error}",
                    pool_setting.pool_name
                ),
            );
            Err(())
        }
    }
}

fn build_slow_setting(pool_setting: &PoolSetting) -> Option<SlowLogSetting> {
    let slowlog_path = pool_setting.slowlog_path.as_ref()?;
    if pool_setting.slowlog_timeout.is_zero() {
        return None;
    }
    Some(SlowLogSetting {
        slowlog_path: slowlog_path.clone(),
        slowlog_timeout: pool_setting.slowlog_timeout,
        trace_depth: pool_setting.trace_depth,
    })
}

/// Starts the workers of a configuration: the pool on the shared socket,
/// and the status pool on `pm.status_listen`'s.
fn start_fpm_generation(
    pool_setting: &PoolSetting,
    ini_source: IniSource,
    fpm_shared: &FpmShared,
) -> FpmGeneration {
    let make_reporting = |access_log: Option<&Arc<LogFile>>| PoolReporting {
        pool_name: pool_setting.pool_name.clone(),
        server_scoreboard: fpm_shared.server_scoreboard.clone(),
        status_setting: pool_setting.status_setting.clone(),
        access_setting: access_log.map(|log_file| AccessSetting {
            log_file: log_file.clone(),
            access_format: pool_setting
                .access_format
                .clone()
                .unwrap_or_else(|| DEFAULT_ACCESS_FORMAT.to_string()),
            suppress_path_items: pool_setting.suppress_path_items.clone(),
        }),
    };
    let make_work = |server_listener: &Arc<ServerListener>,
                     pool_name: String,
                     worker_count: usize,
                     pool_reporting: PoolReporting| {
        Arc::new(FastCgiWork {
            server_listener: server_listener.clone(),
            gateway_context: GatewayContext {
                gateway_kind: GatewayKind::ProcessManager,
                worker_count,
                environment_items: build_worker_environment(pool_setting),
                limit_extension_items: pool_setting.limit_extension_items.clone(),
                pool_reporting: Some(pool_reporting),
                fastcgi_limit: nphp_sapi::fastcgi_connection::FastCgiLimit {
                    max_body_size: pool_setting.max_body_size,
                    ..nphp_sapi::fastcgi_connection::FastCgiLimit::default()
                },
            },
            ini_source: ini_source.clone(),
            pool_name,
            allowed_client_items: Vec::new(),
        })
    };
    let mut pool_control_items = vec![spawn_worker_pool(
        make_work(
            &fpm_shared.server_listener,
            pool_setting.pool_name.clone(),
            pool_setting.worker_count,
            make_reporting(fpm_shared.access_log.as_ref()),
        ),
        WorkerPoolSetting {
            worker_count: pool_setting.worker_count,
            max_request_count: pool_setting.max_request_count,
            thread_prefix: "nphp-worker".to_string(),
            is_ending_with_worker: false,
            server_scoreboard: Some(fpm_shared.server_scoreboard.clone()),
        },
    )];
    if let Some(status_listener) = &fpm_shared.status_listener {
        // php-fpm's `<pool>_status`: two workers, which show the main
        // pool's scoreboard and aren't on it.
        pool_control_items.push(spawn_worker_pool(
            make_work(
                status_listener,
                format!("{}_status", pool_setting.pool_name),
                2,
                make_reporting(None),
            ),
            WorkerPoolSetting {
                worker_count: 2,
                max_request_count: 0,
                thread_prefix: "nphp-status".to_string(),
                is_ending_with_worker: false,
                server_scoreboard: None,
            },
        ));
    }
    FpmGeneration { pool_control_items }
}

fn stop_fpm_generation(fpm_generation: &FpmGeneration) {
    for pool_control in &fpm_generation.pool_control_items {
        pool_control.stop_pool();
    }
}

/// `SIGUSR2`: applies the new configuration and starts its workers;
/// `None` when it can't be applied (the running pool goes on).
fn reload_fpm_pool(
    fpm_option: &FpmOption,
    current_setting: &PoolSetting,
    new_setting: &PoolSetting,
    fpm_shared: &mut FpmShared,
) -> Option<FpmGeneration> {
    // The sockets are kept (php-fpm hands them to its new master): a new
    // `listen` takes a restart.
    if new_setting.listen_address != current_setting.listen_address
        || new_setting.status_listen_address != current_setting.status_listen_address
    {
        write_log_line(
            "WARNING",
            "listen and pm.status_listen keep their sockets on a reload: restart nphp fpm to change them",
        );
    }
    if new_setting.error_log_path != current_setting.error_log_path
        && let Some(error_log_path) = &new_setting.error_log_path
        && let Err(open_error) = open_log_file(error_log_path)
    {
        write_log_line(
            "ERROR",
            &format!("failed to open error_log ({error_log_path}): {open_error}"),
        );
    }
    if new_setting.access_log_path != current_setting.access_log_path {
        fpm_shared.access_log = open_access_log(new_setting).ok()?;
    }
    let ini_source = build_pool_ini_source(fpm_option, new_setting);
    // The compiled files are dropped, as a new master starts with an
    // empty OPcache; the cache's settings are read again.
    if let Some(code_cache) = nphp_ext_api::code_cache::find_code_cache() {
        code_cache.reset_code_cache();
    }
    start_unit_cache(&ini_source);
    fpm_shared.server_scoreboard.restart_counters();
    set_monitor_setting(build_slow_setting(new_setting), &new_setting.pool_name);
    set_terminate_setting(
        (!new_setting.terminate_timeout.is_zero()).then_some(new_setting.terminate_timeout),
        &new_setting.pool_name,
    );
    Some(start_fpm_generation(new_setting, ini_source, fpm_shared))
}

/// `SIGUSR1`: the error log and the access log are opened again (after
/// logrotate moved them).
fn reopen_fpm_logs(fpm_shared: &FpmShared) {
    match reopen_log_file() {
        Some(Ok(())) => write_log_line("NOTICE", "error log file re-opened"),
        Some(Err(_)) => write_log_line("ERROR", "unable to re-opened error log file"),
        None => {}
    }
    if let Some(access_log) = &fpm_shared.access_log {
        match access_log.reopen_log() {
            Ok(()) => write_log_line("NOTICE", "access log file re-opened"),
            Err(_) => write_log_line("ERROR", "unable to re-opened access log file"),
        }
    }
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
    /// Shared by the generations of workers a reload starts.
    pub server_listener: Arc<ServerListener>,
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

    fn take_job(&self, pool_control: &PoolControl) -> JobTake<ConnectionStream> {
        loop {
            let connection_stream = match self.server_listener.accept_until_stopped(pool_control) {
                JobTake::Taken(connection_stream) => connection_stream,
                other_take => return other_take,
            };
            if crate::cgi_main::is_client_allowed(&connection_stream, &self.allowed_client_items) {
                return JobTake::Taken(connection_stream);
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
            WorkerEvent::Terminated {
                thread_number,
                lifetime,
                ..
            } => write_log_line(
                "WARNING",
                &format!(
                    "[pool {pool_name}] child {thread_number} exited on signal 15 (SIGTERM) after {}.{:06} seconds from start",
                    lifetime.as_secs(),
                    lifetime.subsec_micros()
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

    fn prepare_worker(&self, worker_state: &WorkerState) {
        // The slow log's trace of this worker's request.
        if let Some(worker_slot) = &worker_state.worker_slot {
            install_trace_sink(worker_slot.clone());
        }
    }
}

fn parse_count(count_text: &str) -> Result<usize, ExitCode> {
    count_text.trim().parse::<usize>().map_err(|_| {
        eprintln!("error: not a number: {count_text:?}\n\n{FPM_USAGE_TEXT}");
        ExitCode::from(2)
    })
}

/// A size given as PHP's INI quantities are (`512`, `8M`, `1G`), for
/// `--max-body-size`.
pub(crate) fn parse_size_option(size_text: &str) -> Result<usize, ExitCode> {
    let (size_value, size_error) =
        nphp_ext_api::ini_syntax::parse_quantity_with_error(size_text.trim().as_bytes(), false);
    match usize::try_from(size_value) {
        Ok(size_value) if size_error.is_none() && !size_text.trim().is_empty() => Ok(size_value),
        _ => {
            eprintln!("error: not a size: {size_text:?} (bytes, or with K, M or G)");
            Err(ExitCode::from(2))
        }
    }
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
        let setting_value = setting_value.as_str();
        if section_name == "global" {
            match setting_name {
                "error_log" => pool_setting.error_log_path = Some(setting_value.to_string()),
                "process_control_timeout" => {
                    pool_setting.process_control_timeout = parse_time_setting(setting_value)
                        .ok_or_else(|| {
                            format!("invalid process_control_timeout '{setting_value}'")
                        })?;
                }
                _ => {}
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
            ("pm.status_path", None) => {
                pool_setting.status_setting.status_path = Some(setting_value.to_string());
            }
            ("pm.status_listen", None) => {
                pool_setting.status_listen_address = Some(setting_value.to_string());
            }
            ("ping.path", None) => {
                pool_setting.status_setting.ping_path = Some(setting_value.to_string());
            }
            ("ping.response", None) => {
                pool_setting.status_setting.ping_response = setting_value.to_string();
            }
            ("access.log", None) => pool_setting.access_log_path = Some(setting_value.to_string()),
            ("access.format", None) => {
                pool_setting.access_format = Some(setting_value.to_string());
            }
            (_, Some(("access.suppress_path", _))) => pool_setting
                .suppress_path_items
                .push(setting_value.to_string()),
            ("slowlog", None) => pool_setting.slowlog_path = Some(setting_value.to_string()),
            ("request_slowlog_timeout", None) => {
                pool_setting.slowlog_timeout = parse_time_setting(setting_value)
                    .ok_or_else(|| format!("invalid request_slowlog_timeout '{setting_value}'"))?;
            }
            ("request_terminate_timeout", None) => {
                pool_setting.terminate_timeout =
                    parse_time_setting(setting_value).ok_or_else(|| {
                        format!("invalid request_terminate_timeout '{setting_value}'")
                    })?;
            }
            ("request_slowlog_trace_depth", None) => {
                pool_setting.trace_depth = setting_value.parse().map_err(|_| {
                    format!("invalid request_slowlog_trace_depth '{setting_value}'")
                })?;
            }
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

/// A value in double quotes loses them, and `\"` and `\\` in it become
/// `"` and `\` (the INI scanner's escapes, which `access.format` needs).
fn strip_config_quotes(value_text: &str) -> String {
    let Some(quoted_text) = value_text
        .strip_prefix('"')
        .and_then(|rest_text| rest_text.strip_suffix('"'))
    else {
        return value_text.to_string();
    };
    let mut plain_text = String::with_capacity(quoted_text.len());
    let mut char_iter = quoted_text.chars().peekable();
    while let Some(quoted_char) = char_iter.next() {
        if quoted_char == '\\'
            && let Some(escaped_char @ ('"' | '\\')) = char_iter.peek().copied()
        {
            plain_text.push(escaped_char);
            char_iter.next();
            continue;
        }
        plain_text.push(quoted_char);
    }
    plain_text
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
