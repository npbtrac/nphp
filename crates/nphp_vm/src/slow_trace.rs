//! The stack trace of a slow request, for php-fpm's slow log
//! (`request_slowlog_timeout`, `slowlog`).
//!
//! php-fpm's master stops a child that has run a request for too long
//! with `ptrace()` and reads the engine's call frames out of its memory
//! (`fpm_php_trace.c`). nphp's workers are threads of one process, so the
//! server's monitor asks the worker's thread instead: it sends the thread
//! a signal ([`request_thread_trace`]) whose handler only marks the
//! thread's counters (`allocation_counter::note_trace_request()`); the
//! engine sees the mark after the running instruction, as it sees a
//! timeout, hands its call frames to the sink the server set for the
//! thread ([`set_trace_sink`]), and goes on with the script. A request
//! blocked in one built-in function (`sleep()`, a database query) is
//! traced when that function returns, with the function still on top of
//! the trace, as php-fpm shows it.

use std::cell::RefCell;

/// One call in a slow log trace: php-fpm's `[0x...] function() file:line`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlowTraceFrame {
    /// Where the frame lives (php-fpm prints the address of the
    /// `zend_execute_data`).
    pub frame_address: usize,
    /// The function's name (no class), or `[INCLUDE_OR_EVAL]` for an
    /// included file or `eval()`'d code.
    pub function_name: String,
    /// The file and line of the call.
    pub file_path: String,
    pub line_number: u32,
}

/// The payload a request ended by php-fpm's `request_terminate_timeout`
/// unwinds with: the engine stops at once (no shutdown functions, no
/// output flushed), and the worker that catches it closes the connection
/// and is replaced, as php-fpm's master kills the child.
pub struct RequestTermination;

/// Ends the request the thread `thread_handle` runs
/// (`request_terminate_timeout`): after its running instruction (or when
/// the built-in function it waits in returns) it unwinds with
/// [`RequestTermination`].
pub fn request_thread_termination(thread_handle: libc::pthread_t) {
    platform_signal::send_termination_signal(thread_handle);
}

/// What receives a thread's trace.
pub type TraceSink = Box<dyn Fn(&[SlowTraceFrame])>;

thread_local! {
    static TRACE_SINK: RefCell<Option<TraceSink>> = const { RefCell::new(None) };
}

/// Sets (or, with `None`, removes) the sink of this thread's traces.
pub fn set_trace_sink(trace_sink: Option<TraceSink>) {
    TRACE_SINK.with(|sink_cell| *sink_cell.borrow_mut() = trace_sink);
}

/// Hands a trace to this thread's sink, if it has one.
pub(crate) fn deliver_trace(frame_items: &[SlowTraceFrame]) {
    TRACE_SINK.with(|sink_cell| {
        if let Some(trace_sink) = sink_cell.borrow().as_ref() {
            trace_sink(frame_items);
        }
    });
}

/// Asks the thread `thread_handle` for the trace of the request it runs.
/// The handler is installed the first time.
pub fn request_thread_trace(thread_handle: libc::pthread_t) {
    platform_signal::send_trace_signal(thread_handle);
}

/// Installs the handler of the trace signal for the process (done before
/// any request runs, so a signal never finds the default action).
pub fn install_trace_handler() {
    platform_signal::install_signal_handler();
}

#[cfg(target_os = "linux")]
mod platform_signal {
    use std::sync::Once;

    static HANDLER_SETUP: Once = Once::new();

    /// The second real-time signal (the timers of `max_execution_time`
    /// use the first).
    fn find_trace_signal() -> libc::c_int {
        libc::SIGRTMIN() + 1
    }

    /// The third real-time signal: `request_terminate_timeout`.
    fn find_termination_signal() -> libc::c_int {
        libc::SIGRTMIN() + 2
    }

    extern "C" fn handle_trace_signal(_signal_number: libc::c_int) {
        nphp_runtime::allocation_counter::note_trace_request();
    }

    extern "C" fn handle_termination_signal(_signal_number: libc::c_int) {
        nphp_runtime::allocation_counter::note_request_termination();
    }

    pub(super) fn install_signal_handler() {
        HANDLER_SETUP.call_once(|| {
            for (signal_number, signal_handler) in [
                (
                    find_trace_signal(),
                    handle_trace_signal as extern "C" fn(libc::c_int),
                ),
                (find_termination_signal(), handle_termination_signal),
            ] {
                // SAFETY: a zeroed sigaction with a handler that only
                // writes one thread-local number, which is
                // async-signal-safe.
                unsafe {
                    let mut signal_action: libc::sigaction = std::mem::zeroed();
                    signal_action.sa_sigaction = signal_handler as *const () as usize;
                    signal_action.sa_flags = libc::SA_RESTART | libc::SA_ONSTACK;
                    libc::sigemptyset(&mut signal_action.sa_mask);
                    libc::sigaction(signal_number, &signal_action, std::ptr::null_mut());
                }
            }
        });
    }

    pub(super) fn send_termination_signal(thread_handle: libc::pthread_t) {
        install_signal_handler();
        // SAFETY: as for the trace signal; the handler only marks the
        // thread's counters.
        unsafe {
            libc::pthread_kill(thread_handle, find_termination_signal());
        }
    }

    pub(super) fn send_trace_signal(thread_handle: libc::pthread_t) {
        install_signal_handler();
        // SAFETY: the handle is a live worker thread's (the caller keeps
        // its slot until the thread ends); the signal only marks its
        // counters.
        unsafe {
            libc::pthread_kill(thread_handle, find_trace_signal());
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod platform_signal {
    pub(super) fn install_signal_handler() {}

    pub(super) fn send_trace_signal(_thread_handle: libc::pthread_t) {}

    pub(super) fn send_termination_signal(_thread_handle: libc::pthread_t) {}
}
