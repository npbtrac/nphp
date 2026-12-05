//! The signals that control a server, as php-fpm's master takes them
//! (`fpm_signals.c`, `fpm_events.c`): `SIGTERM` and `SIGINT` stop at once,
//! `SIGQUIT` stops gracefully (the requests that run finish first),
//! `SIGUSR1` opens the log files again, `SIGUSR2` reloads gracefully.
//!
//! As php-fpm does, the handlers only write the signal's number into a
//! pipe (async-signal-safe); the server's main thread reads it and acts.
//! No signal mask is changed, so what a script starts (`proc_open()`,
//! `exec()`) gets the default handlers, as after any `exec()`.

use std::os::fd::RawFd;
use std::sync::atomic::{AtomicI32, Ordering};

/// What a signal asks of the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlSignal {
    /// `SIGTERM`, `SIGINT`: stop now.
    FastStop,
    /// `SIGQUIT`: stop once the running requests are done (within
    /// `process_control_timeout`).
    GracefulStop,
    /// `SIGUSR1`: open the log files again.
    ReopenLogs,
    /// `SIGUSR2`: read the configuration again and start new workers; the
    /// old ones finish their requests.
    GracefulReload,
}

static SIGNAL_WRITE_FD: AtomicI32 = AtomicI32::new(-1);
static SIGNAL_READ_FD: AtomicI32 = AtomicI32::new(-1);

extern "C" fn handle_control_signal(signal_number: libc::c_int) {
    let write_fd = SIGNAL_WRITE_FD.load(Ordering::Relaxed);
    if write_fd < 0 {
        return;
    }
    let signal_byte = signal_number as u8;
    // SAFETY: write() is async-signal-safe; errno is saved and restored
    // around it, as a handler must.
    unsafe {
        let errno_pointer = libc::__errno_location();
        let saved_errno = *errno_pointer;
        libc::write(
            write_fd,
            (&signal_byte as *const u8).cast::<libc::c_void>(),
            1,
        );
        *errno_pointer = saved_errno;
    }
}

/// Installs the handlers (once). After this, [`wait_for_control_signal`]
/// returns the signals received.
pub fn install_control_handlers() -> std::io::Result<()> {
    if SIGNAL_READ_FD.load(Ordering::SeqCst) >= 0 {
        return Ok(());
    }
    let mut pipe_fd_items = [0 as libc::c_int; 2];
    // SAFETY: pipe2() fills two descriptors; sigaction() installs a
    // handler that only writes to the pipe.
    unsafe {
        if libc::pipe2(
            pipe_fd_items.as_mut_ptr(),
            libc::O_CLOEXEC | libc::O_NONBLOCK,
        ) != 0
        {
            return Err(std::io::Error::last_os_error());
        }
        SIGNAL_READ_FD.store(pipe_fd_items[0], Ordering::SeqCst);
        SIGNAL_WRITE_FD.store(pipe_fd_items[1], Ordering::SeqCst);
        for signal_number in [
            libc::SIGTERM,
            libc::SIGINT,
            libc::SIGQUIT,
            libc::SIGUSR1,
            libc::SIGUSR2,
        ] {
            let mut signal_action: libc::sigaction = std::mem::zeroed();
            signal_action.sa_sigaction = handle_control_signal as *const () as usize;
            signal_action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut signal_action.sa_mask);
            if libc::sigaction(signal_number, &signal_action, std::ptr::null_mut()) != 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
    }
    Ok(())
}

/// Waits for the next control signal, at most `wait_limit` (`None`: no
/// limit). `None` when the time passed.
pub fn wait_for_control_signal(wait_limit: Option<std::time::Duration>) -> Option<ControlSignal> {
    let read_fd: RawFd = SIGNAL_READ_FD.load(Ordering::SeqCst);
    if read_fd < 0 {
        std::thread::sleep(wait_limit.unwrap_or(std::time::Duration::from_secs(3600)));
        return None;
    }
    let deadline = wait_limit.map(|wait_limit| std::time::Instant::now() + wait_limit);
    loop {
        let mut signal_byte = 0u8;
        // SAFETY: a one-byte read into a local from the non-blocking pipe.
        let read_size = unsafe {
            libc::read(
                read_fd,
                (&mut signal_byte as *mut u8).cast::<libc::c_void>(),
                1,
            )
        };
        if read_size == 1 {
            match i32::from(signal_byte) {
                libc::SIGTERM | libc::SIGINT => return Some(ControlSignal::FastStop),
                libc::SIGQUIT => return Some(ControlSignal::GracefulStop),
                libc::SIGUSR1 => return Some(ControlSignal::ReopenLogs),
                libc::SIGUSR2 => return Some(ControlSignal::GracefulReload),
                _ => continue,
            }
        }
        let timeout_millis = match deadline {
            None => -1,
            Some(deadline) => {
                let now = std::time::Instant::now();
                if now >= deadline {
                    return None;
                }
                (deadline - now).as_millis().min(i32::MAX as u128) as i32
            }
        };
        let mut poll_item = libc::pollfd {
            fd: read_fd,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: poll() on the pipe's read end.
        unsafe {
            libc::poll(&mut poll_item, 1, timeout_millis.max(0));
        }
    }
}

/// php-fpm's time settings (`fpm_conf_set_time()`): a number of seconds,
/// or with `s`, `m`, `h` or `d`.
pub fn parse_time_setting(setting_text: &str) -> Option<std::time::Duration> {
    let setting_text = setting_text.trim();
    let (number_text, unit_seconds) = match setting_text.chars().last()? {
        's' => (&setting_text[..setting_text.len() - 1], 1),
        'm' => (&setting_text[..setting_text.len() - 1], 60),
        'h' => (&setting_text[..setting_text.len() - 1], 3600),
        'd' => (&setting_text[..setting_text.len() - 1], 86400),
        _ => (setting_text, 1),
    };
    let number_value = number_text.trim().parse::<u64>().ok()?;
    Some(std::time::Duration::from_secs(
        number_value.checked_mul(unit_seconds)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_time_settings() {
        assert_eq!(
            parse_time_setting("10"),
            Some(std::time::Duration::from_secs(10))
        );
        assert_eq!(
            parse_time_setting("2m"),
            Some(std::time::Duration::from_secs(120))
        );
        assert_eq!(
            parse_time_setting("1s"),
            Some(std::time::Duration::from_secs(1))
        );
        assert_eq!(parse_time_setting("x"), None);
    }
}
