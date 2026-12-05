//! `max_execution_time` (php-src's `zend_set_timeout()`).
//!
//! On Linux, php-src measures the time a script runs in CPU time, not
//! wall-clock time: `setitimer(ITIMER_PROF)` counts the time the process
//! spends running (user and system), so `sleep()` and waiting for a
//! database don't count. nphp runs one request per thread, so it uses the
//! per-thread equivalent, as php-src's thread-safe build does
//! (`zend_max_execution_timer.c`): a POSIX timer on the thread's CPU-time
//! clock (`CLOCK_THREAD_CPUTIME_ID`) that sends a signal to that thread
//! alone. The signal handler only marks the request as timed out in the
//! thread's counters (`allocation_counter::note_execution_timeout()`);
//! the engine checks that mark after every instruction, with the memory
//! limit, and stops the script with PHP's fatal error "Maximum execution
//! time of N seconds exceeded".
//!
//! Elsewhere than on Linux there is no timer: the setting is kept but
//! never fires.

use std::cell::Cell;

thread_local! {
    /// The seconds the timer was last armed with (php-src's
    /// `EG(timeout_seconds)`), for the error message.
    static ARMED_SECONDS: Cell<i64> = const { Cell::new(0) };
}

/// Arms the timer of this thread for `timeout_seconds` of CPU time from
/// now (0 or less disarms it), replacing any earlier one: what
/// `set_time_limit()` and `ini_set('max_execution_time')` do.
pub fn arm_execution_timer(timeout_seconds: i64) {
    ARMED_SECONDS.with(|armed_seconds| armed_seconds.set(timeout_seconds));
    // php-src ignores values its timer can't hold.
    let timeout_seconds = if (0..=999_999_999).contains(&timeout_seconds) {
        timeout_seconds
    } else {
        0
    };
    platform_timer::set_timer_seconds(timeout_seconds);
}

/// Disarms the timer of this thread (the request is over).
pub fn disarm_execution_timer() {
    platform_timer::set_timer_seconds(0);
}

/// The seconds the timer was armed with, for the message of the fatal
/// error.
pub fn read_armed_seconds() -> i64 {
    ARMED_SECONDS.with(Cell::get)
}

/// PHP's message: "Maximum execution time of 1 second exceeded".
pub fn format_timeout_message(timeout_seconds: i64) -> String {
    format!(
        "Maximum execution time of {timeout_seconds} second{} exceeded",
        if timeout_seconds == 1 { "" } else { "s" }
    )
}

#[cfg(target_os = "linux")]
mod platform_timer {
    use std::cell::Cell;
    use std::sync::Once;

    /// The thread's timer; deleted when the thread ends.
    struct ThreadTimer {
        timer_handle: Cell<Option<libc::timer_t>>,
    }

    impl Drop for ThreadTimer {
        fn drop(&mut self) {
            if let Some(timer_handle) = self.timer_handle.take() {
                // SAFETY: the handle came from timer_create() on this
                // thread and is deleted once.
                unsafe {
                    libc::timer_delete(timer_handle);
                }
            }
        }
    }

    thread_local! {
        static THREAD_TIMER: ThreadTimer = const {
            ThreadTimer {
                timer_handle: Cell::new(None),
            }
        };
    }

    static HANDLER_SETUP: Once = Once::new();

    /// The signal the timers send: the first real-time signal, as
    /// php-src's timers use (`SIGRTMIN`).
    fn find_timer_signal() -> libc::c_int {
        libc::SIGRTMIN()
    }

    extern "C" fn handle_timer_signal(_signal_number: libc::c_int) {
        nphp_runtime::allocation_counter::note_execution_timeout();
    }

    /// Installs the handler once for the process. `SA_RESTART`: a system
    /// call the signal interrupts goes on.
    fn install_signal_handler() {
        HANDLER_SETUP.call_once(|| {
            // SAFETY: a zeroed sigaction with a handler that only writes
            // one thread-local number, which is async-signal-safe.
            unsafe {
                let mut signal_action: libc::sigaction = std::mem::zeroed();
                signal_action.sa_sigaction = handle_timer_signal as *const () as usize;
                signal_action.sa_flags = libc::SA_RESTART | libc::SA_ONSTACK;
                libc::sigemptyset(&mut signal_action.sa_mask);
                libc::sigaction(find_timer_signal(), &signal_action, std::ptr::null_mut());
            }
        });
    }

    /// This thread's timer, created the first time it is needed.
    fn find_thread_timer() -> Option<libc::timer_t> {
        THREAD_TIMER
            .try_with(|thread_timer| {
                if let Some(timer_handle) = thread_timer.timer_handle.get() {
                    return Some(timer_handle);
                }
                install_signal_handler();
                // SAFETY: the sigevent asks for the signal to go to this
                // thread (its kernel id); timer_create() fills the handle.
                let timer_handle = unsafe {
                    let mut signal_event: libc::sigevent = std::mem::zeroed();
                    signal_event.sigev_notify = libc::SIGEV_THREAD_ID;
                    signal_event.sigev_signo = find_timer_signal();
                    signal_event.sigev_notify_thread_id = libc::gettid();
                    let mut timer_handle: libc::timer_t = std::ptr::null_mut();
                    if libc::timer_create(
                        libc::CLOCK_THREAD_CPUTIME_ID,
                        &mut signal_event,
                        &mut timer_handle,
                    ) != 0
                    {
                        return None;
                    }
                    timer_handle
                };
                thread_timer.timer_handle.set(Some(timer_handle));
                Some(timer_handle)
            })
            .ok()
            .flatten()
    }

    pub(super) fn set_timer_seconds(timeout_seconds: i64) {
        if timeout_seconds <= 0 {
            // Disarming a timer that was never created needs none.
            let existing_timer = THREAD_TIMER
                .try_with(|thread_timer| thread_timer.timer_handle.get())
                .ok()
                .flatten();
            if let Some(timer_handle) = existing_timer {
                // SAFETY: a zeroed itimerspec disarms the timer.
                unsafe {
                    let timer_value: libc::itimerspec = std::mem::zeroed();
                    libc::timer_settime(timer_handle, 0, &timer_value, std::ptr::null_mut());
                }
            }
            return;
        }
        let Some(timer_handle) = find_thread_timer() else {
            return;
        };
        // SAFETY: a one-shot timer of `timeout_seconds`.
        unsafe {
            let mut timer_value: libc::itimerspec = std::mem::zeroed();
            timer_value.it_value.tv_sec = timeout_seconds as libc::time_t;
            libc::timer_settime(timer_handle, 0, &timer_value, std::ptr::null_mut());
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod platform_timer {
    pub(super) fn set_timer_seconds(_timeout_seconds: i64) {}
}
