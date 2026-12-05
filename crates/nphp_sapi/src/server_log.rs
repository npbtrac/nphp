//! The log of a FastCGI server, as php-fpm writes it:
//! `[05-Dec-2026 15:19:15] NOTICE: message`, to the `error_log` file or
//! standard error. The file can be opened again (`SIGUSR1`).

use std::io::Write;
use std::sync::Mutex;

use crate::access_log::LogFile;

static LOG_FILE: Mutex<Option<LogFile>> = Mutex::new(None);

/// Sends the log to `log_path` from now on (php-fpm's `error_log`).
pub fn open_log_file(log_path: &str) -> std::io::Result<()> {
    let log_file = LogFile::open_log(log_path)?;
    *LOG_FILE
        .lock()
        .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner()) = Some(log_file);
    Ok(())
}

/// Opens the log file again (php-fpm's `SIGUSR1`); true when there is
/// one and it opened.
pub fn reopen_log_file() -> Option<std::io::Result<()>> {
    LOG_FILE
        .lock()
        .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner())
        .as_ref()
        .map(LogFile::reopen_log)
}

/// A line of the server's log, as php-fpm writes it:
/// `[05-Dec-2026 15:19:15] NOTICE: message`, to the `error_log` file or
/// standard error.
pub fn write_log_line(level_label: &str, message_text: &str) {
    let log_line = format!(
        "[{}] {level_label}: {message_text}\n",
        format_fpm_log_time()
    );
    write_log_bytes(log_line.as_bytes());
}

/// Bytes for the log as they are (a worker's captured output).
pub fn write_log_bytes(log_bytes: &[u8]) {
    let log_guard = LOG_FILE
        .lock()
        .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner());
    match log_guard.as_ref() {
        Some(log_file) => log_file.write_bytes(log_bytes),
        None => {
            let _ = std::io::stderr().write_all(log_bytes);
        }
    }
}

/// `05-Dec-2026 15:19:15`, local time (php-fpm's `zlog_print_time()`).
pub fn format_fpm_log_time() -> String {
    crate::status_page::format_local_time(
        crate::server_scoreboard::read_epoch_seconds(),
        "%d-%b-%Y %H:%M:%S",
    )
}
