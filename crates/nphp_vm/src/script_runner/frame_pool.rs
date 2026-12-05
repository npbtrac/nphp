//! Reusing finished call frames.
//!
//! Every PHP function call needs a frame with a few arrays (the variables,
//! the temporaries, which parameters were passed, the open `foreach`
//! loops, the arguments for stack traces). Allocating and freeing them on
//! every call is a large part of what a call costs, so a returning frame
//! is emptied and kept in this pool, box and buffers, and the next call
//! fills it in. php-src gets the same effect from its VM stack, which it
//! never frees between calls.
//!
//! Pooled memory doesn't count in `memory_get_usage()` (see
//! `allocation_counter::hide_kept_memory`): a call leaves the numbers as
//! they were before it, as if its frame had been freed.

use nphp_runtime::PhpValue;
use nphp_runtime::allocation_counter::{hide_kept_memory, show_kept_memory};

use super::CallFrame;

/// The pool: finished frames, emptied, whose boxes and buffers the next
/// calls reuse.
pub(super) struct FramePool {
    /// Emptied frames: the variables are all unset and the temporaries
    /// all null (they may be longer than the next frame needs); every
    /// other field that can hold a PHP value is empty. The function, the
    /// file and the cache of a frame's last call stay until the next call
    /// replaces them.
    #[allow(clippy::vec_box)]
    frame_items: Vec<Box<CallFrame>>,
    /// Emptied argument lists of finished calls.
    argument_list_items: Vec<Vec<PhpValue>>,
}

impl FramePool {
    /// At most this many frames are kept (a deeper recursion frees the
    /// rest).
    const MAX_FRAME_COUNT: usize = 64;
    /// A buffer bigger than this many entries is freed, not kept.
    const MAX_BUFFER_LENGTH: usize = 512;

    /// An emptied frame to fill in, if the pool has one.
    pub(super) fn take_frame(&mut self) -> Option<Box<CallFrame>> {
        let call_frame = self.frame_items.pop()?;
        show_kept_memory(measure_frame_size(&call_frame));
        Some(call_frame)
    }

    /// An empty argument list for a new call.
    pub(super) fn take_argument_items(&mut self) -> Vec<PhpValue> {
        match self.argument_list_items.pop() {
            Some(argument_items) => {
                show_kept_memory(measure_vec_size(&argument_items));
                argument_items
            }
            None => Vec::new(),
        }
    }

    /// Keeps a call's (emptied) argument list for the next call.
    pub(super) fn keep_argument_items(&mut self, argument_items: Vec<PhpValue>) {
        if argument_items.capacity() == 0
            || argument_items.capacity() > Self::MAX_BUFFER_LENGTH
            || self.argument_list_items.len() >= Self::MAX_FRAME_COUNT
        {
            return;
        }
        debug_assert!(argument_items.is_empty());
        hide_kept_memory(measure_vec_size(&argument_items));
        self.argument_list_items.push(argument_items);
    }

    /// Empties a finished frame and keeps it, with its buffers. The values
    /// go in the order dropping the frame would release them (its fields'
    /// order), so destructors queue up the same way.
    pub(super) fn recycle_frame(&mut self, mut call_frame: Box<CallFrame>) {
        if self.frame_items.len() >= Self::MAX_FRAME_COUNT {
            drop(call_frame);
            return;
        }
        // The variables and temporaries are emptied in place and keep
        // their length: the next frame only fills or cuts the difference
        // (most temporaries are already empty, released after their last
        // read).
        for slot_value in &mut call_frame.variable_slot_items {
            if slot_value.is_some() {
                drop(slot_value.take());
            }
        }
        call_frame.slot_name_items = None;
        call_frame.slot_translation = None;
        drop(call_frame.include_label.take());
        for temporary_value in &mut call_frame.temporary_slot_items {
            if !matches!(temporary_value, PhpValue::Null) {
                drop(std::mem::take(temporary_value));
            }
        }
        call_frame.pending_call_items.clear();
        drop(std::mem::take(&mut call_frame.constructing_slot_items));
        call_frame.iterator_items.clear();
        call_frame.passed_parameter_items.clear();
        call_frame.trace_argument_items.clear();
        drop(call_frame.this_object.take());
        drop(call_frame.scope_class.take());
        drop(call_frame.static_class.take());
        drop(call_frame.hook_property_name.take());
        drop(call_frame.closure_label.take());
        drop(call_frame.caught_exception.take());
        drop(std::mem::take(&mut call_frame.pending_action_items));
        drop(call_frame.resume_trace_entry.take());
        limit_buffer(&mut call_frame.variable_slot_items);
        limit_buffer(&mut call_frame.temporary_slot_items);
        limit_buffer(&mut call_frame.passed_parameter_items);
        limit_buffer(&mut call_frame.iterator_items);
        limit_buffer(&mut call_frame.trace_argument_items);
        limit_buffer(&mut call_frame.pending_call_items);
        hide_kept_memory(measure_frame_size(&call_frame));
        self.frame_items.push(call_frame);
    }
}

impl Default for FramePool {
    /// The pool's own lists have their full size from the start: growing
    /// them later would show in `memory_get_usage()` as memory a call
    /// kept.
    fn default() -> Self {
        Self {
            frame_items: Vec::with_capacity(Self::MAX_FRAME_COUNT),
            argument_list_items: Vec::with_capacity(Self::MAX_FRAME_COUNT),
        }
    }
}

impl Drop for FramePool {
    fn drop(&mut self) {
        // The memory counts again before it is freed.
        for call_frame in &self.frame_items {
            show_kept_memory(measure_frame_size(call_frame));
        }
        for argument_items in &self.argument_list_items {
            show_kept_memory(measure_vec_size(argument_items));
        }
    }
}

/// The bytes an array's buffer holds.
fn measure_vec_size<T>(value_items: &Vec<T>) -> usize {
    value_items.capacity() * std::mem::size_of::<T>()
}

/// The bytes an emptied frame holds: its box and its buffers.
fn measure_frame_size(call_frame: &CallFrame) -> usize {
    std::mem::size_of::<CallFrame>()
        + measure_vec_size(&call_frame.variable_slot_items)
        + measure_vec_size(&call_frame.temporary_slot_items)
        + measure_vec_size(&call_frame.passed_parameter_items)
        + measure_vec_size(&call_frame.iterator_items)
        + measure_vec_size(&call_frame.trace_argument_items)
        + measure_vec_size(&call_frame.pending_call_items)
}

/// Frees a buffer too big to keep.
fn limit_buffer<T>(value_items: &mut Vec<T>) {
    if value_items.capacity() > FramePool::MAX_BUFFER_LENGTH {
        *value_items = Vec::new();
    }
}
