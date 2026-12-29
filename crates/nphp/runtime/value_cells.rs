//! The values of a compiled program's memory, as the runtime's pieces
//! see them: `native_runtime.rs`, which every program carries, and
//! `names_runtime.rs`, which only a program that finds variables or
//! functions by name carries. Each piece builds this file into itself.

use crate::array_blocks::{ArrayValue, ArrayView};
use crate::array_items::ItemValue;
use crate::native_layout::{
    ARRAY_TAG, CLOSURE_TAG, FALSE_TAG, FLOAT_TAG, HEAP_STATE_ADDRESS, INTEGER_TAG, MESSAGE_ADDRESS, MESSAGE_SIZE, REFERENCE_TAG,
    PENDING_ADDRESS, PENDING_SIZE, TEXT_TAG, TRUE_TAG,
};
use crate::php_messages::{NoticeList, ThrownClass, write_call_frame};
use crate::closure_blocks::{ClosureValue, ClosureView};
use crate::reference_blocks::ReferenceValue;
use crate::text_heap::{self, HeapState, TextBlock};
use crate::value_rules::{OperationFailure, ValueView, is_same_bytes};

/// The first byte of a failure's message at MESSAGE_ADDRESS: the error
/// PHP throws (a [`ThrownClass`]'s number), or one of these.
pub const FATAL_KIND: u8 = 7;
/// A limit of nphp's own, in nphp's words.
pub const OWN_LIMIT_KIND: u8 = 8;
/// PHP's report begun by code from `eval` or an include the program
/// didn't compile: the address and the length of its bytes follow
/// (`runtime/stop_reports.rs` says how they are laid out).
pub const BEGUN_REPORT_KIND: u8 = 9;
/// PHP's ArgumentCountError for too few values in a call the compiled
/// code made by name: its text names the call's place with
/// [`STOP_PLACE_MARK`]; a 0 byte, the call's frame, a 0 byte and the
/// address of the record of where the function is declared follow.
pub const FEW_ARGUMENTS_KIND: u8 = 10;
/// Around the frame of a call `call_user_func` made with values given by
/// name, in a message: its own frame follows (PHP shows both).
pub const USER_CALL_MARK: u8 = 1;

/// A call of `call_user_func` or `call_user_func_array` (its number) that
/// calls a function of an extension: the cells of its own values
/// ([`crate::native_layout::USER_CALL_FIELD`]).
#[allow(dead_code)]
#[derive(Clone, Copy)]
#[repr(C)]
pub struct UserCall {
    pub function_number: i64,
    pub first_cell: *const ItemValue,
    pub value_count: u64,
}

/// The frames of a failed call: those that have [`USER_CALL_MARK`] already,
/// and the last, which has no mark yet.
#[cold]
pub fn split_marked_frames(frame_bytes: &[u8]) -> (&[u8], &[u8]) {
    match frame_bytes.iter().rposition(|&frame_byte| frame_byte == USER_CALL_MARK) {
        Some(mark_offset) => frame_bytes.split_at(mark_offset + 1),
        None => (&[], frame_bytes),
    }
}

/// Not a failure: `exit` ends the script. Whether it gives an exit
/// status (1 byte), the status, then the address and the length of the
/// text to print follow (8 bytes each).
pub const EXIT_KIND: u8 = 11;
/// In a report's text, where the place the compiled code stopped is
/// written as `<path> on line <line>`.
pub const STOP_PLACE_MARK: u8 = 4;
/// Starts a frame whose place the code around gives, in a report another
/// piece of the runtime began.
pub const PLACE_FRAME_MARK: u8 = 3;

/// The bytes of a report code from `eval` began, and the number that says
/// how long its head is (`runtime/eval_glue.rs` lays them out), from what
/// follows [`BEGUN_REPORT_KIND`] in the message.
///
/// # Safety
/// The message is one that piece wrote, or [`add_begun_frame`].
pub unsafe fn read_begun_report<'report>(message_rest: &[u8]) -> Option<(&'report [u8], u64)> {
    let mut number_items = message_rest.as_chunks::<8>().0.iter();
    let mut read_number = || number_items.next().map(|&number_bytes| u64::from_le_bytes(number_bytes));
    let (report_address, report_length, head_number) = (read_number()?, read_number()?, read_number()?);
    // Safety: the report's bytes are never let go of: the script ends with
    // it.
    let report_bytes = unsafe {
        core::slice::from_raw_parts(report_address as *const u8, report_length as usize)
    };
    Some((report_bytes, head_number))
}

/// Adds a call's frame, whose place the compiled code gives, to a report
/// code from `eval` began: its last frame is of the function that call
/// called, so PHP itself made it, and has no place, nor has its message.
/// Gives the new message's length; `None`, with nothing done, for a report
/// with no such frame. When there is no memory, the message stays as it is.
///
/// # Safety
/// As [`read_begun_report`].
#[cold]
pub unsafe fn add_begun_frame(
    message_rest: &[u8],
    write_outer: &dyn Fn(&mut MessageWriter) -> core::fmt::Result,
) -> Option<u64> {
    // Safety: the caller's promise.
    let (report_bytes, head_number) = unsafe { read_begun_report(message_rest) }?;
    // The new message may be written over this one.
    let kept_rest = *message_rest.first_chunk::<24>()?;
    let frame_offset = report_bytes.iter().rposition(|&report_byte| report_byte == 0)?;
    let frame_bytes = report_bytes[frame_offset + 1..].strip_prefix(&[PLACE_FRAME_MARK])?;
    let (head_bytes, head_rest) =
        report_bytes[..=frame_offset].split_at_checked((head_number >> 1) as usize)?;
    let (head_start, head_end) = match head_number & 1 {
        0 => (head_bytes, &[][..]),
        _ => split_place_words(head_bytes),
    };
    let marked_length = write_message(|message_writer| {
        message_writer.write_bytes(head_start)?;
        message_writer.write_bytes(head_end)?;
        message_writer.write_bytes(head_rest)?;
        message_writer.write_bytes(b"[internal function]: ")?;
        message_writer.write_bytes(frame_bytes)?;
        message_writer.write_bytes(&[0, PLACE_FRAME_MARK])?;
        write_outer(message_writer)
    });
    // It stays: the script ends with it.
    let report_block = allocate_uncounted(marked_length);
    if report_block.is_null() {
        return Some(write_stop(BEGUN_REPORT_KIND, |message_writer| {
            message_writer.write_bytes(&kept_rest)
        }));
    }
    // Safety: the message is where its address says, and the block has as
    // many bytes.
    let report_start = unsafe {
        let report_start = text_heap::find_text_bytes(report_block);
        let marked_bytes = *(MESSAGE_ADDRESS as *const u64) as *const u8;
        core::ptr::copy_nonoverlapping(marked_bytes, report_start, marked_length as usize);
        report_start as u64
    };
    let head_length = (head_start.len() + head_end.len()) as u64;
    Some(write_stop(BEGUN_REPORT_KIND, |message_writer| {
        message_writer.write_bytes(&report_start.to_le_bytes())?;
        message_writer.write_bytes(&marked_length.to_le_bytes())?;
        message_writer.write_bytes(&(head_length << 1).to_le_bytes())
    }))
}

/// The text of an error of too few values, before and after the words that
/// name the place of the call: PHP gives none for a call it makes itself.
pub fn split_place_words(text_bytes: &[u8]) -> (&[u8], &[u8]) {
    const PLACE_WORDS: [u8; 5] = [b' ', b'i', b'n', b' ', STOP_PLACE_MARK];
    text_bytes
        .windows(PLACE_WORDS.len())
        .position(|text_window| text_window == PLACE_WORDS)
        .map_or((text_bytes, &[]), |words_offset| {
            (
                &text_bytes[..words_offset],
                &text_bytes[words_offset + PLACE_WORDS.len()..],
            )
        })
}

/// A value: its payload, and its type in the low byte of `cell_tag`.
#[repr(C)]
pub struct ValueCell {
    pub cell_payload: u64,
    pub cell_tag: u64,
}

/// The program's string heap.
pub fn find_heap_state() -> &'static mut HeapState {
    // Safety: the heap's state is at a fixed place of the program's
    // memory, which is always mapped; all zeros is a valid state.
    unsafe { &mut *(HEAP_STATE_ADDRESS as *mut HeapState) }
}

/// A cell's type.
pub fn read_tag(value_cell: *const ValueCell) -> u8 {
    // Safety: the compiled code and the runtime pass only cells of the
    // program's memory or of the runtime's own stack.
    unsafe { (*value_cell).cell_tag as u8 }
}

/// A cell's value, as the rules see it.
///
/// # Safety
/// The cell has a value.
pub unsafe fn view_cell<'cell>(value_cell: *const ValueCell) -> ValueView<'cell> {
    // Safety: the caller gives a cell.
    let cell_payload = unsafe { (*value_cell).cell_payload };
    match read_tag(value_cell) {
        INTEGER_TAG => ValueView::IntegerNumber(cell_payload as i64),
        FLOAT_TAG => ValueView::FloatNumber(f64::from_bits(cell_payload)),
        TRUE_TAG => ValueView::BooleanValue(true),
        FALSE_TAG => ValueView::BooleanValue(false),
        // Safety: only a cell tagged as a string holds a block, live as
        // long as the cell keeps it.
        TEXT_TAG => unsafe {
            let text_block = cell_payload as *mut TextBlock;
            ValueView::TextBytes(core::slice::from_raw_parts(
                text_heap::find_text_bytes(text_block),
                (*text_block).text_length as usize,
            ))
        },
        // Safety: only a cell tagged as an array holds one's block, live as
        // long as the cell keeps it.
        ARRAY_TAG => unsafe { ValueView::ArrayItems(ArrayView::from_address(cell_payload)) },
        // Safety: only a cell tagged as a closure holds one's block, live
        // as long as the cell keeps it.
        CLOSURE_TAG => unsafe { ValueView::ClosureItem(ClosureView::from_address(cell_payload)) },
        // Safety: what a reference holds is a cell with a value, and none
        // holds another.
        REFERENCE_TAG => unsafe { view_cell(find_held_cell(value_cell.cast_mut())) },
        _ => ValueView::NullValue,
    }
}

/// The bytes of both cells, when both hold strings: read at once, not
/// through [`view_cell`], as comparing strings is one of the things
/// scripts do most.
///
/// # Safety
/// Both are cells with values.
#[inline(always)]
pub unsafe fn view_text_pair<'cell>(
    left_cell: *const ValueCell,
    right_cell: *const ValueCell,
) -> Option<(&'cell [u8], &'cell [u8])> {
    if read_tag(left_cell) != TEXT_TAG || read_tag(right_cell) != TEXT_TAG {
        return None;
    }
    let view_block = |value_cell: *const ValueCell| {
        // Safety: a cell tagged as a string holds a block, live as long as
        // the cell keeps it.
        unsafe {
            let text_block = (*value_cell).cell_payload as *mut TextBlock;
            core::slice::from_raw_parts(
                text_heap::find_text_bytes(text_block),
                (*text_block).text_length as usize,
            )
        }
    };
    Some((view_block(left_cell), view_block(right_cell)))
}

/// Whether two strings' blocks hold the same bytes. Up to eight bytes
/// are compared in one read of the first eight, which every string's block
/// has: those after the string are shifted away. A read of bytes before
/// the string would wait where its length was just written.
///
/// # Safety
/// Both strings are views of [`view_text_pair`].
#[inline(always)]
pub unsafe fn is_same_view(left_bytes: &[u8], right_bytes: &[u8]) -> bool {
    let text_length = left_bytes.len();
    if text_length != right_bytes.len() {
        return false;
    }
    if text_length == 0 || left_bytes.as_ptr() == right_bytes.as_ptr() {
        return true;
    }
    if text_length > 8 {
        return is_same_bytes(left_bytes, right_bytes);
    }
    // Safety: a block is a whole number of times eight bytes, and one
    // written in the script has eight after its header at least.
    let read_start = |text_bytes: &[u8]| unsafe { text_bytes.as_ptr().cast::<u64>().read_unaligned() };
    (read_start(left_bytes) ^ read_start(right_bytes)) << (64 - 8 * text_length) == 0
}

/// Lets go of a cell's value: a string or an array may be freed.
///
/// # Safety
/// `value_cell` is a cell of the program's memory.
#[inline(always)]
pub unsafe fn release_value(value_cell: *mut ValueCell) {
    // The one test most values need: the counted ones have the last tags.
    const _: () = assert!(TEXT_TAG < ARRAY_TAG && ARRAY_TAG < REFERENCE_TAG);
    if read_tag(value_cell) < TEXT_TAG {
        return;
    }
    if read_tag(value_cell) == TEXT_TAG {
        // Safety: the tag says the payload is a live block, which this
        // cell's use lets go of.
        unsafe {
            text_heap::release_text(find_heap_state(), (*value_cell).cell_payload as *mut TextBlock);
        }
    } else if read_tag(value_cell) == ARRAY_TAG {
        // Safety: the tag says the payload is an array's live block.
        unsafe { release_array(value_cell) };
    } else if read_tag(value_cell) == REFERENCE_TAG {
        // Safety: the tag says the payload is a reference's live block.
        unsafe { release_reference(value_cell) };
    } else if read_tag(value_cell) == CLOSURE_TAG {
        // Safety: the tag says the payload is a closure's live block.
        unsafe { release_closure(value_cell) };
    }
}

/// [`release_value`] of an array: apart from it, so that the routines that
/// let go of a string or a number need nothing saved for it.
///
/// # Safety
/// As [`release_value`]; the cell holds an array.
#[inline(never)]
unsafe fn release_array(value_cell: *mut ValueCell) {
    // Safety: the cell's use of the block is let go of.
    unsafe { drop(ArrayValue::from_address((*value_cell).cell_payload)) };
}

/// [`release_array`] of a reference.
///
/// # Safety
/// As [`release_value`]; the cell holds a reference.
#[inline(never)]
unsafe fn release_reference(value_cell: *mut ValueCell) {
    // Safety: the cell's use of the block is let go of.
    unsafe { drop(ReferenceValue::from_address((*value_cell).cell_payload)) };
}

/// [`release_array`] of a closure.
///
/// # Safety
/// As [`release_value`]; the cell holds a closure.
#[cold]
#[inline(never)]
unsafe fn release_closure(value_cell: *mut ValueCell) {
    // Safety: the cell's use of the block is let go of.
    unsafe { drop(ClosureValue::from_address((*value_cell).cell_payload)) };
}

/// One use more of the reference in a cell: apart, as [`release_array`].
///
/// # Safety
/// The cell holds a reference.
#[cold]
#[inline(never)]
unsafe fn retain_reference(value_cell: *const ValueCell) {
    // Safety: the tag says the payload is a reference's live block, whose
    // use stays the cell's.
    unsafe {
        let shared_value = core::mem::ManuallyDrop::new(ReferenceValue::from_address(
            (*value_cell).cell_payload,
        ));
        core::mem::forget((*shared_value).clone());
    }
}

/// The cell of a variable's value: its own, or its reference's.
///
/// # Safety
/// It is a cell; the one given is live as long as it holds the reference.
#[inline(always)]
pub unsafe fn find_held_cell(value_cell: *mut ValueCell) -> *mut ValueCell {
    if read_tag(value_cell) != REFERENCE_TAG {
        return value_cell;
    }
    // Safety: the tag says the payload is a reference's live block, whose
    // use stays the cell's.
    unsafe {
        let shared_value = core::mem::ManuallyDrop::new(ReferenceValue::from_address(
            (*value_cell).cell_payload,
        ));
        (*shared_value.find_value_mut()).find_cell_mut()
    }
}

/// The two words of a cell, each loaded alone. The program's own code
/// writes a cell as two words, and one load of both right after would
/// wait until both are in the cache: the processor hands a load the
/// bytes of one write that is on its way, never of two.
///
/// # Safety
/// It is a cell.
#[inline(always)]
pub unsafe fn read_cell_words(value_cell: *const ValueCell) -> ValueCell {
    // Safety: the caller's promise. Volatile only so that the compiler
    // keeps them two loads.
    unsafe {
        ValueCell {
            cell_payload: core::ptr::read_volatile(&raw const (*value_cell).cell_payload),
            cell_tag: core::ptr::read_volatile(&raw const (*value_cell).cell_tag),
        }
    }
}

/// `target = source`: a string is shared, and counted once more.
///
/// # Safety
/// Both are cells; the source has a value.
#[inline]
pub unsafe fn copy_cell(target_cell: *mut ValueCell, source_cell: *const ValueCell) {
    // Safety: the source's string is retained before the target lets go
    // of its own, so `$a = $a` frees nothing.
    unsafe {
        if read_tag(source_cell) == TEXT_TAG {
            text_heap::retain_text((*source_cell).cell_payload as *mut TextBlock);
        } else if read_tag(source_cell) == ARRAY_TAG {
            let array_view = ArrayView::from_address((*source_cell).cell_payload);
            core::mem::forget(array_view.share_array());
        } else if read_tag(source_cell) == REFERENCE_TAG {
            retain_reference(source_cell);
        } else if read_tag(source_cell) == CLOSURE_TAG {
            let closure_view = ClosureView::from_address((*source_cell).cell_payload);
            core::mem::forget(closure_view.share_closure());
        }
        let source_words = read_cell_words(source_cell);
        release_value(target_cell);
        (*target_cell) = source_words;
    }
}

/// Puts a new string in a cell. 0, or the length of the message of why it
/// fails.
///
/// # Safety
/// `target_cell` is a cell of the program's memory, and `text_bytes` are
/// not those of the string it holds.
pub unsafe fn write_text(target_cell: *mut ValueCell, text_bytes: &[u8]) -> u64 {
    // Safety: the block holds `text_bytes.len()` bytes.
    unsafe {
        let text_block = text_heap::allocate_text(find_heap_state(), text_bytes.len() as u64);
        if text_block.is_null() {
            return write_failure(crate::script_memory::find_text_failure());
        }
        core::ptr::copy_nonoverlapping(
            text_bytes.as_ptr(),
            text_heap::find_text_bytes(text_block),
            text_bytes.len(),
        );
        release_value(target_cell);
        (*target_cell) = ValueCell {
            cell_payload: text_block as u64,
            cell_tag: u64::from(TEXT_TAG),
        };
    }
    0
}

/// A message the runtime writes: in a fixed buffer, then, when it is
/// longer, in a block of the heap that grows (a name of a million bytes
/// is printed whole, as PHP prints it).
pub struct MessageWriter {
    fixed_bytes: *mut u8,
    fixed_size: usize,
    spill_block: *mut TextBlock,
    spill_size: usize,
    written_length: usize,
}

impl MessageWriter {
    /// A message written in `fixed_size` bytes at `fixed_bytes` first.
    pub fn create_writer(fixed_bytes: *mut u8, fixed_size: usize) -> MessageWriter {
        MessageWriter {
            // Never null, even with no fixed buffer.
            fixed_bytes: if fixed_bytes.is_null() {
                core::ptr::NonNull::dangling().as_ptr()
            } else {
                fixed_bytes
            },
            fixed_size,
            spill_block: core::ptr::null_mut(),
            spill_size: 0,
            written_length: 0,
        }
    }

    /// Writes bytes that may not be text; fails when the heap has no
    /// memory for them (what was written stays). One copy: a function that
    /// writes one of many messages calls it for each of their parts.
    #[inline(never)]
    pub fn write_bytes(&mut self, written_bytes: &[u8]) -> core::fmt::Result {
        let needed_length = self.written_length + written_bytes.len();
        let capacity_size = if self.spill_block.is_null() {
            self.fixed_size
        } else {
            self.spill_size
        };
        if needed_length > capacity_size {
            self.grow_block(needed_length.max(capacity_size * 2).max(1024))?;
        }
        // Safety: the room is now at least `needed_length` bytes.
        unsafe {
            core::ptr::copy_nonoverlapping(
                written_bytes.as_ptr(),
                self.find_start().add(self.written_length),
                written_bytes.len(),
            );
        }
        self.written_length = needed_length;
        Ok(())
    }

    /// Where the message's bytes are.
    pub fn find_start(&self) -> *mut u8 {
        if self.spill_block.is_null() {
            self.fixed_bytes
        } else {
            // Safety: a block this writer holds.
            unsafe { text_heap::find_text_bytes(self.spill_block) }
        }
    }

    pub fn find_length(&self) -> usize {
        self.written_length
    }

    /// Lets go of the heap's block, once the message is copied.
    pub fn release_block(self) {
        if !self.spill_block.is_null() {
            // Safety: the writer is taken, so its block is let go of once.
            unsafe { release_uncounted(self.spill_block) };
        }
    }

    /// Moves the message to a block of the heap of `new_size` bytes, more
    /// than it had. Never copied into its callers: each word a message has
    /// is written by a call of its own.
    #[cold]
    #[inline(never)]
    fn grow_block(&mut self, new_size: usize) -> core::fmt::Result {
        let new_block = allocate_uncounted(new_size as u64);
        if new_block.is_null() {
            return Err(core::fmt::Error);
        }
        // Safety: the new block holds `new_size` bytes, more than
        // the `written_length` bytes written so far.
        unsafe {
            core::ptr::copy_nonoverlapping(
                self.find_start(),
                text_heap::find_text_bytes(new_block),
                self.written_length,
            );
        }
        if !self.spill_block.is_null() {
            // Safety: the old block came from allocate_uncounted, and
            // its bytes are copied.
            unsafe { release_uncounted(self.spill_block) };
        }
        self.spill_block = new_block;
        self.spill_size = new_size;
        Ok(())
    }
}

impl core::fmt::Write for MessageWriter {
    #[inline(always)]
    fn write_str(&mut self, written_text: &str) -> core::fmt::Result {
        self.write_bytes(written_text.as_bytes())
    }
}

/// Writes a message for the compiled code (it stops the script): the
/// address of its bytes at MESSAGE_ADDRESS, then, when they fit, the
/// bytes after it; else a block of the heap, which stays. Gives its
/// length.
#[inline(always)]
pub fn write_message(write_text: impl FnOnce(&mut MessageWriter) -> core::fmt::Result) -> u64 {
    write_message_once(&mut run_once(write_text))
}

/// A writer of a message as code that isn't copied for each one takes it:
/// it writes the first time it is called.
#[inline(always)]
fn run_once(
    write_text: impl FnOnce(&mut MessageWriter) -> core::fmt::Result,
) -> impl FnMut(&mut MessageWriter) -> core::fmt::Result {
    let mut write_text = Some(write_text);
    move |message_writer| match write_text.take() {
        Some(write_text) => write_text(message_writer),
        None => Ok(()),
    }
}

/// [`write_message`], in one copy for all the messages.
#[inline(never)]
fn write_message_once(
    write_text: &mut dyn FnMut(&mut MessageWriter) -> core::fmt::Result,
) -> u64 {
    let mut message_writer = MessageWriter::create_writer(
        (MESSAGE_ADDRESS + 8) as *mut u8,
        MESSAGE_SIZE as usize - 8,
    );
    let _ = write_text(&mut message_writer);
    if message_writer.find_length() == 0 {
        let _ = message_writer.write_bytes(&[OWN_LIMIT_KIND]);
    }
    // Safety: MESSAGE_ADDRESS is a fixed field of the program's memory.
    unsafe { *(MESSAGE_ADDRESS as *mut u64) = message_writer.find_start() as u64 };
    message_writer.find_length() as u64
}

/// Writes a failure's message ([`write_message`]), after the byte of its
/// kind ([`FATAL_KIND`], [`OWN_LIMIT_KIND`], or the class PHP throws);
/// gives its length.
#[inline(always)]
pub fn write_stop(
    stop_kind: u8,
    write_text: impl FnOnce(&mut MessageWriter) -> core::fmt::Result,
) -> u64 {
    write_message(|message_writer| {
        message_writer.write_bytes(&[stop_kind])?;
        write_text(message_writer)
    })
}

/// Writes the message of `exit`, which ends the script
/// (`runtime/stop_reports.rs`) with `exit_status`, if it gives one, after
/// `exit_text`, which stays until the program ends. Gives its length.
pub fn write_exit_call(exit_status: Option<u8>, exit_text: &[u8]) -> u64 {
    write_stop(EXIT_KIND, |message_writer| {
        message_writer.write_bytes(&[
            u8::from(exit_status.is_some()),
            exit_status.unwrap_or_default(),
        ])?;
        message_writer.write_bytes(&(exit_text.as_ptr() as u64).to_le_bytes())?;
        message_writer.write_bytes(&(exit_text.len() as u64).to_le_bytes())
    })
}

/// As [`append_call_frame`], with the values' views.
#[inline(always)]
pub fn append_frame_views<'value>(
    message_length: u64,
    function_name: &str,
    mut argument_views: impl Iterator<Item = ValueView<'value>>,
) -> u64 {
    append_listed_views(message_length, function_name, &mut argument_views)
}

/// [`append_frame_views`], in one copy for all the callers.
#[cold]
#[inline(never)]
fn append_listed_views<'value>(
    message_length: u64,
    function_name: &str,
    argument_views: &mut dyn Iterator<Item = ValueView<'value>>,
) -> u64 {
    append_frame_text(message_length, &mut |frame_writer| {
        write_call_frame(function_name.as_bytes(), &mut *argument_views, frame_writer)
    })
}

/// As [`append_call_frame`], with a frame `write_frame` writes. One copy
/// for all the callers: it is only written when the script stops.
#[cold]
#[inline(never)]
pub fn append_frame_text(
    message_length: u64,
    write_frame: &mut dyn FnMut(&mut MessageWriter) -> core::fmt::Result,
) -> u64 {
    // Safety: `message_length` is what write_message gave for the message
    // whose address it left at MESSAGE_ADDRESS.
    let message_start = unsafe { *(MESSAGE_ADDRESS as *const u64) } as *const u8;
    // Safety: as above.
    let message_bytes = unsafe { core::slice::from_raw_parts(message_start, message_length as usize) };
    // The message may be in the fixed buffer it is written to again:
    // written elsewhere first. On the stack when it fits, since the
    // memory limit may just have been reached and the heap then gives
    // nothing.
    let mut frame_bytes = [0u8; 1024];
    let mut frame_writer = MessageWriter::create_writer(frame_bytes.as_mut_ptr(), frame_bytes.len());
    let _ = frame_writer.write_bytes(&[0]);
    let _ = write_frame(&mut frame_writer);
    // Safety: the writer's bytes, which stay until it lets go of them.
    let frame_bytes =
        unsafe { core::slice::from_raw_parts(frame_writer.find_start(), frame_writer.find_length()) };
    let mut whole_bytes = [0u8; 2048];
    let mut new_writer = MessageWriter::create_writer(whole_bytes.as_mut_ptr(), whole_bytes.len());
    let _ = new_writer.write_bytes(message_bytes);
    let _ = new_writer.write_bytes(frame_bytes);
    frame_writer.release_block();
    let message_length = write_message(|message_writer| {
        // Safety: the writer's bytes; it is not written to any more.
        let all_bytes =
            unsafe { core::slice::from_raw_parts(new_writer.find_start(), new_writer.find_length()) };
        message_writer.write_bytes(all_bytes)
    });
    // write_message copied the bytes.
    new_writer.release_block();
    message_length
}

/// Keeps a warning's, a notice's or a deprecation's message, of
/// `error_level`, for the compiled code to print with its place: in the
/// block at PENDING_ADDRESS (8 bytes of used length, then entries, each
/// on 8 bytes: the level, the message's length, and the message), which
/// grows as needed.
#[inline(always)]
pub fn keep_message(
    error_level: i64,
    write_text: impl FnOnce(&mut MessageWriter) -> core::fmt::Result,
) {
    keep_message_once(error_level, &mut run_once(write_text));
}

/// [`keep_message`], in one copy for all the messages.
#[inline(never)]
fn keep_message_once(
    error_level: i64,
    write_text: &mut dyn FnMut(&mut MessageWriter) -> core::fmt::Result,
) {
    // Written by the writer before it is read: not cleared first.
    let mut fixed_bytes = [core::mem::MaybeUninit::<u8>::uninit(); 256];
    let mut message_writer =
        MessageWriter::create_writer(fixed_bytes.as_mut_ptr().cast::<u8>(), fixed_bytes.len());
    let _ = write_text(&mut message_writer);
    // Safety: the writer wrote these bytes, which stay until it is let go of.
    let message_bytes =
        unsafe { core::slice::from_raw_parts(message_writer.find_start(), message_writer.find_length()) };
    keep_message_bytes(error_level, message_bytes);
    message_writer.release_block();
}

/// [`keep_message`] of a message already written (the script's string of
/// `trigger_error`): copied once, into the block. One routine for all that
/// warn, as each copy of it is in every program.
#[inline(never)]
pub fn keep_message_bytes(error_level: i64, message_bytes: &[u8]) {
    let message_length = message_bytes.len();
    // Safety: the block at PENDING_ADDRESS, when there is one, holds its
    // used length and its size in its first 16 bytes, and the entries
    // after them; an entry is written only once the block has room for it.
    unsafe {
        let mut pending_block = *(PENDING_ADDRESS as *const *mut TextBlock);
        if pending_block.is_null() {
            // The block kept from the messages before, empty.
            pending_block = crate::error_handlers::take_spare_pending();
            if !pending_block.is_null() {
                *(text_heap::find_text_bytes(pending_block) as *mut u64) = 0;
                *(PENDING_ADDRESS as *mut *mut TextBlock) = pending_block;
            }
        }
        let block_size = if pending_block.is_null() {
            0
        } else {
            *(text_heap::find_text_bytes(pending_block).add(8) as *const u64) as usize
        };
        let used_length = if pending_block.is_null() {
            16
        } else {
            *(text_heap::find_text_bytes(pending_block) as *const u64) as usize + 16
        };
        let entry_length = (16 + message_length).next_multiple_of(8);
        if used_length + entry_length > block_size {
            // A larger block, with the entries so far.
            let new_size = (used_length + entry_length).max(block_size * 2).max(PENDING_SIZE as usize);
            let new_block = allocate_uncounted(new_size as u64);
            if new_block.is_null() {
                return;
            }
            let new_bytes = text_heap::find_text_bytes(new_block);
            if pending_block.is_null() {
                *(new_bytes as *mut u64) = 0;
            } else {
                core::ptr::copy_nonoverlapping(
                    text_heap::find_text_bytes(pending_block),
                    new_bytes,
                    used_length,
                );
                release_uncounted(pending_block);
            }
            *(new_bytes.add(8) as *mut u64) = new_size as u64;
            pending_block = new_block;
            *(PENDING_ADDRESS as *mut *mut TextBlock) = pending_block;
        }
        let pending_bytes = text_heap::find_text_bytes(pending_block);
        *(pending_bytes.add(used_length) as *mut i64) = error_level;
        *(pending_bytes.add(used_length + 8) as *mut u64) = message_length as u64;
        core::ptr::copy_nonoverlapping(
            message_bytes.as_ptr(),
            pending_bytes.add(used_length + 16),
            message_length,
        );
        *(pending_bytes as *mut u64) = (used_length - 16 + entry_length) as u64;
    }
}

/// Takes the messages that wait, for code that keeps its own.
#[allow(dead_code)]
#[cold]
pub fn take_pending_messages(mut take_message: impl FnMut(i64, &[u8])) {
    // Safety: the field is null or holds a block `keep_message_bytes`
    // made, with its used length, its size, then the entries, each on 8
    // bytes; it is taken off the field, so let go of once.
    unsafe {
        let pending_block = core::ptr::replace(
            PENDING_ADDRESS as *mut *mut TextBlock,
            core::ptr::null_mut(),
        );
        if pending_block.is_null() {
            return;
        }
        let block_bytes = text_heap::find_text_bytes(pending_block);
        let entries_end = 16 + *(block_bytes as *const u64) as usize;
        let mut entry_offset = 16;
        while entry_offset + 16 <= entries_end {
            let error_level = *(block_bytes.add(entry_offset) as *const i64);
            let message_length = *(block_bytes.add(entry_offset + 8) as *const u64) as usize;
            take_message(
                error_level,
                core::slice::from_raw_parts(block_bytes.add(entry_offset + 16), message_length),
            );
            entry_offset += (16 + message_length).next_multiple_of(8);
        }
        release_uncounted(pending_block);
    }
}

/// The kind byte of a failure PHP may throw.
pub fn find_stop_kind(thrown_class: Option<ThrownClass>) -> u8 {
    match thrown_class {
        Some(thrown_class) => thrown_class as u8,
        None => OWN_LIMIT_KIND,
    }
}

/// The kind byte of a failure of one of PHP's functions.
#[allow(dead_code)]
pub fn find_call_kind(function_failure: crate::value_rules::FunctionFailure<'_>) -> u8 {
    if function_failure.is_fatal() {
        FATAL_KIND
    } else {
        find_stop_kind(function_failure.find_thrown_class())
    }
}

/// Writes a failure's message at MESSAGE_ADDRESS; gives its length. One
/// copy for all the callers: it is only written when something fails.
#[cold]
#[inline(never)]
pub fn write_failure(operation_failure: OperationFailure) -> u64 {
    let stop_kind = if operation_failure.is_fatal() {
        FATAL_KIND
    } else {
        find_stop_kind(operation_failure.find_thrown_class())
    };
    write_stop(stop_kind, |message_writer| {
        operation_failure.write_message(message_writer)
    })
}

/// Adds to the message at MESSAGE_ADDRESS, `message_length` bytes long,
/// a 0 byte and the frame of a call of PHP's function `function_name`
/// with the values in `argument_cells`; gives the new length.
///
/// # Safety
/// The cells have values.
pub unsafe fn append_call_frame(
    message_length: u64,
    function_name: &str,
    argument_cells: *const ValueCell,
    argument_count: u64,
) -> u64 {
    let argument_views = (0..argument_count as usize)
        // Safety: the caller gives `argument_count` cells with values.
        .map(|argument_index| unsafe { view_cell(argument_cells.add(argument_index)) });
    append_frame_views(message_length, function_name, argument_views)
}



/// Keeps the notices an operation gave ([`keep_message`]). The compiled
/// code checks after each routine whether any wait, and prints them with
/// its place. Most operations give none: then it costs one look.
#[inline(always)]
pub fn keep_notices(notice_list: &NoticeList) {
    if notice_list.has_notices() {
        keep_given_notices(notice_list);
    }
}

#[cold]
#[inline(never)]
fn keep_given_notices(notice_list: &NoticeList) {
    for value_notice in notice_list.take_notices() {
        keep_message(value_notice.find_level(), |message_writer| {
            value_notice.write_message(message_writer)
        });
    }
}

/// A block of the string heap for the runtime's own use (a table of
/// names, a call's extra values), which the heap doesn't count as a
/// string; null when there is no memory for it. Freed blocks are used
/// again, so asking for one on each call asks Linux for nothing.
pub fn allocate_uncounted(byte_count: u64) -> *mut TextBlock {
    let heap_state = find_heap_state();
    // Safety: the program's only heap state.
    let uncounted_block = unsafe { text_heap::allocate_block(heap_state, byte_count) };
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
    // Safety: the caller gives a live block of allocate_uncounted, whose
    // length was taken off the count: it is added back before
    // release_text takes it off again.
    unsafe {
        heap_state.live_bytes += u64::from((*uncounted_block).text_length);
        text_heap::release_text(heap_state, uncounted_block);
    }
}
