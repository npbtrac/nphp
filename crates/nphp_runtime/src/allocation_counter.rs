//! Counting the memory a request allocates, for `memory_get_usage()`, and
//! enforcing `memory_limit` the way PHP 8.5's memory manager does
//! (php-src's `Zend/zend_alloc.c`).
//!
//! PHP reports the bytes its own allocator has handed out, not the memory
//! the operating system gave the process (which grows in page-sized jumps
//! and never shrinks). The `nphp` binary installs [`CountingAllocator`] as
//! its global allocator, so the same number is available here.
//!
//! ## `memory_limit`
//!
//! A Rust global allocator must not unwind, so it can't stop the script
//! the moment an allocation passes the limit. PHP 8.5 can't either, and
//! works the same way:
//!
//! - passing the *soft* limit (`memory_limit`) only records a pending
//!   error ([`has_pending_limit_error`]); the allocation still succeeds.
//!   The engine checks for the pending error after every instruction and
//!   stops the script with PHP's fatal error ("Allowed memory size of N
//!   bytes exhausted (tried to allocate M bytes)"), then runs the shutdown
//!   functions as for any fatal error (php-src's delayed OOM,
//!   `zend_handle_delayed_oom()`);
//! - code that allocates an amount it computed from its input
//!   (`str_repeat()`, `range()`, ...) asks first with
//!   [`reserve_memory_room`], php-src's *fallible* allocation: past the
//!   limit nothing is allocated, the error is pending and the function
//!   returns at once;
//! - passing the *hard* limit (twice `memory_limit`, or `memory_limit`
//!   plus 1 GiB above 1 GiB) prints PHP's "Hard memory limit of N bytes
//!   exhausted" message and ends the process with exit code 137, as php-src
//!   does: something allocated far past the limit without the engine
//!   getting a chance to stop it, and carrying on could exhaust the
//!   machine.
//!
//! The limit counts what the request allocated: the memory in use when the
//! request started (the loaded extensions, which php-src keeps outside its
//! request heap) isn't part of it.
//!
//! The counters are kept per thread: a server (`nphp fpm`) runs one
//! request per worker thread, and each request's `memory_get_usage()` and
//! `memory_limit` see only that thread's allocations. The same counters
//! carry the `max_execution_time` interrupt (`note_execution_timeout()`),
//! which the engine checks with the memory limit after every instruction.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The system allocator, counting the bytes currently allocated and the
/// most ever allocated at once, and noting when the request passes its
/// `memory_limit`.
pub struct CountingAllocator;

/// php-src's `ZEND_MM_CHUNK_SIZE`: the memory manager takes memory from
/// the system in chunks of this size, so its "real" usage is a multiple of
/// it.
pub const MEMORY_CHUNK_SIZE: usize = 2 * 1024 * 1024;

/// No error is pending (php-src's `ZEND_OOM_STATE_NONE`).
const ERROR_STATE_NONE: u8 = 0;
/// The engine is reporting the error: allocations aren't checked against
/// the soft limit until it is done (php-src's `heap->overflow`).
const ERROR_STATE_HANDLING: u8 = 1;
/// The limit was passed and the engine hasn't reported it yet.
const ERROR_STATE_PENDING: u8 = 2;
/// `max_execution_time` passed (php-src's `EG(timed_out)`): the engine
/// stops the script after the running instruction, as for the limit.
const ERROR_STATE_TIMED_OUT: u8 = 3;
/// A server's monitor asked for the stack trace of the running request
/// (php-fpm's slow log): the engine writes it after the running
/// instruction and goes on. Any limit error replaces it.
const ERROR_STATE_TRACE_WANTED: u8 = 4;
/// php-fpm's `request_terminate_timeout` passed: the request ends after
/// the running instruction, with nothing more run (php-fpm's master kills
/// the child). It replaces any other state.
const ERROR_STATE_TERMINATED: u8 = 5;
/// `memory_limit` above which the hard limit is the limit plus 1 GiB
/// instead of twice the limit (php-src's `zend_mm_update_hard_limit()`).
const FIXED_HARD_MARGIN_SIZE: usize = 1024 * 1024 * 1024;

/// How many bytes nphp allocates for what php-src stores in one: nphp's
/// values, objects and frames are larger than php-src's (an object with
/// two properties takes several times the memory), so the limit allows
/// this many of nphp's bytes for each of PHP's, and scripts that fit in
/// PHP's `memory_limit` fit in nphp's. Messages, `ini_set()`'s check and
/// the reported sizes stay in PHP's terms.
const FOOTPRINT_RATIO: usize = 2;

/// The counters of one thread: a server runs one request per worker
/// thread, so each request counts (and is limited by) only its own
/// allocations. A block freed on another thread than the one that
/// allocated it (a compiled unit dropped from the shared cache) is
/// subtracted there; every subtraction saturates at zero.
struct ThreadCounter {
    allocated_size: Cell<usize>,
    peak_size: Cell<usize>,
    /// What was allocated when the request started.
    request_base_size: Cell<usize>,
    /// What was allocated when the thread's first request started: the
    /// size every request's `memory_get_usage()` starts from (see
    /// [`read_reported_size`]); zero before the first request.
    first_base_size: Cell<usize>,
    /// `memory_limit` in bytes; `usize::MAX` when there is none.
    memory_limit_size: Cell<usize>,
    /// The hard limit in PHP's bytes, for its message.
    hard_limit_size: Cell<usize>,
    /// The allocated size (the base included) past which the soft limit
    /// is passed: the one number the allocator compares on every
    /// allocation.
    soft_threshold_size: Cell<usize>,
    /// The allocated size past which the hard limit is passed.
    hard_threshold_size: Cell<usize>,
    limit_error_state: Cell<u8>,
    /// The size of the allocation that passed the limit.
    tried_size: Cell<usize>,
    /// Where the engine keeps the file and line running now, for the hard
    /// limit's message (see [`publish_running_position`]).
    running_path_pointer: Cell<*const Rc<str>>,
    running_line_pointer: Cell<*const u32>,
}

thread_local! {
    // A constant initializer and no destructor: reading it is a plain
    // thread-local access, safe inside the allocator and a signal handler.
    static THREAD_COUNTER: ThreadCounter = const {
        ThreadCounter {
            allocated_size: Cell::new(0),
            peak_size: Cell::new(0),
            request_base_size: Cell::new(0),
            first_base_size: Cell::new(0),
            memory_limit_size: Cell::new(usize::MAX),
            hard_limit_size: Cell::new(usize::MAX),
            soft_threshold_size: Cell::new(usize::MAX),
            hard_threshold_size: Cell::new(usize::MAX),
            limit_error_state: Cell::new(ERROR_STATE_NONE),
            tried_size: Cell::new(0),
            running_path_pointer: Cell::new(std::ptr::null()),
            running_line_pointer: Cell::new(std::ptr::null()),
        }
    };
}

static IS_COUNTING: AtomicBool = AtomicBool::new(false);

/// Runs `counter_action` on this thread's counters.
#[inline(always)]
fn with_counter<T>(counter_action: impl FnOnce(&ThreadCounter) -> T) -> T {
    THREAD_COUNTER.with(counter_action)
}

// SAFETY: every call is forwarded to `System` unchanged; only counters
// are updated around it.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, memory_layout: Layout) -> *mut u8 {
        // SAFETY: the caller's contract for `alloc` is passed on as is.
        let memory_pointer = unsafe { System.alloc(memory_layout) };
        if memory_pointer.is_null() {
            handle_refused_allocation(memory_layout.size());
        } else {
            add_allocated_size(memory_layout.size());
        }
        memory_pointer
    }

    unsafe fn alloc_zeroed(&self, memory_layout: Layout) -> *mut u8 {
        // SAFETY: the caller's contract for `alloc_zeroed` is passed on.
        let memory_pointer = unsafe { System.alloc_zeroed(memory_layout) };
        if memory_pointer.is_null() {
            handle_refused_allocation(memory_layout.size());
        } else {
            add_allocated_size(memory_layout.size());
        }
        memory_pointer
    }

    unsafe fn dealloc(&self, memory_pointer: *mut u8, memory_layout: Layout) {
        // SAFETY: the caller's contract for `dealloc` is passed on.
        unsafe { System.dealloc(memory_pointer, memory_layout) };
        subtract_allocated_size(memory_layout.size());
    }

    unsafe fn realloc(
        &self,
        memory_pointer: *mut u8,
        memory_layout: Layout,
        new_size: usize,
    ) -> *mut u8 {
        // SAFETY: the caller's contract for `realloc` is passed on.
        let new_pointer = unsafe { System.realloc(memory_pointer, memory_layout, new_size) };
        if new_pointer.is_null() {
            handle_refused_allocation(new_size.saturating_sub(memory_layout.size()));
        } else {
            let old_size = memory_layout.size();
            if new_size >= old_size {
                // php-src checks a growing block against the limit by how
                // much it grows.
                add_allocated_size(new_size - old_size);
            } else {
                subtract_allocated_size(old_size - new_size);
            }
        }
        new_pointer
    }
}

/// The bytes allocated now, or `None` when [`CountingAllocator`] isn't the
/// global allocator (in library tests, for example).
pub fn read_allocated_size() -> Option<usize> {
    IS_COUNTING
        .load(Ordering::Relaxed)
        .then(|| with_counter(|thread_counter| thread_counter.allocated_size.get()))
}

/// `memory_get_usage()`: the bytes allocated now, counted from what the
/// thread's first request started with (`None` as in
/// [`read_allocated_size`]). php-src's heap starts every request of a
/// php-fpm worker empty, so a worker's requests all start from the same
/// usage; a worker thread's own count drifts instead (a block allocated
/// by a connection's thread and freed by the worker, or the other way
/// round, is counted on one thread only) and keeps what the worker caches
/// between requests, so a request reports its own allocations on top of
/// the first request's start. On the command line (one request) this is
/// the allocated size.
pub fn read_reported_size() -> Option<usize> {
    read_allocated_size().map(|allocated_size| {
        with_counter(|thread_counter| rebase_reported_size(thread_counter, allocated_size))
    })
}

/// `memory_get_peak_usage()`, counted as [`read_reported_size`].
pub fn read_reported_peak_size() -> Option<usize> {
    read_peak_size().map(|peak_size| {
        with_counter(|thread_counter| rebase_reported_size(thread_counter, peak_size))
    })
}

/// Memory the engine keeps for reuse (a pool of buffers) stops counting
/// as allocated, as if it were freed: php-src keeps such memory (its VM
/// stack) outside what `memory_get_usage()` sees changing.
pub fn hide_kept_memory(kept_size: usize) {
    subtract_allocated_size(kept_size);
}

/// Memory taken back from a pool counts as allocated again (before it is
/// used, or freed).
pub fn show_kept_memory(kept_size: usize) {
    add_allocated_size(kept_size);
}

/// The most bytes allocated at once since the start or the last
/// [`reset_peak_size`].
pub fn read_peak_size() -> Option<usize> {
    IS_COUNTING
        .load(Ordering::Relaxed)
        .then(|| with_counter(|thread_counter| thread_counter.peak_size.get()))
}

/// `memory_reset_peak_usage()`: the peak becomes the current size.
pub fn reset_peak_size() {
    with_counter(|thread_counter| {
        thread_counter
            .peak_size
            .set(thread_counter.allocated_size.get());
    });
}

/// A request starts: what is allocated now isn't counted against its
/// `memory_limit` (`None` for no limit, `memory_limit=-1`).
pub fn begin_request_accounting(memory_limit: Option<usize>) {
    with_counter(|thread_counter| {
        let allocated_size = thread_counter.allocated_size.get();
        thread_counter.request_base_size.set(allocated_size);
        if thread_counter.first_base_size.get() == 0 {
            thread_counter.first_base_size.set(allocated_size);
        }
        thread_counter.limit_error_state.set(ERROR_STATE_NONE);
    });
    store_memory_limit(memory_limit, 0);
}

/// The request is over: nothing is limited until the next one starts.
pub fn end_request_accounting() {
    with_counter(|thread_counter| {
        thread_counter.memory_limit_size.set(usize::MAX);
        thread_counter.soft_threshold_size.set(usize::MAX);
        thread_counter.hard_threshold_size.set(usize::MAX);
        thread_counter.limit_error_state.set(ERROR_STATE_NONE);
        thread_counter.running_path_pointer.set(std::ptr::null());
        thread_counter.running_line_pointer.set(std::ptr::null());
    });
}

/// php-src's `zend_set_memory_limit()`: a new `memory_limit` (`None` for
/// none). A limit below what the request already uses is refused, with
/// that usage (in whole chunks, php-src's `real_size`) as the error.
pub fn change_memory_limit(memory_limit: Option<usize>) -> Result<(), usize> {
    let real_usage = read_real_usage();
    if let Some(limit_size) = memory_limit
        && limit_size < real_usage
    {
        return Err(real_usage);
    }
    store_memory_limit(memory_limit, 0);
    Ok(())
}

/// php-src's `zend_memory_usage(true)`: what the request uses, in whole
/// chunks of [`MEMORY_CHUNK_SIZE`] (at least one).
pub fn read_real_usage() -> usize {
    let used_size = read_request_usage() / FOOTPRINT_RATIO;
    used_size
        .div_ceil(MEMORY_CHUNK_SIZE)
        .max(1)
        .saturating_mul(MEMORY_CHUNK_SIZE)
}

/// php-src's fallible allocation: whether `added_size` more bytes fit
/// under `memory_limit`. When they don't, nothing should be allocated:
/// the limit's error is now pending (the engine reports it when the
/// running instruction ends), and the caller returns at once.
pub fn reserve_memory_room(added_size: usize) -> bool {
    if !IS_COUNTING.load(Ordering::Relaxed) {
        return true;
    }
    with_counter(|thread_counter| {
        let allocated_size = thread_counter.allocated_size.get();
        if allocated_size.saturating_add(added_size) <= thread_counter.soft_threshold_size.get() {
            return true;
        }
        if is_error_state_free(thread_counter.limit_error_state.get()) {
            thread_counter.tried_size.set(added_size);
            thread_counter.limit_error_state.set(ERROR_STATE_PENDING);
        }
        false
    })
}

/// php-src's check for an allocation that can't fail, made before
/// allocating an amount computed from the script's input (a string padded
/// to an offset): past the hard limit the process ends with PHP's message;
/// past `memory_limit` the error is pending and the allocation goes ahead.
pub fn reserve_required_room(added_size: usize) {
    if !IS_COUNTING.load(Ordering::Relaxed) {
        return;
    }
    let is_past_hard_limit = with_counter(|thread_counter| {
        let allocated_size = thread_counter.allocated_size.get();
        if allocated_size.saturating_add(added_size) <= thread_counter.soft_threshold_size.get() {
            return false;
        }
        if allocated_size.saturating_add(added_size) > thread_counter.hard_threshold_size.get() {
            return true;
        }
        if is_error_state_free(thread_counter.limit_error_state.get()) {
            thread_counter.tried_size.set(added_size);
            thread_counter.limit_error_state.set(ERROR_STATE_PENDING);
        }
        false
    });
    if is_past_hard_limit {
        exit_at_hard_limit(added_size);
    }
}

/// php-src's `zend_out_of_memory()`: the system refused memory the
/// script needs (with no `memory_limit` to stop it first).
pub fn exit_out_of_memory() -> ! {
    use std::io::Write;
    let _ = std::io::stderr().write_all(b"Out of memory\n");
    exit_process_now(1)
}

/// Whether the request passed its `memory_limit` and the engine must stop
/// it (php-src's `ZEND_HAS_OOM()` with a pending error).
#[inline(always)]
pub fn has_pending_limit_error() -> bool {
    with_counter(|thread_counter| thread_counter.limit_error_state.get() == ERROR_STATE_PENDING)
}

/// Whether the engine must stop the script after the running
/// instruction: the request passed its `memory_limit` or its
/// `max_execution_time` (php-src's `EG(vm_interrupt)`). One thread-local
/// read, made after every instruction.
#[inline(always)]
pub fn has_pending_interrupt() -> bool {
    with_counter(|thread_counter| thread_counter.limit_error_state.get() >= ERROR_STATE_PENDING)
}

/// `max_execution_time` passed on this thread (php-src's
/// `zend_timeout_handler()`). Called from a signal handler: it only
/// stores one number in this thread's counters.
pub fn note_execution_timeout() {
    with_counter(|thread_counter| {
        if is_error_state_free(thread_counter.limit_error_state.get()) {
            thread_counter.limit_error_state.set(ERROR_STATE_TIMED_OUT);
        }
    });
}

/// Whether the pending interrupt is `max_execution_time` (not the
/// memory limit); taking it clears it (php-src's `zend_timeout()`).
pub fn take_execution_timeout() -> bool {
    with_counter(|thread_counter| {
        if thread_counter.limit_error_state.get() != ERROR_STATE_TIMED_OUT {
            return false;
        }
        thread_counter.limit_error_state.set(ERROR_STATE_NONE);
        true
    })
}

/// A server's monitor asks for the stack trace of the request running on
/// this thread (php-fpm's `request_slowlog_timeout`). Called from a
/// signal handler: it only stores one number in this thread's counters,
/// and only when no limit error is pending.
pub fn note_trace_request() {
    with_counter(|thread_counter| {
        if thread_counter.limit_error_state.get() == ERROR_STATE_NONE {
            thread_counter
                .limit_error_state
                .set(ERROR_STATE_TRACE_WANTED);
        }
    });
}

/// A server's monitor ends the request running on this thread (php-fpm's
/// `request_terminate_timeout`). Called from a signal handler: it only
/// stores one number in this thread's counters.
pub fn note_request_termination() {
    with_counter(|thread_counter| {
        thread_counter.limit_error_state.set(ERROR_STATE_TERMINATED);
    });
}

/// Whether the request running on this thread was ended by
/// [`note_request_termination`].
pub fn is_request_terminated() -> bool {
    with_counter(|thread_counter| thread_counter.limit_error_state.get() == ERROR_STATE_TERMINATED)
}

/// Sleeps for `sleep_duration` (`sleep()`, `usleep()`), waking early when
/// the request is ended ([`note_request_termination`]): php-fpm's kill
/// ends a sleep too.
pub fn sleep_unless_terminated(sleep_duration: std::time::Duration) {
    let wake_time = std::time::Instant::now() + sleep_duration;
    loop {
        if is_request_terminated() {
            return;
        }
        let left_duration = wake_time.saturating_duration_since(std::time::Instant::now());
        if left_duration.is_zero() {
            return;
        }
        std::thread::sleep(left_duration.min(std::time::Duration::from_millis(100)));
    }
}

/// Whether the pending interrupt is a stack trace request; taking it
/// clears it.
pub fn take_trace_request() -> bool {
    with_counter(|thread_counter| {
        if thread_counter.limit_error_state.get() != ERROR_STATE_TRACE_WANTED {
            return false;
        }
        thread_counter.limit_error_state.set(ERROR_STATE_NONE);
        true
    })
}

/// No limit error is pending: none at all, or only a trace request,
/// which a limit error replaces.
#[inline(always)]
fn is_error_state_free(error_state: u8) -> bool {
    error_state == ERROR_STATE_NONE || error_state == ERROR_STATE_TRACE_WANTED
}

/// The pending limit error's message, which the engine is about to report
/// as a fatal error. Until [`finish_limit_error`], allocations aren't
/// checked against the soft limit, so reporting it can't fail again
/// (php-src's `heap->overflow`).
pub fn take_limit_error() -> Option<String> {
    if !has_pending_limit_error() {
        return None;
    }
    Some(with_counter(|thread_counter| {
        thread_counter.limit_error_state.set(ERROR_STATE_HANDLING);
        format!(
            "Allowed memory size of {} bytes exhausted (tried to allocate {} bytes)",
            thread_counter.memory_limit_size.get(),
            thread_counter.tried_size.get()
        )
    }))
}

/// The limit error was reported and the request is shutting down: the
/// limit applies again (php-src's `php_request_shutdown()` clears the
/// error state), with one chunk of room above it. php-src's memory
/// manager hands out small blocks from chunks it already has without
/// checking the limit, so shutdown functions still run after the error;
/// nphp counts every byte, and gives the shutdown that chunk instead.
pub fn finish_limit_error() {
    let limit_size = with_counter(|thread_counter| {
        let error_state = thread_counter.limit_error_state.get();
        if error_state == ERROR_STATE_NONE || error_state == ERROR_STATE_TERMINATED {
            return None;
        }
        thread_counter.limit_error_state.set(ERROR_STATE_NONE);
        Some(thread_counter.memory_limit_size.get())
    });
    if let Some(limit_size) = limit_size
        && limit_size != usize::MAX
    {
        store_memory_limit(Some(limit_size), MEMORY_CHUNK_SIZE);
    }
}

/// Where the engine keeps the path and line of the code running now, read
/// only by the hard limit's message (written while the process ends).
///
/// # Safety
///
/// Both pointers must stay valid, and point at a value that is only ever
/// replaced whole, until [`end_request_accounting`] is called.
pub unsafe fn publish_running_position(path_pointer: *const Rc<str>, line_pointer: *const u32) {
    with_counter(|thread_counter| {
        thread_counter.running_path_pointer.set(path_pointer);
        thread_counter.running_line_pointer.set(line_pointer);
    });
}

/// `counted_size` moved from the request's start to the first request's
/// (see [`read_reported_size`]).
fn rebase_reported_size(thread_counter: &ThreadCounter, counted_size: usize) -> usize {
    let request_base_size = thread_counter.request_base_size.get();
    let first_base_size = thread_counter.first_base_size.get();
    if counted_size >= request_base_size {
        first_base_size.saturating_add(counted_size - request_base_size)
    } else {
        first_base_size.saturating_sub(request_base_size - counted_size)
    }
}

/// What the request allocated beyond what was in use when it started.
fn read_request_usage() -> usize {
    with_counter(|thread_counter| {
        thread_counter
            .allocated_size
            .get()
            .saturating_sub(thread_counter.request_base_size.get())
    })
}

/// Sets the limit and the thresholds the allocator compares with;
/// `extra_room` raises the soft threshold above the limit.
fn store_memory_limit(memory_limit: Option<usize>, extra_room: usize) {
    with_counter(|thread_counter| {
        let base_size = thread_counter.request_base_size.get();
        let Some(limit_size) = memory_limit else {
            thread_counter.memory_limit_size.set(usize::MAX);
            thread_counter.soft_threshold_size.set(usize::MAX);
            thread_counter.hard_threshold_size.set(usize::MAX);
            return;
        };
        let hard_limit_size = if limit_size > FIXED_HARD_MARGIN_SIZE {
            limit_size.saturating_add(FIXED_HARD_MARGIN_SIZE)
        } else {
            limit_size.saturating_mul(2)
        };
        thread_counter.memory_limit_size.set(limit_size);
        thread_counter.hard_limit_size.set(hard_limit_size);
        thread_counter.soft_threshold_size.set(
            base_size
                .saturating_add(limit_size.saturating_mul(FOOTPRINT_RATIO))
                .saturating_add(extra_room),
        );
        thread_counter.hard_threshold_size.set(
            base_size
                .saturating_add(hard_limit_size.saturating_mul(FOOTPRINT_RATIO))
                .saturating_add(extra_room),
        );
    });
}

#[inline(always)]
fn add_allocated_size(added_size: usize) {
    let passed_size = with_counter(|thread_counter| {
        let allocated_size = thread_counter.allocated_size.get().wrapping_add(added_size);
        thread_counter.allocated_size.set(allocated_size);
        if allocated_size > thread_counter.peak_size.get() {
            thread_counter.peak_size.set(allocated_size);
        }
        (allocated_size > thread_counter.soft_threshold_size.get()).then_some(allocated_size)
    });
    if !IS_COUNTING.load(Ordering::Relaxed) {
        IS_COUNTING.store(true, Ordering::Relaxed);
    }
    if let Some(allocated_size) = passed_size {
        note_limit_passed(added_size, allocated_size);
    }
}

#[inline(always)]
fn subtract_allocated_size(freed_size: usize) {
    with_counter(|thread_counter| {
        thread_counter.allocated_size.set(
            thread_counter
                .allocated_size
                .get()
                .saturating_sub(freed_size),
        );
    });
}

/// An allocation passed the soft limit (php-src's `zend_mm_check_limit()`
/// for an allocation that can't fail). The allocation that passes it
/// first only makes the error pending, whatever its size: nphp's values
/// are laid out differently from php-src's, so one growing array or
/// string can't be compared with php-src's hard limit, and the engine
/// stops the script when the instruction ends anyway. The hard limit
/// stops what keeps allocating after that point (a long-running built-in
/// function).
#[cold]
#[inline(never)]
fn note_limit_passed(added_size: usize, allocated_size: usize) {
    let is_past_hard_limit = with_counter(|thread_counter| {
        let error_state = thread_counter.limit_error_state.get();
        if is_error_state_free(error_state) || error_state == ERROR_STATE_TIMED_OUT {
            // The memory error wins over a pending timeout, as php-src's
            // delayed OOM is checked first.
            thread_counter.tried_size.set(added_size);
            thread_counter.limit_error_state.set(ERROR_STATE_PENDING);
            false
        } else {
            allocated_size > thread_counter.hard_threshold_size.get()
        }
    });
    if is_past_hard_limit {
        exit_at_hard_limit(added_size);
    }
}

/// The system refused memory. Past `memory_limit` (the error is pending
/// or being reported) the process ends as at the hard limit: Rust would
/// abort. Below it, a request under php-src's 2 MiB chunk size means the
/// process really is out of memory, and it ends with php-src's
/// `zend_mm_safe_error()` message instead of Rust's abort; a larger one
/// goes back to the caller, which may handle it (`try_reserve()` in zlib
/// and iconv turns it into PHP's warning).
#[cold]
#[inline(never)]
fn handle_refused_allocation(added_size: usize) {
    let error_state = with_counter(|thread_counter| thread_counter.limit_error_state.get());
    if error_state == ERROR_STATE_PENDING || error_state == ERROR_STATE_HANDLING {
        exit_at_hard_limit(added_size);
    }
    if added_size < REFUSED_CHUNK_SIZE {
        exit_refused_memory(added_size);
    }
}

/// php-src's chunk size: requests under it come from the request heap's
/// chunks, so a refusal there is php-src's "Out of memory" fatal error.
const REFUSED_CHUNK_SIZE: usize = 2 * 1024 * 1024;

/// The file and line running now, for the messages written from inside
/// the allocator.
fn read_running_position<'position>() -> (&'position str, u32) {
    let (path_pointer, line_pointer) = with_counter(|thread_counter| {
        (
            thread_counter.running_path_pointer.get(),
            thread_counter.running_line_pointer.get(),
        )
    });
    if path_pointer.is_null() || line_pointer.is_null() {
        return ("Unknown", 0);
    }
    // SAFETY: `publish_running_position()`'s caller keeps both valid until
    // the request ends, when they are cleared; the process ends right
    // after the message is written.
    unsafe { (&**path_pointer, *line_pointer) }
}

/// php-src's `zend_mm_safe_error(heap, "Out of memory (allocated %zu bytes)
/// (tried to allocate %zu bytes)")`, reported on standard error since it
/// runs inside the allocator, then the end of the process with PHP's exit
/// code for a fatal error. It allocates nothing.
#[cold]
fn exit_refused_memory(added_size: usize) -> ! {
    use std::io::Write;
    let allocated_size = read_request_usage();
    let (script_path, line_number) = read_running_position();
    let mut message_buffer = [0u8; 4096];
    let message_length = {
        let mut message_cursor = std::io::Cursor::new(&mut message_buffer[..]);
        let _ = writeln!(
            message_cursor,
            "PHP Fatal error:  Out of memory (allocated {allocated_size} bytes) (tried to allocate {added_size} bytes) in {script_path} on line {line_number}"
        );
        message_cursor.position() as usize
    };
    let _ = std::io::stderr().write_all(&message_buffer[..message_length]);
    exit_process_now(255)
}

/// php-src's `zend_mm_hard_limit_error()`: the message on standard error,
/// and the process ends at once. It runs inside the allocator, so it
/// allocates nothing.
#[cold]
fn exit_at_hard_limit(added_size: usize) -> ! {
    use std::io::Write;
    let hard_limit_size = with_counter(|thread_counter| thread_counter.hard_limit_size.get());
    let (script_path, line_number) = read_running_position();
    let mut message_buffer = [0u8; 4096];
    let message_length = {
        let mut message_cursor = std::io::Cursor::new(&mut message_buffer[..]);
        let _ = writeln!(
            message_cursor,
            "Hard memory limit of {hard_limit_size} bytes exhausted (tried to allocate {added_size} bytes) in {script_path} on line {line_number}"
        );
        message_cursor.position() as usize
    };
    let _ = std::io::stderr().write_all(&message_buffer[..message_length]);
    exit_process_now(137)
}

#[cfg(unix)]
fn exit_process_now(exit_code: i32) -> ! {
    unsafe extern "C" {
        fn _exit(exit_status: i32) -> !;
    }
    // SAFETY: `_exit()` ends the process without running any handler.
    unsafe { _exit(exit_code) }
}

#[cfg(not(unix))]
fn exit_process_now(_exit_code: i32) -> ! {
    std::process::abort()
}
