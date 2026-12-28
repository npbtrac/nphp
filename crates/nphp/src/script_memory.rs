//! The memory a script holds, as its memory limit counts it (epic 16,
//! #126, story 5): the bytes of its strings and the frames of the calls
//! that run. nphp's count is never higher than PHP's for the same script
//! (a string is its bytes, without PHP's 24-byte header; a frame is
//! PHP's 80-byte call header and 16 bytes a slot in interpreter mode,
//! and the machine stack the calls take in a compiled program), so a
//! script that fits in a limit under PHP fits in it under nphp.
//!
//! `memory_get_usage()` gives the count; `memory_get_usage(true)` gives
//! it as PHP's real usage, in whole 2 MiB pieces, never less than one:
//! a limit below that is refused, as PHP refuses it. So a script holds
//! at least 2 MiB before its limit can stop it, and below that each
//! check is one comparison.
//!
//! In nphp the count is the thread's (a script runs on one thread; the
//! web server runs several); in a compiled program it is in the
//! program's memory (`MEMORY_LIMIT_FIELD` and the fields after it).

use crate::value_rules::OperationFailure;

/// The bytes PHP counts for a call's frame before its slots.
pub const CALL_FRAME_SIZE: u64 = 80;
/// The bytes a function for the end (`register_shutdown_function`) holds
/// until the end, and each of its values: about what PHP 8.5.13 counts
/// for one (77 bytes, and 16 a value). They count against the memory
/// limit, so a function for the end that sets itself again stops there,
/// as in PHP.
pub const SHUTDOWN_ENTRY_SIZE: u64 = 80;
pub const SHUTDOWN_VALUE_SIZE: u64 = 16;

/// What a handler set aside for `restore_error_handler` counts against
/// `memory_limit`: PHP keeps a value of 16 bytes for each.
pub const HANDLER_ENTRY_SIZE: u64 = 16;

/// PHP's piece of real memory: what `memory_get_usage(true)` counts in.
pub const MEMORY_CHUNK_SIZE: u64 = 2 * 1024 * 1024;
/// How many bytes interpreter mode counts ahead at a time, for strings
/// (each thread) and for frames (each interpreter): most strings and
/// calls are then counted without the thread's count, which costs more
/// than the rest of a call. What is counted ahead and not used yet is
/// at most two of these for each, far less than the headers of PHP's
/// own strings and values that nphp doesn't count.
pub const SPARE_MEMORY_SIZE: u64 = 64 * 1024;

/// The memory in whole pieces, as PHP's real usage: at least one.
pub fn find_real_size(counted_bytes: u64) -> u64 {
    counted_bytes.max(1).next_multiple_of(MEMORY_CHUNK_SIZE)
}

/// Why a string can't be made: the memory limit, when the script just
/// passed it, or else nphp's own limit for all strings.
pub fn find_text_failure() -> OperationFailure {
    match take_memory_shortage() {
        Some((limit_bytes, tried_bytes)) => {
            OperationFailure::MemoryExhausted(limit_bytes, tried_bytes)
        }
        None => OperationFailure::TextTooLarge,
    }
}

#[cfg(not(nphp_runtime))]
pub use thread_memory::*;

/// The count of the thread a script runs on.
#[cfg(not(nphp_runtime))]
mod thread_memory {
    use core::cell::Cell;

    use crate::native_layout::BUILT_IN_MEMORY_LIMIT;

    struct ThreadMemory {
        counted_bytes: Cell<u64>,
        peak_bytes: Cell<u64>,
        /// `u64::MAX` for no limit.
        limit_bytes: Cell<u64>,
        /// What the script asked for when it passed the limit; 0 when
        /// it didn't.
        shortage_bytes: Cell<u64>,
    }

    thread_local! {
        static THREAD_MEMORY: ThreadMemory = const {
            ThreadMemory {
                counted_bytes: Cell::new(0),
                peak_bytes: Cell::new(0),
                limit_bytes: Cell::new(BUILT_IN_MEMORY_LIMIT),
                shortage_bytes: Cell::new(0),
            }
        };
    }

    /// A script starts on this thread, with this limit: the count
    /// starts again (what an earlier script held is let go of by then).
    pub fn start_script_memory(limit_bytes: u64) {
        let _ = THREAD_MEMORY.try_with(|thread_memory| {
            // The script's own frame, as PHP counts its header.
            thread_memory.counted_bytes.set(super::CALL_FRAME_SIZE);
            thread_memory.peak_bytes.set(super::CALL_FRAME_SIZE);
            thread_memory.limit_bytes.set(limit_bytes);
            thread_memory.shortage_bytes.set(0);
        });
    }

    /// Counts `byte_count` more bytes: `false`, with the shortage kept
    /// for the error, when that passes the limit.
    pub fn reserve_memory(byte_count: u64) -> bool {
        THREAD_MEMORY
            .try_with(|thread_memory| {
                let counted_bytes = thread_memory.counted_bytes.get().saturating_add(byte_count);
                if counted_bytes > thread_memory.limit_bytes.get() {
                    thread_memory.shortage_bytes.set(byte_count.max(1));
                    return false;
                }
                thread_memory.counted_bytes.set(counted_bytes);
                if counted_bytes > thread_memory.peak_bytes.get() {
                    thread_memory.peak_bytes.set(counted_bytes);
                }
                true
            })
            .unwrap_or(true)
    }

    /// Counts `missing_bytes`, and `spare_bytes` more when the limit
    /// leaves room for them: the bytes it counted, or `None` when
    /// `missing_bytes` pass the limit; then `tried_bytes` are kept as
    /// what the script asked for, for the error.
    pub fn reserve_memory_ahead(
        missing_bytes: u64,
        spare_bytes: u64,
        tried_bytes: u64,
    ) -> Option<u64> {
        THREAD_MEMORY
            .try_with(|thread_memory| {
                let counted_bytes = thread_memory.counted_bytes.get();
                let limit_bytes = thread_memory.limit_bytes.get();
                let missing_count = counted_bytes.saturating_add(missing_bytes);
                if missing_count > limit_bytes {
                    thread_memory.shortage_bytes.set(tried_bytes.max(1));
                    return None;
                }
                let spare_count = missing_count.saturating_add(spare_bytes);
                let (counted_bytes, taken_bytes) = if spare_count <= limit_bytes {
                    (spare_count, missing_bytes + spare_bytes)
                } else {
                    (missing_count, missing_bytes)
                };
                thread_memory.counted_bytes.set(counted_bytes);
                if counted_bytes > thread_memory.peak_bytes.get() {
                    thread_memory.peak_bytes.set(counted_bytes);
                }
                Some(taken_bytes)
            })
            .unwrap_or(Some(missing_bytes))
    }

    /// Gives back `byte_count` bytes.
    pub fn release_memory(byte_count: u64) {
        let _ = THREAD_MEMORY.try_with(|thread_memory| {
            let counted_bytes = thread_memory.counted_bytes.get();
            thread_memory
                .counted_bytes
                .set(counted_bytes.saturating_sub(byte_count));
        });
    }

    /// The limit, or `u64::MAX` for none.
    pub fn find_memory_limit() -> u64 {
        THREAD_MEMORY
            .try_with(|thread_memory| thread_memory.limit_bytes.get())
            .unwrap_or(u64::MAX)
    }

    pub fn change_memory_limit(limit_bytes: u64) {
        let _ = THREAD_MEMORY.try_with(|thread_memory| thread_memory.limit_bytes.set(limit_bytes));
    }

    /// The memory the script holds now, and the most it held.
    pub fn find_memory_usage() -> (u64, u64) {
        THREAD_MEMORY
            .try_with(|thread_memory| {
                (
                    thread_memory.counted_bytes.get(),
                    thread_memory.peak_bytes.get(),
                )
            })
            .unwrap_or((0, 0))
    }

    /// `memory_reset_peak_usage()`: the most is what it holds now.
    pub fn reset_peak_usage() {
        let _ = THREAD_MEMORY.try_with(|thread_memory| {
            thread_memory
                .peak_bytes
                .set(thread_memory.counted_bytes.get());
        });
    }

    /// The limit and what the script asked for, when it passed the
    /// limit last; the shortage is forgotten.
    pub fn take_memory_shortage() -> Option<(u64, u64)> {
        THREAD_MEMORY
            .try_with(|thread_memory| {
                let shortage_bytes = thread_memory.shortage_bytes.replace(0);
                (shortage_bytes != 0).then(|| (thread_memory.limit_bytes.get(), shortage_bytes))
            })
            .ok()
            .flatten()
    }
}

#[cfg(nphp_runtime)]
pub use program_memory::*;

/// The count of a compiled program, in its memory: the strings' bytes
/// are the heap's, the frames of compiled calls are the stack they take
/// (from `STACK_TOP_FIELD` down to here), and the frames of calls code
/// from `eval` runs are counted in `EVAL_FRAMES_FIELD`.
#[cfg(nphp_runtime)]
mod program_memory {
    use crate::native_layout::{
        BUILT_IN_MEMORY_LIMIT, CHECKED_BYTES_ADDRESS, DATA_ADDRESS, EVAL_FRAMES_ADDRESS,
        HEAP_STATE_ADDRESS, MEMORY_LIMIT_ADDRESS, MEMORY_PEAK_ADDRESS, MEMORY_SHORTAGE_ADDRESS,
        STACK_LIMIT_FIELD, STACK_MARGIN_SIZE, STACK_TOP_FIELD,
    };
    use crate::text_heap::HeapState;
    use crate::value_rules::{CallFailure, FRAME_MEMORY_SIZE, MAX_CALL_DEPTH, OperationFailure};

    use super::{CALL_FRAME_SIZE, MEMORY_CHUNK_SIZE, SPARE_MEMORY_SIZE};

    /// The limit, or `u64::MAX` for none.
    pub fn find_memory_limit() -> u64 {
        read_field(MEMORY_LIMIT_ADDRESS) ^ BUILT_IN_MEMORY_LIMIT
    }

    /// Changes the limit, and how low compiled calls may take the stack.
    pub fn change_memory_limit(limit_bytes: u64) {
        write_field(MEMORY_LIMIT_ADDRESS, limit_bytes ^ BUILT_IN_MEMORY_LIMIT);
        // What was counted ahead was counted for the old limit.
        write_field(CHECKED_BYTES_ADDRESS, 0);
        update_stack_limit();
    }

    /// Compiled calls may take the stack as low as the limit leaves to
    /// them, with the strings and the frames of code from `eval`
    /// counted, and never lower than the stack's own margin.
    #[inline(always)]
    pub fn update_stack_limit() {
        let stack_top = read_field(DATA_ADDRESS + u64::from(STACK_TOP_FIELD));
        if stack_top == 0 {
            return;
        }
        let lowest_place = stack_top - FRAME_MEMORY_SIZE + STACK_MARGIN_SIZE;
        // With the bytes counted ahead: blocks are taken up to there
        // with no look at this limit.
        let held_bytes = find_text_bytes().max(read_field(CHECKED_BYTES_ADDRESS))
            + read_field(EVAL_FRAMES_ADDRESS);
        let frame_room = find_memory_limit().saturating_sub(held_bytes);
        let stack_limit = stack_top.saturating_sub(frame_room).max(lowest_place);
        write_field(DATA_ADDRESS + u64::from(STACK_LIMIT_FIELD), stack_limit);
        // A script that passed its time limit stops at its next call or
        // loop head: the timer's signal set the limit above any stack.
        // Looked at after the write, so a signal that came while the
        // limit was worked out isn't written over.
        core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
        if crate::script_clock::is_time_pending() {
            write_field(DATA_ADDRESS + u64::from(STACK_LIMIT_FIELD), u64::MAX);
        }
    }

    /// PHP's fatal error for compiled calls that stopped (`call_failure`)
    /// where PHP's memory limit stops them first: the stack at the limit,
    /// not at its own end; or calls nested [`MAX_CALL_DEPTH`] deep, more
    /// than PHP's frames, at least [`CALL_FRAME_SIZE`] bytes each, fit in
    /// the limit. `None` for nphp's own limit.
    pub fn find_call_shortage(call_failure: CallFailure) -> Option<OperationFailure> {
        let limit_bytes = find_memory_limit();
        let is_shortage = match call_failure {
            CallFailure::FramesTooLarge => {
                let stack_top = read_field(DATA_ADDRESS + u64::from(STACK_TOP_FIELD));
                let lowest_place = stack_top - FRAME_MEMORY_SIZE + STACK_MARGIN_SIZE;
                read_field(DATA_ADDRESS + u64::from(STACK_LIMIT_FIELD)) > lowest_place
            }
            CallFailure::CallsTooDeep => limit_bytes <= u64::from(MAX_CALL_DEPTH) * CALL_FRAME_SIZE,
            _ => false,
        };
        is_shortage.then_some(OperationFailure::MemoryExhausted(
            limit_bytes,
            CALL_FRAME_SIZE,
        ))
    }

    /// Whether `byte_count` more bytes stay within the limit (the strings
    /// counted before them, the frames now): `false`, with the shortage
    /// kept for the error, when they don't. Below one piece of memory
    /// there is nothing to look at.
    #[inline(always)]
    pub fn check_memory(byte_count: u64) -> bool {
        let counted_bytes = find_text_bytes()
            .saturating_add(byte_count)
            .saturating_add(find_stack_bytes())
            .saturating_add(read_field(EVAL_FRAMES_ADDRESS));
        if counted_bytes > MEMORY_CHUNK_SIZE && counted_bytes > find_memory_limit() {
            write_field(MEMORY_SHORTAGE_ADDRESS, byte_count.max(1));
            return false;
        }
        if counted_bytes > read_field(MEMORY_PEAK_ADDRESS) {
            write_field(MEMORY_PEAK_ADDRESS, counted_bytes);
        }
        true
    }

    /// [`check_memory`] for a block of the heap that is taken next
    /// (a string, an array): one comparison while the heap holds no
    /// more than was counted ahead, [`SPARE_MEMORY_SIZE`] at a time as
    /// interpreter mode counts, when the limit has room for that. The
    /// stack's limit is the one of the bytes counted ahead, so calls
    /// may stop up to twice that sooner than the bytes held ask.
    #[inline(always)]
    pub fn check_block_memory(byte_count: u64) -> bool {
        byte_count <= read_field(CHECKED_BYTES_ADDRESS).saturating_sub(find_text_bytes())
            || check_memory_ahead(byte_count)
    }

    /// Whether `held_bytes` of strings are no more than was counted
    /// ahead, so that the heap may hold them with nothing more checked.
    #[inline(always)]
    pub fn check_counted_bytes(held_bytes: u64) -> bool {
        held_bytes <= read_field(CHECKED_BYTES_ADDRESS)
    }

    /// After a block of the heap is given back: the bytes counted ahead
    /// come down when they are more than two spares above those held.
    #[inline(always)]
    pub fn lower_block_memory() {
        if read_field(CHECKED_BYTES_ADDRESS).wrapping_sub(find_text_bytes()) > 2 * SPARE_MEMORY_SIZE
        {
            count_memory_ahead(find_text_bytes());
        }
    }

    #[inline(never)]
    fn check_memory_ahead(byte_count: u64) -> bool {
        if !check_memory(byte_count) {
            return false;
        }
        count_memory_ahead(find_text_bytes().saturating_add(byte_count));
        true
    }

    /// Counts a spare ahead of `held_bytes` when the limit has room for
    /// it, and nothing ahead when it hasn't: each block is then looked
    /// at, as near the limit it must be.
    #[inline(never)]
    fn count_memory_ahead(held_bytes: u64) {
        let ahead_bytes = held_bytes.saturating_add(SPARE_MEMORY_SIZE);
        let counted_bytes = ahead_bytes
            .saturating_add(find_stack_bytes())
            .saturating_add(read_field(EVAL_FRAMES_ADDRESS));
        let checked_bytes = if counted_bytes <= find_memory_limit() {
            // The most held counts them too, as interpreter mode's does:
            // it is never below what the script holds on the way there.
            if counted_bytes > read_field(MEMORY_PEAK_ADDRESS) {
                write_field(MEMORY_PEAK_ADDRESS, counted_bytes);
            }
            ahead_bytes
        } else {
            0
        };
        write_field(CHECKED_BYTES_ADDRESS, checked_bytes);
        update_stack_limit();
    }

    /// Counts `byte_count` more bytes of frames of code from `eval`.
    pub fn reserve_memory(byte_count: u64) -> bool {
        if !check_memory(byte_count) {
            return false;
        }
        // The bytes counted ahead were counted without these frames.
        write_field(CHECKED_BYTES_ADDRESS, 0);
        write_field(
            EVAL_FRAMES_ADDRESS,
            read_field(EVAL_FRAMES_ADDRESS) + byte_count,
        );
        update_stack_limit();
        true
    }

    /// Counts `missing_bytes` more bytes of frames of code from `eval`,
    /// none ahead: each moves the stack limit of the compiled code.
    pub fn reserve_memory_ahead(
        missing_bytes: u64,
        _spare_bytes: u64,
        _tried_bytes: u64,
    ) -> Option<u64> {
        reserve_memory(missing_bytes).then_some(missing_bytes)
    }

    #[inline(always)]
    pub fn release_memory(byte_count: u64) {
        write_field(
            EVAL_FRAMES_ADDRESS,
            read_field(EVAL_FRAMES_ADDRESS).saturating_sub(byte_count),
        );
        update_stack_limit();
    }

    /// The calls of the script have all ended (an error stopped them):
    /// the frames of code from `eval` no longer count.
    pub fn end_call_frames() {
        write_field(EVAL_FRAMES_ADDRESS, 0);
        update_stack_limit();
    }

    /// The memory the script holds now, and the most it held: never less
    /// than what it was told before, though the stack where the next call
    /// looks may be a few bytes shorter.
    pub fn find_memory_usage() -> (u64, u64) {
        let counted_bytes =
            find_text_bytes() + find_stack_bytes() + read_field(EVAL_FRAMES_ADDRESS);
        let peak_bytes = read_field(MEMORY_PEAK_ADDRESS).max(counted_bytes);
        write_field(MEMORY_PEAK_ADDRESS, peak_bytes);
        (counted_bytes, peak_bytes)
    }

    pub fn reset_peak_usage() {
        // The next block is counted again, and the most held with it.
        write_field(CHECKED_BYTES_ADDRESS, 0);
        update_stack_limit();
        write_field(MEMORY_PEAK_ADDRESS, find_memory_usage().0);
    }

    /// The limit and what the script asked for, when it passed the
    /// limit last; the shortage is forgotten.
    pub fn take_memory_shortage() -> Option<(u64, u64)> {
        let shortage_bytes = read_field(MEMORY_SHORTAGE_ADDRESS);
        write_field(MEMORY_SHORTAGE_ADDRESS, 0);
        (shortage_bytes != 0).then(|| (find_memory_limit(), shortage_bytes))
    }

    fn read_field(field_address: u64) -> u64 {
        // Safety: the callers give only fixed fields of the program's
        // memory (`native_layout`), which is always mapped.
        unsafe { *(field_address as *const u64) }
    }

    fn write_field(field_address: u64, field_value: u64) {
        // Safety: as in read_field.
        unsafe { *(field_address as *mut u64) = field_value };
    }

    /// The bytes the calls take on the stack now.
    fn find_stack_bytes() -> u64 {
        let stack_top = read_field(DATA_ADDRESS + u64::from(STACK_TOP_FIELD));
        let stack_place = 0u8;
        stack_top.saturating_sub(core::ptr::addr_of!(stack_place) as u64)
    }

    fn find_text_bytes() -> u64 {
        // Safety: the heap's state is at a fixed place of the program's
        // memory; only its count is read, by value.
        unsafe { (*(HEAP_STATE_ADDRESS as *const HeapState)).live_bytes }
    }
}
