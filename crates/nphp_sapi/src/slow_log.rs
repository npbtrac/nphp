//! php-fpm's slow log (`request_slowlog_timeout`, `slowlog`,
//! `request_slowlog_trace_depth`; `fpm_request.c` and `fpm_php_trace.c`).
//!
//! A monitor thread looks at the scoreboard (php-fpm's master does it at
//! each heartbeat, a third of the timeout); a request running for longer
//! than the timeout is reported once in the error log (`executing too
//! slow`) and its worker is asked for its PHP stack trace
//! (`nphp_vm::slow_trace`), which it appends to the slow log in php-fpm's
//! format:
//!
//! ```text
//!
//! [05-Dec-2026 19:44:27]  [pool www] pid 1765512
//! script_filename = /srv/www/slow.php
//! [0x00007a1772413180] usleep() /srv/www/slow.php:2
//! [0x00007a1772413130] inner_wait() /srv/www/slow.php:3
//! ```

use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::server_log::{format_fpm_log_time, write_log_line};
use crate::server_scoreboard::{ServerScoreboard, WorkerSlot};

/// The slow log's settings.
#[derive(Debug, Clone)]
pub struct SlowLogSetting {
    pub slowlog_path: String,
    /// `request_slowlog_timeout`.
    pub slowlog_timeout: Duration,
    /// `request_slowlog_trace_depth` (20 by default).
    pub trace_depth: usize,
}

/// The settings the monitor follows (a reload changes them).
static MONITOR_SETTING: Mutex<Option<(SlowLogSetting, String)>> = Mutex::new(None);

/// Sets the settings of the monitor (`None`: no slow log), with the
/// pool's name.
pub fn set_monitor_setting(slow_setting: Option<SlowLogSetting>, pool_name: &str) {
    *MONITOR_SETTING
        .lock()
        .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner()) =
        slow_setting.map(|slow_setting| (slow_setting, pool_name.to_string()));
}

fn read_monitor_setting() -> Option<(SlowLogSetting, String)> {
    MONITOR_SETTING
        .lock()
        .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner())
        .clone()
}

/// Starts the monitor thread of a scoreboard.
pub fn spawn_slow_monitor(server_scoreboard: Arc<ServerScoreboard>) {
    nphp_vm::slow_trace::install_trace_handler();
    let _ = std::thread::Builder::new()
        .name("nphp-slowlog".to_string())
        .spawn(move || {
            loop {
                let Some((slow_setting, pool_name)) = read_monitor_setting() else {
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                };
                // php-fpm's heartbeat: a third of the timeout, at most a
                // second here so a changed setting is seen soon.
                let tick_time = (slow_setting.slowlog_timeout / 3)
                    .clamp(Duration::from_millis(50), Duration::from_secs(1));
                std::thread::sleep(tick_time);
                server_scoreboard.check_slow_requests(
                    slow_setting.slowlog_timeout,
                    &|slot_state, running_time| {
                        let request_description = &slot_state.request_description;
                        write_log_line(
                            "WARNING",
                            &format!(
                                "[pool {pool_name}] child {}, script '{}' (request: \"{} {}{}{}\") executing too slow ({}.{:06} sec), logging",
                                slot_state.thread_number,
                                purify_file_name(&request_description.script_filename),
                                request_description.request_method,
                                request_description.request_uri,
                                if request_description.query_string.is_empty() {
                                    ""
                                } else {
                                    "?"
                                },
                                request_description.query_string,
                                running_time.as_secs(),
                                running_time.subsec_micros()
                            ),
                        );
                    },
                );
            }
        });
}

/// The `request_terminate_timeout` the monitor follows, with the pool's
/// name.
static TERMINATE_SETTING: Mutex<Option<(Duration, String)>> = Mutex::new(None);

/// Sets `request_terminate_timeout` (`None`: requests are never ended).
pub fn set_terminate_setting(terminate_timeout: Option<Duration>, pool_name: &str) {
    *TERMINATE_SETTING
        .lock()
        .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner()) =
        terminate_timeout.map(|terminate_timeout| (terminate_timeout, pool_name.to_string()));
}

/// Starts the thread that ends the requests running longer than
/// `request_terminate_timeout`: php-fpm's master logs `execution timed
/// out ..., terminating` and kills the child; here the worker's thread is
/// told to stop the request ([`nphp_vm::slow_trace::request_thread_termination`]),
/// its connection is closed and a new worker takes its place.
pub fn spawn_terminate_monitor(server_scoreboard: Arc<ServerScoreboard>) {
    nphp_vm::slow_trace::install_trace_handler();
    let _ = std::thread::Builder::new()
        .name("nphp-terminate".to_string())
        .spawn(move || {
            loop {
                let terminate_setting = TERMINATE_SETTING
                    .lock()
                    .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner())
                    .clone();
                let Some((terminate_timeout, pool_name)) = terminate_setting else {
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                };
                let tick_time = (terminate_timeout / 10)
                    .clamp(Duration::from_millis(50), Duration::from_secs(1));
                std::thread::sleep(tick_time);
                server_scoreboard.check_overdue_requests(
                    terminate_timeout,
                    &|slot_state, running_time| {
                        let request_description = &slot_state.request_description;
                        write_log_line(
                            "WARNING",
                            &format!(
                                "[pool {pool_name}] child {}, script '{}' (request: \"{} {}{}{}\") execution timed out ({}.{:06} sec), terminating",
                                slot_state.thread_number,
                                purify_file_name(&request_description.script_filename),
                                request_description.request_method,
                                request_description.request_uri,
                                if request_description.query_string.is_empty() {
                                    ""
                                } else {
                                    "?"
                                },
                                request_description.query_string,
                                running_time.as_secs(),
                                running_time.subsec_micros()
                            ),
                        );
                    },
                );
            }
        });
}

/// Sets the trace sink of the calling worker thread: the trace goes to
/// the slow log the monitor's setting names, with the script of the
/// worker's request.
pub fn install_trace_sink(worker_slot: Arc<WorkerSlot>) {
    nphp_vm::slow_trace::set_trace_sink(Some(Box::new(move |frame_items| {
        let Some((slow_setting, pool_name)) = read_monitor_setting() else {
            return;
        };
        let slot_state = worker_slot.read_state();
        let thread_number = slot_state.thread_number;
        write_log_line(
            "NOTICE",
            &format!("child {thread_number} stopped for tracing"),
        );
        write_log_line("NOTICE", &format!("about to trace {thread_number}"));
        let mut trace_text = format!(
            "\n[{}]  [pool {pool_name}] pid {thread_number}\nscript_filename = {}\n",
            format_fpm_log_time(),
            slot_state.request_description.script_filename
        );
        for slow_frame in frame_items.iter().take(slow_setting.trace_depth.max(1)) {
            trace_text.push_str(&format!(
                "[0x{:016x}] {}() {}:{}\n",
                slow_frame.frame_address,
                slow_frame.function_name,
                slow_frame.file_path,
                slow_frame.line_number
            ));
        }
        match std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&slow_setting.slowlog_path)
        {
            Ok(mut slowlog_file) => {
                let _ = slowlog_file.write_all(trace_text.as_bytes());
            }
            Err(open_error) => write_log_line(
                "ERROR",
                &format!(
                    "unable to open slowlog ({}): {open_error}",
                    slow_setting.slowlog_path
                ),
            ),
        }
        write_log_line("NOTICE", &format!("finished trace of {thread_number}"));
    })));
}

/// php-fpm's `str_purify_filename()`: characters that aren't printable
/// become `?`.
fn purify_file_name(file_name: &str) -> String {
    file_name
        .chars()
        .map(|file_char| {
            if file_char.is_control() {
                '?'
            } else {
                file_char
            }
        })
        .collect()
}
