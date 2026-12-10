//! The values of a compiled program's memory, as the runtime's pieces
//! see them: `native_runtime.rs`, which every program carries, and
//! `names_runtime.rs`, which only a program that finds variables or
//! functions by name carries. Each piece builds this file into itself.

use crate::native_layout::{
    FALSE_TAG, FLOAT_TAG, HEAP_STATE_ADDRESS, INTEGER_TAG, MESSAGE_ADDRESS, MESSAGE_SIZE,
    PENDING_ADDRESS, PENDING_SIZE, TEXT_TAG, TRUE_TAG,
};
use crate::php_messages::{NoticeList, ThrownClass, write_call_frame};
use crate::text_heap::{self, HeapState, TextBlock};
use crate::value_rules::{BufferWriter, OperationFailure, ValueView};

/// What a runtime routine gives when it worked and PHP's warnings for
/// it wait ([`keep_message`]): the compiled code prints them with its
/// place, then goes on.
pub const NOTICED_RESULT: u64 = u64::MAX;

/// The first byte of a failure's message at MESSAGE_ADDRESS: the error
/// PHP throws (a [`ThrownClass`]'s number), or one of these.
pub const FATAL_KIND: u8 = 5;
/// A limit of nphp's own, in nphp's words.
pub const OWN_LIMIT_KIND: u8 = 6;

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

/// Writes a failure's message at MESSAGE_ADDRESS, after the byte of its
/// kind ([`FATAL_KIND`], [`OWN_LIMIT_KIND`], or the class PHP throws);
/// gives its length.
pub fn write_stop(
    stop_kind: u8,
    write_text: impl FnOnce(&mut BufferWriter<'_>) -> core::fmt::Result,
) -> u64 {
    write_message(|message_writer| {
        message_writer.buffer_bytes[0] = stop_kind;
        message_writer.written_length = 1;
        write_text(message_writer)
    })
}

/// The kind byte of a failure PHP may throw.
pub fn find_stop_kind(thrown_class: Option<ThrownClass>) -> u8 {
    match thrown_class {
        Some(thrown_class) => thrown_class as u8,
        None => OWN_LIMIT_KIND,
    }
}

/// Writes a failure's message at MESSAGE_ADDRESS; gives its length.
pub fn write_failure(operation_failure: OperationFailure) -> u64 {
    write_stop(find_stop_kind(operation_failure.find_thrown_class()), |message_writer| {
        operation_failure.write_message(message_writer)
    })
}

/// Adds to the message at MESSAGE_ADDRESS, `message_length` bytes long,
/// a 0 byte and the frame of the call of PHP's function that failed
/// (`rand('x', 3)`), which the error's stack trace shows; gives the new
/// length.
///
/// # Safety
/// `argument_cells` are `argument_count` cells with values.
pub unsafe fn append_call_frame(
    message_length: u64,
    function_name: &str,
    argument_cells: *const ValueCell,
    argument_count: u64,
) -> u64 {
    let message_bytes =
        unsafe { core::slice::from_raw_parts_mut(MESSAGE_ADDRESS as *mut u8, MESSAGE_SIZE as usize) };
    let start_length = message_length as usize;
    if start_length + 1 >= message_bytes.len() {
        return message_length;
    }
    message_bytes[start_length] = 0;
    let mut message_writer = BufferWriter {
        buffer_bytes: &mut message_bytes[start_length + 1..],
        written_length: 0,
    };
    let argument_views =
        (0..argument_count as usize).map(|argument_index| unsafe { view_cell(argument_cells.add(argument_index)) });
    if write_call_frame(function_name.as_bytes(), argument_views, &mut message_writer).is_err() {
        return message_length;
    }
    (start_length + 1 + message_writer.written_length) as u64
}

/// Keeps a warning's, a notice's or a deprecation's message, of
/// `error_level`, for the compiled code to print with its place: in a
/// block of the heap made when the first one comes ([`PENDING_ADDRESS`]
/// keeps its address; its first 8 bytes, how many are used). Entries
/// are the level, the message's length, and the message.
pub fn keep_message(
    error_level: i64,
    write_text: impl FnOnce(&mut BufferWriter<'_>) -> core::fmt::Result,
) {
    unsafe {
        let mut pending_block = *(PENDING_ADDRESS as *const *mut TextBlock);
        if pending_block.is_null() {
            pending_block = allocate_uncounted(PENDING_SIZE);
            if pending_block.is_null() {
                return;
            }
            *(PENDING_ADDRESS as *mut *mut TextBlock) = pending_block;
            *(text_heap::find_text_bytes(pending_block) as *mut u64) = 0;
        }
        let pending_bytes = core::slice::from_raw_parts_mut(
            text_heap::find_text_bytes(pending_block),
            PENDING_SIZE as usize,
        );
        let used_length = *(pending_bytes.as_ptr() as *const u64) as usize + 8;
        if used_length + 16 >= pending_bytes.len() {
            return;
        }
        let mut message_writer = BufferWriter {
            buffer_bytes: &mut pending_bytes[used_length + 16..],
            written_length: 0,
        };
        let _ = write_text(&mut message_writer);
        let message_length = message_writer.written_length;
        pending_bytes[used_length..used_length + 8].copy_from_slice(&error_level.to_le_bytes());
        pending_bytes[used_length + 8..used_length + 16]
            .copy_from_slice(&(message_length as u64).to_le_bytes());
        let entry_length = (16 + message_length).next_multiple_of(8);
        *(pending_bytes.as_mut_ptr() as *mut u64) = (used_length - 8 + entry_length) as u64;
    }
}

/// Keeps the notices an operation gave ([`keep_message`]): gives
/// [`NOTICED_RESULT`] when there were some, else 0.
pub fn keep_notices(notice_list: &NoticeList) -> u64 {
    if !notice_list.has_notices() {
        return 0;
    }
    for value_notice in notice_list.take_notices() {
        keep_message(value_notice.find_level(), |message_writer| {
            value_notice.write_message(message_writer)
        });
    }
    NOTICED_RESULT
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
