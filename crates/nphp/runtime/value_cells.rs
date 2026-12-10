//! The values of a compiled program's memory, as the runtime's pieces
//! see them: `native_runtime.rs`, which every program carries, and
//! `names_runtime.rs`, which only a program that finds variables or
//! functions by name carries. Each piece builds this file into itself.

use crate::native_layout::{
    FALSE_TAG, FLOAT_TAG, HEAP_STATE_ADDRESS, INTEGER_TAG, MESSAGE_ADDRESS, MESSAGE_SIZE,
    TEXT_TAG, TRUE_TAG,
};
use crate::text_heap::{self, HeapState, TextBlock};
use crate::value_rules::{BufferWriter, OperationFailure, ValueView};

/// A value: its payload, and its type in the low byte of `cell_tag`.
#[repr(C)]
pub struct ValueCell {
    pub cell_payload: u64,
    pub cell_tag: u64,
}

/// The program's string heap.
pub fn find_heap_state() -> &'static mut HeapState {
    unsafe { &mut *(HEAP_STATE_ADDRESS as *mut HeapState) }
}

/// A cell's type.
pub fn read_tag(value_cell: *const ValueCell) -> u8 {
    unsafe { (*value_cell).cell_tag as u8 }
}

/// A cell's value, as the rules see it.
///
/// # Safety
/// The cell has a value.
pub unsafe fn view_cell<'cell>(value_cell: *const ValueCell) -> ValueView<'cell> {
    let cell_payload = unsafe { (*value_cell).cell_payload };
    match read_tag(value_cell) {
        INTEGER_TAG => ValueView::IntegerNumber(cell_payload as i64),
        FLOAT_TAG => ValueView::FloatNumber(f64::from_bits(cell_payload)),
        TRUE_TAG => ValueView::BooleanValue(true),
        FALSE_TAG => ValueView::BooleanValue(false),
        TEXT_TAG => unsafe {
            let text_block = cell_payload as *mut TextBlock;
            ValueView::TextBytes(core::slice::from_raw_parts(
                text_heap::find_text_bytes(text_block),
                (*text_block).text_length as usize,
            ))
        },
        _ => ValueView::NullValue,
    }
}

/// Lets go of a cell's value: a string may be freed.
///
/// # Safety
/// `value_cell` is a cell of the program's memory.
pub unsafe fn release_value(value_cell: *mut ValueCell) {
    if read_tag(value_cell) == TEXT_TAG {
        unsafe {
            text_heap::release_text(find_heap_state(), (*value_cell).cell_payload as *mut TextBlock);
        }
    }
}

/// `target = source`: a string is shared, and counted once more.
///
/// # Safety
/// Both are cells; the source has a value.
pub unsafe fn copy_cell(target_cell: *mut ValueCell, source_cell: *const ValueCell) {
    unsafe {
        if read_tag(source_cell) == TEXT_TAG {
            text_heap::retain_text((*source_cell).cell_payload as *mut TextBlock);
        }
        let (cell_payload, cell_tag) = ((*source_cell).cell_payload, (*source_cell).cell_tag);
        release_value(target_cell);
        (*target_cell) = ValueCell {
            cell_payload,
            cell_tag,
        };
    }
}

/// Writes a message at MESSAGE_ADDRESS; gives its length.
pub fn write_message(
    write_text: impl FnOnce(&mut BufferWriter<'_>) -> core::fmt::Result,
) -> u64 {
    let message_bytes =
        unsafe { core::slice::from_raw_parts_mut(MESSAGE_ADDRESS as *mut u8, MESSAGE_SIZE as usize) };
    let mut message_writer = BufferWriter {
        buffer_bytes: message_bytes,
        written_length: 0,
    };
    let _ = write_text(&mut message_writer);
    message_writer.written_length.max(1) as u64
}

/// Writes a failure's message at MESSAGE_ADDRESS; gives its length.
pub fn write_failure(operation_failure: OperationFailure) -> u64 {
    write_message(|message_writer| operation_failure.write_message(message_writer))
}

/// A block of the string heap for the runtime's own use (a table of
/// names, a call's extra values), which the heap doesn't count as a
/// string; null when there is no memory for it. Freed blocks are used
/// again, so asking for one on each call asks Linux for nothing.
pub fn allocate_uncounted(byte_count: u64) -> *mut TextBlock {
    let heap_state = find_heap_state();
    let uncounted_block = unsafe { text_heap::allocate_text(heap_state, byte_count) };
    if !uncounted_block.is_null() {
        heap_state.live_bytes -= byte_count;
    }
    uncounted_block
}

/// Lets go of a block [`allocate_uncounted`] gave.
///
/// # Safety
/// `uncounted_block` is such a block.
pub unsafe fn release_uncounted(uncounted_block: *mut TextBlock) {
    let heap_state = find_heap_state();
    unsafe {
        heap_state.live_bytes += (*uncounted_block).text_length;
        text_heap::release_text(heap_state, uncounted_block);
    }
}
