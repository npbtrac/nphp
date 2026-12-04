//! Reusing the buffers of finished call frames.
//!
//! Every PHP function call needs a frame with a few arrays (the variables,
//! the temporaries, which parameters were passed, the open `foreach`
//! loops, the arguments for stack traces). Allocating and freeing them on
//! every call is a large part of what a call costs, so a returning frame
//! hands its emptied buffers to this pool and the next call takes them
//! back. php-src gets the same effect from its VM stack, which it never
//! frees between calls.
//!
//! Pooled memory doesn't count in `memory_get_usage()` (see
//! `allocation_counter::hide_kept_memory`): a call leaves the numbers as
//! they were before it, as if its frame had been freed.

use std::mem::MaybeUninit;

use nphp_runtime::PhpValue;
use nphp_runtime::allocation_counter::{hide_kept_memory, show_kept_memory};

use super::{CallFrame, ForeachIterator, TraceArgument};

/// The buffers of one frame, empty: the variables are all unset and the
/// temporaries all null (they may be longer than the next frame needs).
#[derive(Default)]
pub(super) struct FrameBuffer {
    pub(super) variable_slot_items: Vec<Option<PhpValue>>,
    pub(super) temporary_slot_items: Vec<PhpValue>,
    pub(super) passed_parameter_items: Vec<bool>,
    pub(super) iterator_items: Vec<Option<ForeachIterator>>,
    pub(super) trace_argument_items: Vec<TraceArgument>,
}

/// The pool: a stack of emptied frame buffers, and the memory of finished
/// boxed frames.
pub(super) struct FramePool {
    buffer_items: Vec<FrameBuffer>,
    /// The memory of finished frames' boxes, reused by the next calls.
    #[allow(clippy::vec_box)]
    frame_box_items: Vec<Box<MaybeUninit<CallFrame>>>,
    /// Emptied argument lists of finished calls.
    argument_list_items: Vec<Vec<PhpValue>>,
}

impl FramePool {
    /// At most this many buffers are kept (a deeper recursion frees the
    /// rest).
    const MAX_BUFFER_COUNT: usize = 64;
    /// A buffer bigger than this many entries is freed, not kept.
    const MAX_BUFFER_LENGTH: usize = 512;

    /// A frame buffer: a pooled one, or a new empty one.
    pub(super) fn take_frame_buffer(&mut self) -> FrameBuffer {
        match self.buffer_items.pop() {
            Some(frame_buffer) => {
                show_kept_memory(measure_buffer_size(&frame_buffer));
                frame_buffer
            }
            None => FrameBuffer::default(),
        }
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
            || self.argument_list_items.len() >= Self::MAX_BUFFER_COUNT
        {
            return;
        }
        debug_assert!(argument_items.is_empty());
        hide_kept_memory(measure_vec_size(&argument_items));
        self.argument_list_items.push(argument_items);
    }

    /// The frame in a box, reusing a finished frame's memory when there
    /// is one.
    pub(super) fn box_frame(&mut self, call_frame: CallFrame) -> Box<CallFrame> {
        match self.frame_box_items.pop() {
            Some(frame_box) => {
                show_kept_memory(std::mem::size_of::<CallFrame>());
                Box::write(frame_box, call_frame)
            }
            None => Box::new(call_frame),
        }
    }

    /// Empties a finished frame and keeps its buffers. The values go in
    /// the order dropping the frame would release them (its fields'
    /// order), so destructors queue up the same way.
    pub(super) fn recycle_frame(&mut self, mut call_frame: Box<CallFrame>) {
        // The variables and temporaries are emptied in place and keep
        // their length: the next frame only fills or cuts the difference
        // (most temporaries are already empty, released after their last
        // read).
        let mut variable_slot_items = std::mem::take(&mut call_frame.variable_slot_items);
        for slot_value in &mut variable_slot_items {
            if slot_value.is_some() {
                drop(slot_value.take());
            }
        }
        drop(call_frame.include_label.take());
        let mut temporary_slot_items = std::mem::take(&mut call_frame.temporary_slot_items);
        for temporary_value in &mut temporary_slot_items {
            if !matches!(temporary_value, PhpValue::Null) {
                drop(std::mem::take(temporary_value));
            }
        }
        drop(std::mem::take(&mut call_frame.pending_call_items));
        let mut iterator_items = std::mem::take(&mut call_frame.iterator_items);
        iterator_items.clear();
        let mut passed_parameter_items = std::mem::take(&mut call_frame.passed_parameter_items);
        passed_parameter_items.clear();
        let mut trace_argument_items = std::mem::take(&mut call_frame.trace_argument_items);
        trace_argument_items.clear();
        if self.frame_box_items.len() < Self::MAX_BUFFER_COUNT {
            let frame_pointer = Box::into_raw(call_frame);
            // SAFETY: the pointer comes from a live box; the frame is
            // dropped once, here, and the box then holds no value, which
            // `MaybeUninit` allows (same size and alignment).
            let frame_box = unsafe {
                std::ptr::drop_in_place(frame_pointer);
                Box::from_raw(frame_pointer.cast::<MaybeUninit<CallFrame>>())
            };
            hide_kept_memory(std::mem::size_of::<CallFrame>());
            self.frame_box_items.push(frame_box);
        } else {
            drop(call_frame);
        }
        if self.buffer_items.len() >= Self::MAX_BUFFER_COUNT {
            return;
        }
        let frame_buffer = FrameBuffer {
            variable_slot_items: limit_buffer(variable_slot_items),
            temporary_slot_items: limit_buffer(temporary_slot_items),
            passed_parameter_items: limit_buffer(passed_parameter_items),
            iterator_items: limit_buffer(iterator_items),
            trace_argument_items: limit_buffer(trace_argument_items),
        };
        hide_kept_memory(measure_buffer_size(&frame_buffer));
        self.buffer_items.push(frame_buffer);
    }
}

impl Default for FramePool {
    /// The pool's own lists have their full size from the start: growing
    /// them later would show in `memory_get_usage()` as memory a call
    /// kept.
    fn default() -> Self {
        Self {
            buffer_items: Vec::with_capacity(Self::MAX_BUFFER_COUNT),
            frame_box_items: Vec::with_capacity(Self::MAX_BUFFER_COUNT),
            argument_list_items: Vec::with_capacity(Self::MAX_BUFFER_COUNT),
        }
    }
}

impl Drop for FramePool {
    fn drop(&mut self) {
        // The memory counts again before it is freed.
        for frame_buffer in &self.buffer_items {
            show_kept_memory(measure_buffer_size(frame_buffer));
        }
        show_kept_memory(self.frame_box_items.len() * std::mem::size_of::<CallFrame>());
        for argument_items in &self.argument_list_items {
            show_kept_memory(measure_vec_size(argument_items));
        }
    }
}

/// The bytes an array's buffer holds.
fn measure_vec_size<T>(value_items: &Vec<T>) -> usize {
    value_items.capacity() * std::mem::size_of::<T>()
}

/// The bytes a buffer's arrays hold.
fn measure_buffer_size(frame_buffer: &FrameBuffer) -> usize {
    measure_vec_size(&frame_buffer.variable_slot_items)
        + measure_vec_size(&frame_buffer.temporary_slot_items)
        + measure_vec_size(&frame_buffer.passed_parameter_items)
        + measure_vec_size(&frame_buffer.iterator_items)
        + measure_vec_size(&frame_buffer.trace_argument_items)
}

/// An empty array, or a new one when the old one is too big to keep.
fn limit_buffer<T>(value_items: Vec<T>) -> Vec<T> {
    if value_items.capacity() > FramePool::MAX_BUFFER_LENGTH {
        Vec::new()
    } else {
        value_items
    }
}
