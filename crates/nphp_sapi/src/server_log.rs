//! The log of a FastCGI server, as php-fpm writes it:
//! `[05-Dec-2026 15:19:15] NOTICE: message`, to the `error_log` file or
//! standard error.

use std::io::Write;
use std::sync::{Mutex, OnceLock};

static LOG_FILE: OnceLock<Mutex<std::fs::File>> = OnceLock::new();

pub fn open_log_file(log_path: &str) {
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
