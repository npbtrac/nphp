//! The time limit (epic 16, #126, story 6): `max_execution_time`, `0`
//! (none) when nothing sets it, changed with `-d`, an ini file,
//! `ini_set` or `set_time_limit`, which start the count again. As PHP on
//! Linux, it counts the time the script works, not the time it sleeps or
//! waits: a timer on the CPU time sends a signal after each second, and
//! the signal only counts it and, when the limit passes, marks that the
//! script must stop. The code looks
//! for the mark at fixed points: interpreter mode before each step, a
//! compiled program at the head of each loop and, through the stack
//! limit its calls already check, at each call.
//!
//! In nphp the timer counts the thread's time (a script runs on one
//! thread; the web server runs several); in a compiled program it counts
//! the process's, and the mark is in the program's memory
//! (`TIME_PENDING_FIELD` and the fields after it).

/// The seconds a value of `max_execution_time` gives, as PHP reads it
/// (C's `atol`): spaces, a sign and digits; anything else ends the
/// number, and no digits give 0. 0 or less is no limit.
pub fn find_time_seconds(value_bytes: Option<&[u8]>) -> i64 {
    let value_bytes = value_bytes.unwrap_or_default();
    let mut byte_index = 0;
    while byte_index < value_bytes.len()
        && matches!(
            value_bytes[byte_index],
            b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C
        )
    {
        byte_index += 1;
    }
    let is_negative = value_bytes.get(byte_index) == Some(&b'-');
    if matches!(value_bytes.get(byte_index), Some(b'-' | b'+')) {
        byte_index += 1;
    }
    let mut seconds_value: i64 = 0;
    for &digit_byte in &value_bytes[byte_index..] {
        if !digit_byte.is_ascii_digit() {
            break;
        }
        let digit_value = i64::from(digit_byte - b'0');
        seconds_value = if is_negative {
            seconds_value.saturating_mul(10).saturating_sub(digit_value)
        } else {
            seconds_value.saturating_mul(10).saturating_add(digit_value)
        };
    }
    seconds_value
}

#[cfg(not(nphp_runtime))]
pub use thread_clock::*;

#[cfg(nphp_runtime)]
pub use program_clock::*;

/// Linux's signal for a timer on the CPU time, as PHP uses it.
const TIME_SIGNAL: u64 = 27; // SIGPROF

/// `struct sigaction` as the kernel takes it.
#[repr(C)]
struct SignalAction {
    handler_address: u64,
    action_flags: u64,
    restorer_address: u64,
    signal_mask: u64,
}

/// `struct sigevent`: 64 bytes.
#[repr(C)]
struct SignalEvent {
    event_value: u64,
    signal_number: i32,
    notify_kind: i32,
    thread_id: i32,
    padding_items: [i32; 11],
}

/// `struct itimerspec`.
#[repr(C)]
struct TimerSetting {
    interval_seconds: i64,
    interval_nanoseconds: i64,
    value_seconds: i64,
    value_nanoseconds: i64,
}

/// Linux's system call `call_number` with up to four arguments.
unsafe fn call_system(call_number: u64, argument_items: [u64; 4]) -> i64 {
    let call_result: i64;
    // Safety: the callers give system calls that only read or write the
    // memory their arguments point at, which is theirs.
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") call_number as i64 => call_result,
            in("rdi") argument_items[0],
            in("rsi") argument_items[1],
            in("rdx") argument_items[2],
            in("r10") argument_items[3],
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack),
        );
    }
    call_result
}

/// Where the kernel goes back after a signal's handler: `rt_sigreturn`.
#[unsafe(naked)]
unsafe extern "C" fn restore_after_signal() {
    core::arch::naked_asm!("mov eax, 15", "syscall");
}

/// Sets `signal_handler` for [`TIME_SIGNAL`]: system calls the signal
/// comes in go on (`SA_RESTART`).
fn install_signal_handler(signal_handler: extern "C" fn(i32)) {
    let signal_action = SignalAction {
        handler_address: signal_handler as usize as u64,
        action_flags: 0x1000_0000 | 0x0400_0000, // SA_RESTART | SA_RESTORER
        restorer_address: restore_after_signal as *const () as u64,
        signal_mask: 0,
    };
    // Safety: the action lives on the stack until the call returns, and
    // its layout is the kernel's `struct sigaction`.
    unsafe {
        call_system(
            13, // rt_sigaction
            [TIME_SIGNAL, &raw const signal_action as u64, 0, 8],
        );
    }
}

/// A timer on the clock `clock_number` that sends [`TIME_SIGNAL`] the
/// way `notify_kind` says (to `thread_id`): its number, `None` when
/// Linux gives none.
fn create_timer(clock_number: u64, notify_kind: i32, thread_id: i32) -> Option<i32> {
    let mut signal_event = SignalEvent {
        event_value: 0,
        signal_number: TIME_SIGNAL as i32,
        notify_kind,
        thread_id,
        padding_items: [0; 11],
    };
    let mut timer_number: i32 = 0;
    // Safety: both pointers are of locals that outlive the call, laid out
    // as the kernel reads and writes them.
    let call_result = unsafe {
        call_system(
            222, // timer_create
            [
                clock_number,
                &raw mut signal_event as u64,
                &raw mut timer_number as u64,
                0,
            ],
        )
    };
    (call_result == 0).then_some(timer_number)
}

/// Sends the signal after each second of the timer's clock from now on
/// when `counts_seconds`, and never again otherwise. The signal's handler
/// counts the seconds, so a new limit needs no new timer.
fn arm_timer(timer_number: i32, counts_seconds: bool) {
    let timer_setting = TimerSetting {
        interval_seconds: i64::from(counts_seconds),
        interval_nanoseconds: 0,
        value_seconds: i64::from(counts_seconds),
        value_nanoseconds: 0,
    };
    // Safety: the setting outlives the call; no old setting is asked for.
    unsafe {
        call_system(
            223, // timer_settime
            [timer_number as u64, 0, &raw const timer_setting as u64, 0],
        );
    }
}

/// How far the processor's counter goes in a few milliseconds.
const TIMER_SLACK_TICKS: u64 = 10_000_000;

/// The processor's counter of time, which takes no system call to read.
fn read_tick_count() -> u64 {
    // Safety: every x86-64 processor has the instruction.
    unsafe { core::arch::x86_64::_rdtsc() }
}

/// Whether a timer that was set at `start_ticks` may go on for a limit
/// that starts now: it was a moment ago, less than anyone can see in a limit of
/// seconds. A script that sets its limit in each turn of a loop makes
/// fewer system calls then.
fn is_timer_fresh(start_ticks: u64, now_ticks: u64) -> bool {
    start_ticks != 0 && now_ticks.wrapping_sub(start_ticks) < TIMER_SLACK_TICKS
}

/// The time limit of the thread a script runs on.
#[cfg(not(nphp_runtime))]
mod thread_clock {
    use core::cell::Cell;
    use core::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};

    /// How many threads' scripts passed their limit and haven't stopped
    /// yet: what the interpreter looks at before each step, so the look
    /// is one read; the thread's own mark says whether it is its own.
    static PENDING_COUNT: AtomicU32 = AtomicU32::new(0);

    struct ThreadClock {
        /// The thread's timer, made when a limit is set first; -1 none.
        timer_number: Cell<i32>,
        /// Set by the signal: the script passed its limit.
        is_timed_out: AtomicBool,
        /// `max_execution_time` as the script set it last, for the
        /// error's message.
        limit_seconds: AtomicI64,
        /// How many of them passed, counted by the signal.
        passed_seconds: AtomicI64,
        /// When the timer was set last ([`super::read_tick_count`]); 0
        /// when it isn't running.
        start_ticks: Cell<u64>,
    }

    impl Drop for ThreadClock {
        fn drop(&mut self) {
            if self.timer_number.get() >= 0 {
                // Safety: `timer_delete` of the thread's own timer reads no
                // memory.
                unsafe {
                    super::call_system(226, [self.timer_number.get() as u64, 0, 0, 0]); // timer_delete
                }
            }
            if self.is_timed_out.swap(false, Ordering::Relaxed) {
                PENDING_COUNT.fetch_sub(1, Ordering::Relaxed);
            }
        }
    }

    thread_local! {
        static THREAD_CLOCK: ThreadClock = const {
            ThreadClock {
                timer_number: Cell::new(-1),
                is_timed_out: AtomicBool::new(false),
                limit_seconds: AtomicI64::new(0),
                passed_seconds: AtomicI64::new(0),
                start_ticks: Cell::new(0),
            }
        };
    }

    /// Whether a script may have passed its limit: then
    /// [`take_time_out`] says whether it is this thread's.
    #[inline(always)]
    pub fn is_time_pending() -> bool {
        PENDING_COUNT.load(Ordering::Relaxed) != 0
    }

    /// Whether this thread's script passed its limit.
    #[cold]
    #[inline(never)]
    pub fn check_time_out() -> bool {
        THREAD_CLOCK
            .try_with(|thread_clock| thread_clock.is_timed_out.load(Ordering::Relaxed))
            .unwrap_or(false)
    }

    /// The limit, in seconds, when this thread's script passed it; the
    /// mark is taken away.
    #[cold]
    #[inline(never)]
    pub fn take_time_out() -> Option<i64> {
        THREAD_CLOCK
            .try_with(|thread_clock| {
                if !thread_clock.is_timed_out.swap(false, Ordering::Relaxed) {
                    return None;
                }
                PENDING_COUNT.fetch_sub(1, Ordering::Relaxed);
                Some(thread_clock.limit_seconds.load(Ordering::Relaxed))
            })
            .ok()
            .flatten()
    }

    /// The script's limit is now `limit_seconds` (none at 0 or less),
    /// counted from now.
    pub fn start_time_limit(limit_seconds: i64) {
        change_time_limit(limit_seconds, false);
    }

    /// The script ended: its timer stops.
    pub fn end_time_limit() {
        change_time_limit(0, true);
    }

    /// Sets the limit, and the timer. A timer set a moment ago goes on,
    /// also for no limit (its signal then counts nothing), so a script
    /// that sets and takes back its limit in each turn of a loop makes no
    /// system call; when the script ends, the timer stops.
    fn change_time_limit(limit_seconds: i64, is_ending: bool) {
        let _ = THREAD_CLOCK.try_with(|thread_clock| {
            thread_clock
                .limit_seconds
                .store(limit_seconds, Ordering::Relaxed);
            thread_clock.passed_seconds.store(0, Ordering::Relaxed);
            if thread_clock.is_timed_out.load(Ordering::Relaxed) {
                thread_clock.is_timed_out.store(false, Ordering::Relaxed);
                PENDING_COUNT.fetch_sub(1, Ordering::Relaxed);
                thread_clock.start_ticks.set(0);
            }
            let now_ticks = super::read_tick_count();
            let start_ticks = thread_clock.start_ticks.get();
            if !is_ending && super::is_timer_fresh(start_ticks, now_ticks) {
                return;
            }
            thread_clock.start_ticks.set(0);
            if limit_seconds <= 0 {
                // A timer that isn't running is left as it is: no system
                // call (one left running after a time out counts nothing).
                if thread_clock.timer_number.get() >= 0 && (start_ticks != 0 || is_ending) {
                    super::arm_timer(thread_clock.timer_number.get(), false);
                }
                return;
            }
            if thread_clock.timer_number.get() < 0 {
                static HANDLER_ONCE: std::sync::Once = std::sync::Once::new();
                HANDLER_ONCE.call_once(|| super::install_signal_handler(mark_time_out));
                // Safety: `gettid` touches no memory.
                let thread_id = unsafe { super::call_system(186, [0; 4]) } as i32; // gettid
                // CLOCK_THREAD_CPUTIME_ID, SIGEV_THREAD_ID.
                let Some(timer_number) = super::create_timer(3, 4, thread_id) else {
                    return;
                };
                thread_clock.timer_number.set(timer_number);
            }
            super::arm_timer(thread_clock.timer_number.get(), true);
            thread_clock.start_ticks.set(now_ticks);
        });
    }

    /// The timer's signal, on the thread that used one more second. The thread's
    /// clock was set up (its destructor registered) by
    /// [`start_time_limit`] before the timer could send it, so this only
    /// touches atomics, as a signal's handler may.
    extern "C" fn mark_time_out(_signal_number: i32) {
        let _ = THREAD_CLOCK.try_with(|thread_clock| {
            let passed_seconds = thread_clock.passed_seconds.fetch_add(1, Ordering::Relaxed) + 1;
            let limit_seconds = thread_clock.limit_seconds.load(Ordering::Relaxed);
            // A timer left running for no limit counts nothing.
            if limit_seconds > 0
                && passed_seconds >= limit_seconds
                && !thread_clock.is_timed_out.swap(true, Ordering::Relaxed)
            {
                PENDING_COUNT.fetch_add(1, Ordering::Relaxed);
            }
        });
    }
}

/// The time limit of a compiled program, in its memory.
#[cfg(nphp_runtime)]
mod program_clock {
    use crate::native_layout::{
        DATA_ADDRESS, STACK_LIMIT_FIELD, TIME_LIMIT_ADDRESS, TIME_PASSED_ADDRESS,
        TIME_PENDING_ADDRESS, TIMER_ADDRESS, TIMER_START_ADDRESS,
    };

    /// Whether the script passed its limit.
    #[inline(always)]
    pub fn is_time_pending() -> bool {
        read_field(TIME_PENDING_ADDRESS) != 0
    }

    /// Whether the script passed its limit: one program, one script.
    pub fn check_time_out() -> bool {
        is_time_pending()
    }

    /// The limit, in seconds, when the script passed it; the mark is
    /// taken away, and calls may take the stack again.
    pub fn take_time_out() -> Option<i64> {
        if !is_time_pending() {
            return None;
        }
        write_field(TIME_PENDING_ADDRESS, 0);
        crate::script_memory::update_stack_limit();
        Some(read_field(TIME_LIMIT_ADDRESS) as i64)
    }

    /// The script's limit is now `limit_seconds` (none at 0 or less),
    /// counted from now.
    pub fn start_time_limit(limit_seconds: i64) {
        write_field(TIME_LIMIT_ADDRESS, limit_seconds as u64);
        write_field(TIME_PASSED_ADDRESS, 0);
        if is_time_pending() {
            write_field(TIME_PENDING_ADDRESS, 0);
            write_field(TIMER_START_ADDRESS, 0);
            crate::script_memory::update_stack_limit();
        }
        let now_ticks = super::read_tick_count();
        // A timer set a moment ago goes on, also for no limit (its signal
        // then counts nothing): no system call for a script that sets and
        // takes back its limit in each turn of a loop. The timer ends
        // with the program.
        let start_ticks = read_field(TIMER_START_ADDRESS);
        if super::is_timer_fresh(start_ticks, now_ticks) {
            return;
        }
        write_field(TIMER_START_ADDRESS, 0);
        // The field keeps the timer's number plus 1: 0 is none yet.
        let mut timer_field = read_field(TIMER_ADDRESS);
        if limit_seconds <= 0 {
            // A timer that isn't running is left as it is: no system call
            // (one left running after a time out counts nothing).
            if timer_field != 0 && start_ticks != 0 {
                super::arm_timer((timer_field - 1) as i32, false);
            }
            return;
        }
        if timer_field == 0 {
            super::install_signal_handler(mark_time_out);
            // CLOCK_PROCESS_CPUTIME_ID, SIGEV_SIGNAL.
            let Some(timer_number) = super::create_timer(2, 0, 0) else {
                return;
            };
            timer_field = timer_number as u64 + 1;
            write_field(TIMER_ADDRESS, timer_field);
        }
        super::arm_timer((timer_field - 1) as i32, true);
        write_field(TIMER_START_ADDRESS, now_ticks);
    }

    /// The timer's signal, after each second. When the limit passed: the
    /// mark, and a stack limit no call passes, so the next call stops too.
    extern "C" fn mark_time_out(_signal_number: i32) {
        let passed_seconds = read_field(TIME_PASSED_ADDRESS) + 1;
        write_field(TIME_PASSED_ADDRESS, passed_seconds);
        // A timer left running for no limit counts nothing.
        let limit_seconds = read_field(TIME_LIMIT_ADDRESS) as i64;
        if limit_seconds <= 0 || (passed_seconds as i64) < limit_seconds {
            return;
        }
        write_field(TIME_PENDING_ADDRESS, 1);
        write_field(DATA_ADDRESS + u64::from(STACK_LIMIT_FIELD), u64::MAX);
    }

    fn read_field(field_address: u64) -> u64 {
        // Safety: the callers give only fixed fields of the program's
        // memory, which is always mapped; volatile, as the signal writes
        // them.
        unsafe { core::ptr::read_volatile(field_address as *const u64) }
    }

    fn write_field(field_address: u64, field_value: u64) {
        // Safety: as in read_field.
        unsafe { core::ptr::write_volatile(field_address as *mut u64, field_value) };
    }
}

#[cfg(test)]
mod script_clock_tests {
    use super::{TIMER_SLACK_TICKS, is_timer_fresh};

    /// A timer goes on only when it was set a moment ago and still runs.
    #[test]
    fn keeps_only_fresh_timers() {
        assert!(is_timer_fresh(5, 5) && is_timer_fresh(5, 4 + TIMER_SLACK_TICKS));
        assert!(!is_timer_fresh(5, 5 + TIMER_SLACK_TICKS));
        // Not running, and a counter that went back.
        assert!(!is_timer_fresh(0, 1) && !is_timer_fresh(5, 4));
    }
}
