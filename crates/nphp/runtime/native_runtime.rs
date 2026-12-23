//! The runtime every compiled program carries: routines written in Rust
//! with no standard library, which nphp's build (`build.rs`) compiles
//! and links at [`native_layout::RUNTIME_ADDRESS`], and which nphp copies
//! into every program it compiles. The code nphp writes for a script
//! calls them as C functions (the System V calling convention).
//!
//! Every exported routine is named `nphp_...`; `build.rs` gives nphp
//! their addresses. The runtime keeps no state of its own: what it needs
//! is in the program's memory, at the addresses of [`native_layout`].
//!
//! The routines take values as pointers to 16-byte cells (a payload and
//! a type byte). The code nphp writes checks that a variable has a value
//! before it calls them, and does the common cases (whole numbers)
//! itself; the routines do every case, by the rules of `value_rules.rs`,
//! which interpreter mode follows too. A routine that can fail gives 0,
//! or the length of the message it wrote at `MESSAGE_ADDRESS`.

#![no_std]

#[path = "../src/native_layout.rs"]
#[allow(dead_code)]
mod native_layout;
#[path = "text_heap.rs"]
#[allow(dead_code)]
mod text_heap;
#[path = "../src/value_rules.rs"]
#[allow(dead_code)]
mod value_rules;
#[path = "../src/script_clock.rs"]
#[allow(dead_code)]
mod script_clock;
#[path = "../src/script_memory.rs"]
#[allow(dead_code)]
mod script_memory;
#[path = "../src/php_messages.rs"]
#[allow(dead_code)]
mod php_messages;

#[path = "error_handlers.rs"]
#[allow(dead_code)]
mod error_handlers;
#[path = "value_cells.rs"]
#[allow(dead_code)]
mod value_cells;
#[path = "runtime_support.rs"]
mod runtime_support;
#[path = "site_places.rs"]
#[allow(dead_code)]
mod site_places;
#[path = "stop_reports.rs"]
mod stop_reports;

use native_layout::{
    FALSE_TAG, FLOAT_TAG, INTEGER_TAG, NULL_TAG, SCRATCH_ADDRESS, TEXT_TAG, TRUE_TAG, UNSET_TAG,
};
use text_heap::TextBlock;
use php_messages::{E_WARNING, NoticeList, ValueNotice};
use value_cells::{
    ValueCell, copy_cell, find_heap_state, is_same_view, keep_message, keep_notices, release_value,
    view_cell, view_text_pair, write_failure,
};
use value_rules::{
    ArgumentSpot, ArithmeticOperator, NumberValue, OperationFailure, StepDirection, StepOutcome,
};

/// Two numbers, returned in rax and rdx.
#[repr(C)]
pub struct NumberPair {
    first_number: u64,
    second_number: u64,
}

/// Puts a number in a cell, letting go of what it held.
unsafe fn write_number(target_cell: *mut ValueCell, number_value: NumberValue) {
    // Safety: the caller gives a cell; what it held is let go of first.
    unsafe {
        release_value(target_cell);
        (*target_cell) = match number_value {
            NumberValue::IntegerNumber(integer_value) => ValueCell {
                cell_payload: integer_value as u64,
                cell_tag: u64::from(INTEGER_TAG),
            },
            NumberValue::FloatNumber(float_value) => ValueCell {
                cell_payload: float_value.to_bits(),
                cell_tag: u64::from(FLOAT_TAG),
            },
        };
    }
}


/// Lets go of the value in a cell (a string may be freed) and leaves the
/// cell with no value.
///
/// # Safety
/// `value_cell` is a cell of the program's memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_release_cell(value_cell: *mut ValueCell) {
    // Safety: the code gives one of its cells; once let go of, it is
    // marked unset, so it can't be let go of twice.
    unsafe {
        release_value(value_cell);
        (*value_cell).cell_tag = u64::from(UNSET_TAG);
    }
}

/// `target = source`: a string is shared, and counted once more.
///
/// # Safety
/// Both are cells; the source has a value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_copy_value(target_cell: *mut ValueCell, source_cell: *const ValueCell) {
    // Safety: the code's promise is copy_cell's.
    unsafe { copy_cell(target_cell, source_cell) }
}

/// The numbers of two cells that each hold a whole number, a float or a
/// string of digits only ([`value_rules::read_digit_text`]); `None` for
/// any other value.
///
/// # Safety
/// Both are cells with values; a string's tag says it holds a live block.
#[inline(always)]
unsafe fn read_digit_pair(
    left_cell: *const ValueCell,
    right_cell: *const ValueCell,
) -> Option<(NumberValue, NumberValue)> {
    let read_digit_cell = |value_cell: *const ValueCell| {
        // Safety: as the caller says.
        unsafe {
            match value_cells::read_tag(value_cell) {
                INTEGER_TAG => Some(NumberValue::IntegerNumber((*value_cell).cell_payload as i64)),
                FLOAT_TAG => Some(NumberValue::FloatNumber(f64::from_bits(
                    (*value_cell).cell_payload,
                ))),
                TEXT_TAG => {
                    let text_block = (*value_cell).cell_payload as *mut text_heap::TextBlock;
                    value_rules::read_digit_text(core::slice::from_raw_parts(
                        text_heap::find_text_bytes(text_block),
                        (*text_block).text_length as usize,
                    ))
                    .map(NumberValue::IntegerNumber)
                }
                _ => None,
            }
        }
    };
    Some((read_digit_cell(left_cell)?, read_digit_cell(right_cell)?))
}

/// `target = left <operator> right` (the operator's number, as
/// [`ArithmeticOperator`]): 0 (PHP's warnings for it are kept,
/// [`value_cells::keep_notices`]), or the length of the message of why it fails.
///
/// # Safety
/// All three are cells; left and right have values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_compute_arithmetic(
    operator_number: u64,
    target_cell: *mut ValueCell,
    left_cell: *const ValueCell,
    right_cell: *const ValueCell,
) -> u64 {
    let Some(arithmetic_operator) = ArithmeticOperator::find_operator(operator_number as u8) else {
        return write_failure(crate::script_memory::find_text_failure());
    };
    // A whole number or a string of digits on each side (`'123' + 1`):
    // the digits read here, with no other look at the values.
    // Safety: the code checked that both cells have values.
    if let Some((left_number, right_number)) = unsafe { read_digit_pair(left_cell, right_cell) }
        && let Some(number_value) =
            value_rules::compute_number_pair(arithmetic_operator, left_number, right_number)
    {
        // Safety: as below.
        unsafe { write_number(target_cell, number_value) };
        return 0;
    }
    // Safety: the code checked that both cells have values.
    let (left_view, right_view) = unsafe { (view_cell(left_cell), view_cell(right_cell)) };
    if let Some(number_value) =
        value_rules::compute_plain_numbers(arithmetic_operator, left_view, right_view)
    {
        // Safety: as below.
        unsafe { write_number(target_cell, number_value) };
        return 0;
    }
    if let value_rules::ValueView::TextBytes(left_bytes) = left_view
        && value_rules::is_text_operation(arithmetic_operator, left_view, right_view)
    {
        let right_bytes = match right_view {
            value_rules::ValueView::TextBytes(right_bytes) => right_bytes,
            _ => b"",
        };
        let result_length = value_rules::measure_text_operation(
            arithmetic_operator,
            left_bytes.len(),
            right_bytes.len(),
        );
        // Safety: the block is result_length bytes long; the target is
        // let go of only once the views are used up (it may be a side).
        unsafe {
            let text_block = text_heap::allocate_text(find_heap_state(), result_length as u64);
            if text_block.is_null() {
                return write_failure(crate::script_memory::find_text_failure());
            }
            let result_bytes = core::slice::from_raw_parts_mut(
                text_heap::find_text_bytes(text_block),
                result_length,
            );
            value_rules::combine_text_bytes(
                arithmetic_operator,
                left_bytes,
                right_bytes,
                result_bytes,
            );
            (*text_block).text_length = result_length as u64;
            release_value(target_cell);
            (*target_cell) = ValueCell {
                cell_payload: text_block as u64,
                cell_tag: u64::from(TEXT_TAG),
            };
        }
        return 0;
    }
    let notice_list = NoticeList::default();
    let computed_result = unsafe {
        value_rules::compute_arithmetic(
            arithmetic_operator,
            left_view,
            right_view,
            &notice_list,
        )
    };
    keep_notices(&notice_list);
    match computed_result {
        Ok(number_value) => {
            // Safety: the code gives a cell; the views above are not used
            // any more, so letting go of a string the target held is safe.
            unsafe { write_number(target_cell, number_value) };
            0
        }
        Err(operation_failure) => write_failure(operation_failure),
    }
}

/// `$name++` (direction 0) or `$name--` (1), in place; the value before
/// goes to `old_cell` when it isn't null. 0 (PHP's warnings for it are
/// kept), or the length of the message of why
/// it fails (no memory for a string).
///
/// # Safety
/// `variable_cell` is a cell with a value; `old_cell` a cell (the same
/// one, perhaps) or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_step_value(
    direction_number: u64,
    variable_cell: *mut ValueCell,
    old_cell: *mut ValueCell,
) -> u64 {
    let step_direction = if direction_number == 0 {
        StepDirection::StepUp
    } else {
        StepDirection::StepDown
    };
    let notice_list = NoticeList::default();
    let step_outcome =
        // Safety: the code checked that the variable has a value.
        value_rules::step_value(step_direction, unsafe { view_cell(variable_cell) }, &notice_list);
    keep_notices(&notice_list);
    if core::ptr::eq(old_cell, variable_cell) {
        // `$value = $value++`: the value before is what it ends with.
        return 0;
    }
    // Safety: the cells are the code's. The old value is copied before
    // the variable changes; the view of the variable's string is used
    // before the variable lets go of it, and the new block holds one byte
    // more than that string, as many as increment_text may write.
    unsafe {
        if !old_cell.is_null() {
            nphp_copy_value(old_cell, variable_cell);
        }
        match step_outcome {
            StepOutcome::SteppedNumber(number_value) => write_number(variable_cell, number_value),
            StepOutcome::KeptValue => {}
            StepOutcome::IncrementedText => {
                let value_rules::ValueView::TextBytes(text_bytes) = view_cell(variable_cell) else {
                    return 0;
                };
                let text_block = text_heap::allocate_text(find_heap_state(), text_bytes.len() as u64 + 1);
                if text_block.is_null() {
                    return write_failure(crate::script_memory::find_text_failure());
                }
                let next_bytes = core::slice::from_raw_parts_mut(
                    text_heap::find_text_bytes(text_block),
                    text_bytes.len() + 1,
                );
                let next_length = value_rules::increment_text(text_bytes, next_bytes);
                (*text_block).text_length = next_length as u64;
                release_value(variable_cell);
                (*variable_cell) = ValueCell {
                    cell_payload: text_block as u64,
                    cell_tag: u64::from(TEXT_TAG),
                };
            }
        }
    }
    0
}

/// The text a value prints as: (its address, its length). For a number,
/// the text is written at SCRATCH_ADDRESS. PHP's warning for NAN is
/// kept ([`value_cells::keep_notices`]).
///
/// # Safety
/// `value_cell` is a cell with a value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_view_text(value_cell: *const ValueCell) -> NumberPair {
    // Safety: the scratch room is a fixed field of the program's memory,
    // SCRATCH_SIZE (64) bytes, more than a 32-byte ValueBuffer.
    let value_buffer = unsafe { &mut *(SCRATCH_ADDRESS as *mut value_rules::ValueBuffer) };
    let notice_list = NoticeList::default();
    let text_bytes =
        // Safety: the code checked that the cell has a value.
        value_rules::format_value(unsafe { view_cell(value_cell) }, value_buffer, &notice_list);
    keep_notices(&notice_list);
    // A text with no bytes still needs an address that isn't 0.
    NumberPair {
        first_number: if text_bytes.is_empty() {
            SCRATCH_ADDRESS
        } else {
            text_bytes.as_ptr() as u64
        },
        second_number: text_bytes.len() as u64,
    }
}

/// Puts a string of one byte in a cell: in the one it holds, when nothing
/// else uses it. 0, or the length of the message of why it fails.
///
/// # Safety
/// `target_cell` is a cell of the program's memory.
unsafe fn write_character(target_cell: *mut ValueCell, text_byte: u8) -> u64 {
    // Safety: the tag says whether the cell holds a live block; one used
    // once is this cell's alone. A new block holds the one byte.
    unsafe {
        if value_cells::read_tag(target_cell) == TEXT_TAG {
            let text_block = (*target_cell).cell_payload as *mut text_heap::TextBlock;
            if (*text_block).reference_count == 1 && (*text_block).text_length == 1 {
                *text_heap::find_text_bytes(text_block) = text_byte;
                return 0;
            }
        }
        write_text(target_cell, &[text_byte])
    }
}

/// Puts a new string in a cell. 0, or the length of the message of why it
/// fails.
///
/// # Safety
/// `target_cell` is a cell of the program's memory, and `text_bytes` are
/// not those of the string it holds.
unsafe fn write_text(target_cell: *mut ValueCell, text_bytes: &[u8]) -> u64 {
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

/// `target = null`.
///
/// # Safety
/// `target_cell` is a cell of the program's memory.
unsafe fn write_null(target_cell: *mut ValueCell) {
    // Safety: what the cell held is let go of first.
    unsafe {
        release_value(target_cell);
        (*target_cell) = ValueCell {
            cell_payload: 0,
            cell_tag: u64::from(NULL_TAG),
        };
    }
}

/// Keeps a message of three parts, for the code to print: one routine for
/// all that name something, as each copy of it is in every program.
#[cold]
#[inline(never)]
fn keep_named_message(error_level: i64, start_text: &str, name_bytes: &[u8], end_text: &str) {
    keep_message(error_level, |message_writer| {
        message_writer.write_bytes(start_text.as_bytes())?;
        message_writer.write_bytes(name_bytes)?;
        message_writer.write_bytes(end_text.as_bytes())
    });
}

/// PHP's warning for a key that only starts with a whole number.
#[cold]
fn warn_illegal_key(key_bytes: &[u8]) {
    let (start_text, end_text) = value_rules::ILLEGAL_KEY_PARTS;
    keep_named_message(E_WARNING, start_text, key_bytes, end_text);
}

/// `target = container[key]`: 0 (PHP's warnings for it are kept), or the
/// length of the message of why it fails. `IS_QUIET`: for `??`.
///
/// # Safety
/// All three are cells; the key has a value, and so has the container,
/// unless it is read quietly.
#[inline(always)]
unsafe fn read_any_offset<const IS_QUIET: bool>(
    read_kind: value_rules::OffsetReadKind,
    target_cell: *mut ValueCell,
    container_cell: *const ValueCell,
    key_cell: *const ValueCell,
) -> u64 {
    let container_tag = value_cells::read_tag(container_cell);
    let container_view = if IS_QUIET && container_tag == UNSET_TAG {
        value_rules::ValueView::NullValue
    } else {
        // Safety: the cell has a value.
        unsafe { view_cell(container_cell) }
    };
    let notice_list = NoticeList::default();
    let value_rules::ValueView::TextBytes(text_bytes) = container_view else {
        value_rules::warn_other_container(container_view, IS_QUIET, &notice_list);
        keep_notices(&notice_list);
        // Safety: the view is not used any more.
        unsafe { write_null(target_cell) };
        return 0;
    };
    // Safety: the key has a value.
    let key_view = unsafe { view_cell(key_cell) };
    let text_offset = match value_rules::find_text_offset(key_view, read_kind, &notice_list) {
        Ok(Some(text_offset)) => text_offset,
        Ok(None) => {
            // Safety: the views are not used any more.
            unsafe { write_null(target_cell) };
            return 0;
        }
        Err(operation_failure) => {
            keep_notices(&notice_list);
            return write_failure(operation_failure);
        }
    };
    if let Some(illegal_key) = text_offset.illegal_key {
        warn_illegal_key(illegal_key);
    }
    let found_byte = text_offset
        .find_position(text_bytes.len())
        .and_then(|byte_offset| text_bytes.get(byte_offset))
        .copied();
    if found_byte.is_none() && !IS_QUIET {
        notice_list.add_notice(ValueNotice::UninitializedOffset(text_offset.offset_value));
    }
    keep_notices(&notice_list);
    // Safety: the byte is read, so the string may be let go of now (the
    // target may be the container).
    unsafe {
        match found_byte {
            Some(text_byte) => write_character(target_cell, text_byte),
            None if IS_QUIET => {
                write_null(target_cell);
                0
            }
            None => write_text(target_cell, b""),
        }
    }
}

/// `target = container[key]`: 0 (PHP's warnings for it are kept,
/// [`value_cells::keep_notices`]), or the length of the message of why it fails.
///
/// # Safety
/// All three are cells; the container and the key have values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_read_offset(
    target_cell: *mut ValueCell,
    container_cell: *const ValueCell,
    key_cell: *const ValueCell,
) -> u64 {
    // Nearly always: a character the string has, at a whole number, which
    // counts from the end below 0.
    if value_cells::read_tag(container_cell) == TEXT_TAG
        && value_cells::read_tag(key_cell) == INTEGER_TAG
    {
        // Safety: the tags say what the payloads are; the offset is inside
        // the block, and its byte is read before the target, which may be
        // the container, lets go of its value.
        unsafe {
            let text_block = (*container_cell).cell_payload as *mut TextBlock;
            let text_length = (*text_block).text_length;
            let offset_value = (*key_cell).cell_payload;
            let byte_offset = if (offset_value as i64) < 0 {
                offset_value.wrapping_add(text_length)
            } else {
                offset_value
            };
            if byte_offset < text_length {
                let text_byte = *text_heap::find_text_bytes(text_block).add(byte_offset as usize);
                return write_character(target_cell, text_byte);
            }
        }
    }
    // Safety: the caller's promise.
    unsafe { read_other_offset(target_cell, container_cell, key_cell) }
}

/// [`nphp_read_offset`] for the rest: apart from it, so that a character
/// needs nothing saved.
///
/// # Safety
/// As [`nphp_read_offset`].
#[cold]
#[inline(never)]
unsafe fn read_other_offset(
    target_cell: *mut ValueCell,
    container_cell: *const ValueCell,
    key_cell: *const ValueCell,
) -> u64 {
    // Safety: the caller's promise.
    unsafe { read_any_offset::<false>(value_rules::OffsetReadKind::PlainRead, target_cell, container_cell, key_cell) }
}

/// `target = container[key]` for `??` (`read_kind` is 1), `isset` and
/// `empty` (2): `null`, with no warning, when the container has no such
/// character or no value.
///
/// # Safety
/// All three are cells; the key has a value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_check_offset(
    target_cell: *mut ValueCell,
    container_cell: *const ValueCell,
    key_cell: *const ValueCell,
    read_kind: u64,
) -> u64 {
    let read_kind = if read_kind == value_rules::OffsetReadKind::PresentTest as u64 {
        value_rules::OffsetReadKind::PresentTest
    } else {
        value_rules::OffsetReadKind::FallbackCheck
    };
    // Safety: the caller's promise.
    unsafe { read_any_offset::<true>(read_kind, target_cell, container_cell, key_cell) }
}

/// `unset($container[key])` (the step's number, as
/// [`value_rules::UnsetStep`]): 0, or the length of the message of why it
/// fails.
///
/// # Safety
/// Both are cells with values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_unset_offset(
    step_number: u64,
    container_cell: *const ValueCell,
    key_cell: *const ValueCell,
) -> u64 {
    let notice_list = NoticeList::default();
    // Safety: the caller's promise.
    let (container_view, key_view) = unsafe { (view_cell(container_cell), view_cell(key_cell)) };
    let unset_result = value_rules::check_unset_offset(
        value_rules::UnsetStep::find_step(step_number as u8),
        container_view,
        key_view,
        &notice_list,
    );
    keep_notices(&notice_list);
    unset_result.map_or_else(write_failure, |_| 0)
}

/// `target = (int)source` and the other casts (the cast's number, as
/// [`value_rules::CastKind`]): 0 (PHP's warnings for it are kept), or the
/// length of the message of why it fails.
///
/// # Safety
/// Both are cells; the source has a value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_cast_value(
    target_cell: *mut ValueCell,
    source_cell: *const ValueCell,
    cast_number: u64,
) -> u64 {
    // Safety: the caller's promise.
    let source_view = unsafe { view_cell(source_cell) };
    let cast_kind = value_rules::CastKind::find_cast(cast_number as u8);
    // `(int) '12 pieces'` and `(string) 12`, which say nothing.
    match source_view {
        value_rules::ValueView::TextBytes(text_bytes)
            if cast_kind == value_rules::CastKind::IntegerNumber
                && let Some(whole_number) = value_rules::read_first_digits(text_bytes) =>
        {
            // Safety: the view is not used any more.
            unsafe {
                write_number(target_cell, NumberValue::IntegerNumber(whole_number));
            }
            return 0;
        }
        value_rules::ValueView::IntegerNumber(whole_number)
            if cast_kind == value_rules::CastKind::TextBytes =>
        {
            // Safety: the target's own block, when nothing else uses it.
            if let short_number @ 0..10_000 = whole_number
                && value_cells::read_tag(target_cell) == TEXT_TAG
            {
                let (digit_bytes, digit_count) =
                    value_rules::pack_short_number(short_number as u32);
                unsafe {
                    let text_block = text_heap::reuse_text(
                        find_heap_state(),
                        (*target_cell).cell_payload as *mut TextBlock,
                        digit_count as u64,
                    );
                    if !text_block.is_null() {
                        write_last_digits(text_block, 0, digit_bytes, digit_count);
                        return 0;
                    }
                }
            }
            let mut integer_buffer = [0; 20];
            let number_text = value_rules::format_integer(whole_number, &mut integer_buffer);
            // Safety: the text is in the buffer, not in the target.
            return unsafe {
                write_joined_text(target_cell, &[number_text], number_text.len(), false)
            };
        }
        _ => {}
    }
    // Safety: the caller's promise.
    unsafe { cast_any_value(target_cell, source_cell, cast_kind) }
}

/// [`nphp_cast_value`] for the rest.
///
/// # Safety
/// As [`nphp_cast_value`].
#[inline(never)]
unsafe fn cast_any_value(
    target_cell: *mut ValueCell,
    source_cell: *const ValueCell,
    cast_kind: value_rules::CastKind,
) -> u64 {
    // Safety: the caller's promise.
    let source_view = unsafe { view_cell(source_cell) };
    let notice_list = NoticeList::default();
    let (cell_payload, cell_tag) =
        match value_rules::cast_value(cast_kind, source_view, &notice_list) {
            Some(value_rules::ValueView::IntegerNumber(integer_value)) => {
                (integer_value as u64, INTEGER_TAG)
            }
            Some(value_rules::ValueView::FloatNumber(float_value)) => {
                (float_value.to_bits(), FLOAT_TAG)
            }
            Some(value_rules::ValueView::BooleanValue(boolean_value)) => {
                (0, if boolean_value { TRUE_TAG } else { FALSE_TAG })
            }
            _ => {
                if let value_rules::ValueView::TextBytes(_) = source_view {
                    // Safety: the caller's promise.
                    unsafe { copy_cell(target_cell, source_cell) };
                    return 0;
                }
                let mut value_buffer = value_rules::ValueBuffer::default();
                let value_text =
                    value_rules::format_value(source_view, &mut value_buffer, &notice_list);
                keep_notices(&notice_list);
                // Safety: the text is in the buffer, not in the target.
                return unsafe { write_text(target_cell, value_text) };
            }
        };
    keep_notices(&notice_list);
    // Safety: the view is not used any more.
    unsafe {
        release_value(target_cell);
        (*target_cell) = ValueCell {
            cell_payload,
            cell_tag: u64::from(cell_tag),
        };
    }
    0
}

/// The value of a cell which may be a variable's with no value: `null`
/// then, with PHP's warning. Its name is the one of number `name_index`
/// (0 or 1) at `name_record`: the two names' lengths (4 bytes each), then
/// their bytes.
///
/// # Safety
/// `value_cell` is a cell, and `name_record` the address of such a record.
unsafe fn view_named_cell<'cell>(
    value_cell: *const ValueCell,
    name_record: *const u8,
    name_index: usize,
) -> value_rules::ValueView<'cell> {
    if value_cells::read_tag(value_cell) == UNSET_TAG {
        // Safety: the record is as the caller says.
        let name_bytes = unsafe {
            let length_items = (name_record as *const [u32; 2]).read_unaligned();
            let name_start = if name_index == 0 { 0 } else { length_items[0] as usize };
            core::slice::from_raw_parts(
                name_record.add(8 + name_start),
                length_items[name_index & 1] as usize,
            )
        };
        keep_named_message(E_WARNING, "Undefined variable $", name_bytes, "");
        return value_rules::ValueView::NullValue;
    }
    // Safety: the cell has a value.
    unsafe { view_cell(value_cell) }
}

/// `$text[key] = source`, in the cell `container_cell`; what is written
/// goes to `result_cell`, unless it is null. 0 (PHP's warnings for it are
/// kept), or the length of the message of why it fails. `name_record`: the
/// names of the key's and the source's variables ([`view_named_cell`]).
///
/// # Safety
/// All are cells (the result's may be null), and the record is as above.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_write_offset(
    result_cell: *mut ValueCell,
    container_cell: *mut ValueCell,
    key_cell: *const ValueCell,
    source_cell: *const ValueCell,
    name_record: *const u8,
) -> u64 {
    if value_cells::read_tag(container_cell) != TEXT_TAG {
        // Safety: a cell of the program's memory.
        return unsafe { fail_container(container_cell) };
    }
    // Nearly always: a character the string has, changed where it is.
    if result_cell.is_null()
        && value_cells::read_tag(key_cell) == INTEGER_TAG
        && value_cells::read_tag(source_cell) == TEXT_TAG
    {
        // Safety: the tags say what the payloads are; a block used once is
        // this cell's alone, and the offset is inside it.
        unsafe {
            let text_block = (*container_cell).cell_payload as *mut TextBlock;
            let source_block = (*source_cell).cell_payload as *mut TextBlock;
            let byte_offset = (*key_cell).cell_payload;
            if (*text_block).reference_count == 1
                && byte_offset < (*text_block).text_length
                && (*source_block).text_length == 1
            {
                *text_heap::find_text_bytes(text_block).add(byte_offset as usize) =
                    *text_heap::find_text_bytes(source_block);
                return 0;
            }
        }
    }
    // Safety: the tag says the payload is a live block.
    let (text_length, key_view) = unsafe {
        let text_block = (*container_cell).cell_payload as *mut text_heap::TextBlock;
        (
            (*text_block).text_length as usize,
            view_named_cell(key_cell, name_record, 0),
        )
    };
    let notice_list = NoticeList::default();
    let text_offset = match value_rules::find_text_offset(key_view, value_rules::OffsetReadKind::PlainRead, &notice_list) {
        Ok(Some(text_offset)) => text_offset,
        Ok(None) => return 0,
        Err(operation_failure) => {
            keep_notices(&notice_list);
            return write_failure(operation_failure);
        }
    };
    if let Some(illegal_key) = text_offset.illegal_key {
        warn_illegal_key(illegal_key);
    }
    let Some(byte_offset) = text_offset.find_position(text_length) else {
        notice_list.add_notice(ValueNotice::IllegalOffset(text_offset.offset_value));
        keep_notices(&notice_list);
        if !result_cell.is_null() {
            // Safety: a cell; the key's view is not used any more.
            unsafe { write_null(result_cell) };
        }
        return 0;
    };
    // The key's warnings come before the value's.
    keep_notices(&notice_list);
    // Safety: the caller's promise.
    let source_view = unsafe { view_named_cell(source_cell, name_record, 1) };
    let mut source_buffer = value_rules::ValueBuffer::default();
    let source_text =
        value_rules::format_value(source_view, &mut source_buffer, &notice_list);
    if source_text.len() > 1 {
        notice_list.add_notice(ValueNotice::FirstByteOnly);
    }
    let source_byte = source_text.first().copied();
    keep_notices(&notice_list);
    let Some(text_byte) = source_byte else {
        return write_failure(OperationFailure::EmptyOffsetText);
    };
    // Safety: the views are not used any more: the source's byte and the
    // key's number are read.
    unsafe {
        let text_block = own_text(container_cell, byte_offset as u64 + 1);
        if text_block.is_null() {
            return write_failure(crate::script_memory::find_text_failure());
        }
        *text_heap::find_text_bytes(text_block).add(byte_offset) = text_byte;
        if result_cell.is_null() {
            0
        } else {
            write_character(result_cell, text_byte)
        }
    }
}

/// The string of a cell, made the cell's alone (a copy, when other places
/// use it) and at least `needed_length` bytes long, with spaces after its
/// own; null, with the string as it was, when there is no memory.
///
/// # Safety
/// The cell holds a string.
unsafe fn own_text(value_cell: *mut ValueCell, needed_length: u64) -> *mut text_heap::TextBlock {
    // Safety: the cell's block is live; a grown or new block holds the
    // larger of the two lengths, so every byte written is inside it.
    unsafe {
        let text_block = (*value_cell).cell_payload as *mut text_heap::TextBlock;
        let text_length = (*text_block).text_length;
        let is_alone = (*text_block).reference_count == 1;
        if is_alone && needed_length <= text_length {
            return text_block;
        }
        let mut owned_block = core::ptr::null_mut();
        if is_alone {
            owned_block = text_heap::grow_text(find_heap_state(), text_block, needed_length);
        }
        if owned_block.is_null() {
            owned_block =
                text_heap::allocate_text(find_heap_state(), text_length.max(needed_length));
            if owned_block.is_null() {
                return owned_block;
            }
            core::ptr::copy_nonoverlapping(
                text_heap::find_text_bytes(text_block),
                text_heap::find_text_bytes(owned_block),
                text_length as usize,
            );
            release_value(value_cell);
        }
        if needed_length > text_length {
            core::ptr::write_bytes(
                text_heap::find_text_bytes(owned_block).add(text_length as usize),
                b' ',
                (needed_length - text_length) as usize,
            );
        }
        (*value_cell).cell_payload = owned_block as u64;
        owned_block
    }
}

/// Why writing to an offset of a cell with no string fails.
///
/// # Safety
/// `container_cell` is a cell of the program's memory.
unsafe fn fail_container(container_cell: *const ValueCell) -> u64 {
    let container_view = (value_cells::read_tag(container_cell) != UNSET_TAG)
        // Safety: the cell has a value.
        .then(|| unsafe { view_cell(container_cell) });
    write_failure(value_rules::find_container_failure(container_view))
}

/// What PHP refuses to do to a string's character (the refusal's number,
/// as [`value_rules::OffsetRefusal`]): the length of the message.
/// `name_record`: as [`nphp_write_offset`]'s.
///
/// # Safety
/// The container and the key are cells; the record is as above.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_refuse_offset(
    refusal_number: u64,
    container_cell: *const ValueCell,
    key_cell: *const ValueCell,
    _source_cell: *const ValueCell,
    name_record: *const u8,
) -> u64 {
    if value_cells::read_tag(container_cell) != TEXT_TAG {
        // Safety: a cell of the program's memory.
        return unsafe { fail_container(container_cell) };
    }
    let notice_list = NoticeList::default();
    // Safety: the caller's promise.
    let key_view = unsafe { view_named_cell(key_cell, name_record, 0) };
    let found_offset = value_rules::find_text_offset(key_view, value_rules::OffsetReadKind::PlainRead, &notice_list);
    keep_notices(&notice_list);
    match found_offset {
        Ok(text_offset) => {
            if let Some(illegal_key) = text_offset.and_then(|text_offset| text_offset.illegal_key) {
                warn_illegal_key(illegal_key);
            }
            write_failure(OperationFailure::RefusedOffset(
                value_rules::OffsetRefusal::find_refusal(refusal_number as u8),
            ))
        }
        Err(operation_failure) => write_failure(operation_failure),
    }
}

/// Keeps a warning or a deprecation of how a file is written, for the code
/// to print.
///
/// # Safety
/// `message_bytes` is the address of `message_length` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_give_notice(
    error_level: u64,
    message_bytes: *const u8,
    message_length: u64,
) {
    // Safety: the caller's promise.
    let message_bytes =
        unsafe { core::slice::from_raw_parts(message_bytes, message_length as usize) };
    keep_named_message(error_level as i64, "", message_bytes, "");
}

/// `target = left . right`: 0 (PHP's warnings for it are kept,
/// [`value_cells::keep_notices`]), or the length of the message of why it fails.
///
/// # Safety
/// All three are cells; left and right have values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_join_values(
    target_cell: *mut ValueCell,
    left_cell: *const ValueCell,
    right_cell: *const ValueCell,
) -> u64 {
    // Safety: the code checked that both cells have values.
    if unsafe { join_short_number(target_cell, left_cell, right_cell) } {
        return 0;
    }
    // Safety: as above.
    unsafe { join_any_values(target_cell, left_cell, right_cell) }
}

/// `target = <string> . <number below 10,000>` or the other way round,
/// written over the string the target holds as [`nphp_join_number`] does:
/// `false`, with nothing done, for any other join.
///
/// # Safety
/// All three are cells; left and right have values.
#[inline(always)]
unsafe fn join_short_number(
    target_cell: *mut ValueCell,
    left_cell: *const ValueCell,
    right_cell: *const ValueCell,
) -> bool {
    let (left_tag, right_tag) = (value_cells::read_tag(left_cell), value_cells::read_tag(right_cell));
    let is_number_last = right_tag == INTEGER_TAG;
    let (text_cell, number_cell) = if is_number_last {
        (left_cell, right_cell)
    } else {
        (right_cell, left_cell)
    };
    if !matches!((left_tag, right_tag), (TEXT_TAG, INTEGER_TAG) | (INTEGER_TAG, TEXT_TAG))
        || value_cells::read_tag(target_cell) != TEXT_TAG
        || core::ptr::eq(target_cell, text_cell)
    {
        return false;
    }
    // Safety: the tags say what the payloads are. The target's block is
    // used once, so the joined string's is another.
    unsafe {
        let short_number = (*number_cell).cell_payload;
        if short_number >= 10_000 {
            return false;
        }
        let part_block = (*text_cell).cell_payload as *mut TextBlock;
        let part_length = (*part_block).text_length;
        let (digit_bytes, digit_count) = value_rules::pack_short_number(short_number as u32);
        let text_block = text_heap::reuse_text(
            find_heap_state(),
            (*target_cell).cell_payload as *mut TextBlock,
            part_length + digit_count as u64,
        );
        if text_block.is_null() {
            return false;
        }
        // The digits first where they come first: what is past them is
        // written over.
        let part_offset = if is_number_last {
            write_last_digits(text_block, part_length as usize, digit_bytes, digit_count);
            0
        } else {
            write_last_digits(text_block, 0, digit_bytes, digit_count);
            digit_count
        };
        runtime_support::copy_text_part(
            text_heap::find_text_bytes(text_block).add(part_offset),
            text_heap::find_text_bytes(part_block),
            part_length as usize,
        );
    }
    true
}

/// The digits of a short number after the first `left_length` bytes of a
/// block: the bytes of 0 after them, inside the block, are nobody's.
///
/// # Safety
/// The block has room for the digits.
#[inline(always)]
unsafe fn write_last_digits(
    text_block: *mut TextBlock,
    left_length: usize,
    digit_bytes: [u8; 4],
    digit_count: usize,
) {
    // Safety: four bytes when the block has them, else the digits alone.
    unsafe {
        let last_bytes = text_heap::find_text_bytes(text_block).add(left_length);
        if text_heap::TEXT_HEADER_SIZE as usize + left_length + 4
            <= (*text_block).block_size as usize
        {
            last_bytes.cast::<[u8; 4]>().write_unaligned(digit_bytes);
        } else {
            runtime_support::copy_text_part(last_bytes, digit_bytes.as_ptr(), digit_count);
        }
    }
}

/// [`nphp_join_values`] for the rest.
///
/// # Safety
/// As [`nphp_join_values`].
#[inline(never)]
unsafe fn join_any_values(
    target_cell: *mut ValueCell,
    left_cell: *const ValueCell,
    right_cell: *const ValueCell,
) -> u64 {
    // A number's text in each half of the scratch room.
    // Safety: the two 32-byte halves of the 64-byte scratch room, which
    // don't overlap.
    let (left_buffer, right_buffer) = unsafe {
        (
            &mut *(SCRATCH_ADDRESS as *mut value_rules::ValueBuffer),
            &mut *((SCRATCH_ADDRESS + 32) as *mut value_rules::ValueBuffer),
        )
    };
    let notice_list = NoticeList::default();
    // Safety: the code checked that both cells have values.
    let left_text = unsafe { format_join_part(left_cell, left_buffer, &notice_list) };
    // Safety: as above.
    let right_text = unsafe { format_join_part(right_cell, right_buffer, &notice_list) };
    keep_notices(&notice_list);
    let joined_length = left_text.len() + right_text.len();
    // `$a .= ...` on a string nothing else uses: the string grows where it
    // is. (`$a .= $a` reads the string it would move.)
    if core::ptr::eq(target_cell, left_cell)
        && !core::ptr::eq(target_cell, right_cell)
        && value_cells::read_tag(left_cell) == TEXT_TAG
    {
        // Safety: the tag says the cell holds a live block; used once, it
        // is this cell's alone, so the right side's bytes are not in it.
        unsafe {
            let left_length = left_text.len();
            let text_block = (*target_cell).cell_payload as *mut text_heap::TextBlock;
            if (*text_block).reference_count == 1 {
                let grown_block =
                    text_heap::grow_text(find_heap_state(), text_block, joined_length as u64);
                if !grown_block.is_null() {
                    core::ptr::copy_nonoverlapping(
                        right_text.as_ptr(),
                        text_heap::find_text_bytes(grown_block).add(left_length),
                        right_text.len(),
                    );
                    (*target_cell).cell_payload = grown_block as u64;
                    return 0;
                }
            }
        }
    }
    // `"$name"` shares the string it is.
    if left_text.is_empty() && value_cells::read_tag(right_cell) == TEXT_TAG {
        // Safety: both are cells, and the right one has a value.
        unsafe { copy_cell(target_cell, right_cell) };
        return 0;
    }
    let is_target_read =
        core::ptr::eq(target_cell, left_cell) || core::ptr::eq(target_cell, right_cell);
    // Safety: the target is a cell, and the texts are of other cells unless
    // `is_target_read`.
    unsafe { write_joined_text(target_cell, &[left_text, right_text], joined_length, is_target_read) }
}

/// `target = '<text>' . <number>`, written over the string the target
/// holds when nothing else uses it and its block is the size a new one
/// would be (since improvement 14.4; one digit alone in 15.2): 0. 1, with
/// nothing done, otherwise: the join runs as written.
///
/// # Safety
/// `target_cell` is a cell; `left_part` is the left text's length (8
/// bytes) then its bytes, in constant data, never the target's string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_join_number(
    target_cell: *mut ValueCell,
    left_part: *const u64,
    right_number: i64,
) -> u64 {
    if value_cells::read_tag(target_cell) != TEXT_TAG {
        return 1;
    }
    // Safety: the tag says the payload is a live block; the left part is
    // constant data, never in it.
    unsafe {
        let text_block = (*target_cell).cell_payload as *mut TextBlock;
        if (*text_block).reference_count != 1 {
            return 1;
        }
        // One digit in place of another, as names made in a loop often
        // end with: nothing but the bytes changes.
        let left_length = *left_part;
        if right_number as u64 <= 9 && (*text_block).text_length == left_length + 1 {
            let joined_bytes = text_heap::find_text_bytes(text_block);
            runtime_support::copy_text_part(
                joined_bytes,
                left_part.add(1) as *const u8,
                left_length as usize,
            );
            *joined_bytes.add(left_length as usize) = b'0' + right_number as u8;
            return 0;
        }
        let left_length = left_length as usize;
        // Up to four digits: the bytes after the last one, 0 and inside
        // the block's own room, are nobody's.
        if (right_number as u64) < 10_000 {
            let (digit_bytes, digit_count) = value_rules::pack_short_number(right_number as u32);
            let text_block = text_heap::reuse_text(
                find_heap_state(),
                text_block,
                (left_length + digit_count) as u64,
            );
            if text_block.is_null() {
                return 1;
            }
            let joined_bytes = text_heap::find_text_bytes(text_block);
            runtime_support::copy_text_part(
                joined_bytes,
                left_part.add(1) as *const u8,
                left_length,
            );
            write_last_digits(text_block, left_length, digit_bytes, digit_count);
            return 0;
        }
        let mut integer_buffer = [0; 20];
        let number_bytes = value_rules::format_integer(right_number, &mut integer_buffer);
        let text_block = text_heap::reuse_text(
            find_heap_state(),
            text_block,
            (left_length + number_bytes.len()) as u64,
        );
        if text_block.is_null() {
            return 1;
        }
        let joined_bytes = text_heap::find_text_bytes(text_block);
        runtime_support::copy_text_part(joined_bytes, left_part.add(1) as *const u8, left_length);
        runtime_support::copy_text_part(
            joined_bytes.add(left_length),
            number_bytes.as_ptr(),
            number_bytes.len(),
        );
    }
    0
}

/// A part of a join as text: a string's bytes and a whole number's digits
/// at once, any other value as [`value_rules::format_value`] gives it.
///
/// # Safety
/// `value_cell` is a cell with a value.
#[inline(always)]
unsafe fn format_join_part<'cell>(
    value_cell: *const ValueCell,
    value_buffer: &'cell mut value_rules::ValueBuffer,
    notice_list: &NoticeList,
) -> &'cell [u8] {
    // Safety: the caller gives a cell; a string's tag says it holds a
    // live block.
    unsafe {
        match value_cells::read_tag(value_cell) {
            TEXT_TAG => {
                let text_block = (*value_cell).cell_payload as *mut text_heap::TextBlock;
                core::slice::from_raw_parts(
                    text_heap::find_text_bytes(text_block),
                    (*text_block).text_length as usize,
                )
            }
            INTEGER_TAG => {
                let integer_buffer = (value_buffer as *mut value_rules::ValueBuffer)
                    .cast::<value_rules::IntegerBuffer>();
                value_rules::format_integer((*value_cell).cell_payload as i64, &mut *integer_buffer)
            }
            _ => value_rules::format_value(view_cell(value_cell), value_buffer, notice_list),
        }
    }
}

/// Puts the string of all `text_items`, `joined_length` bytes, in a cell:
/// in the block of the string it holds, when nothing else uses it, no part
/// is in it (`is_target_read`) and it is the size a new one would be. 0,
/// or the length of the message of why it fails.
///
/// # Safety
/// `target_cell` is a cell; the parts are in its string only when
/// `is_target_read`.
#[inline(always)]
unsafe fn write_joined_text(
    target_cell: *mut ValueCell,
    text_items: &[&[u8]],
    joined_length: usize,
    is_target_read: bool,
) -> u64 {
    let heap_state = find_heap_state();
    // Safety: the tag says whether the payload is a live block. Two or more
    // strings of at most 1 GiB each can't overflow the sum, and the heap
    // refuses past 1 GiB. All parts are copied before the target, which may
    // be one of them, lets go of its value.
    unsafe {
        let mut text_block = core::ptr::null_mut();
        if !is_target_read && value_cells::read_tag(target_cell) == TEXT_TAG {
            text_block = text_heap::reuse_text(
                heap_state,
                (*target_cell).cell_payload as *mut TextBlock,
                joined_length as u64,
            );
        }
        let is_reused = !text_block.is_null();
        if !is_reused {
            text_block = text_heap::allocate_text(heap_state, joined_length as u64);
            if text_block.is_null() {
                return write_failure(crate::script_memory::find_text_failure());
            }
        }
        let mut joined_bytes = text_heap::find_text_bytes(text_block);
        for text_bytes in text_items {
            runtime_support::copy_text_part(joined_bytes, text_bytes.as_ptr(), text_bytes.len());
            joined_bytes = joined_bytes.add(text_bytes.len());
        }
        if !is_reused {
            release_value(target_cell);
            (*target_cell) = ValueCell {
                cell_payload: text_block as u64,
                cell_tag: u64::from(TEXT_TAG),
            };
        }
    }
    0
}

/// One part of a string with variables in it, as the compiler writes it
/// (`add_parts_record`).
#[repr(C)]
pub struct JoinedPart {
    /// The address of its bytes; or, of a slot, its place after slot 0 in
    /// the low half and where the variable's name is in the record in the
    /// high half.
    part_place: u64,
    /// The length of the bytes, or of the name.
    text_length: u32,
    is_slot: u32,
}

/// How many parts [`nphp_join_parts`] joins at most (as the compiler's).
const JOINED_PART_COUNT: usize = 8;

/// The longest joined text [`gather_parts`] makes.
const GATHERED_TEXT_SIZE: usize = 256;

/// Where [`gather_parts`] makes it: each part has room for 32 bytes more
/// than the text, as [`runtime_support::copy_next_part`] writes them.
type GatheredText = core::mem::MaybeUninit<[u8; GATHERED_TEXT_SIZE + 32]>;

/// Writes a number below 10,000 in decimal, with no branch on how many
/// digits it has: that many.
///
/// # Safety
/// Four bytes at `target_bytes` are the caller's.
#[inline(always)]
unsafe fn write_short_number(target_bytes: *mut u8, short_number: u64) -> usize {
    let (digit_bytes, digit_count) = value_rules::pack_short_number(short_number as u32);
    // Safety: the caller's four bytes.
    unsafe { target_bytes.cast::<[u8; 4]>().write_unaligned(digit_bytes) };
    digit_count
}

/// A part of [`gather_parts`] that is no string and no short number: the
/// length of its text, or `None`, as there.
///
/// # Safety
/// `value_cell` is a cell, and `gathered_bytes` has room for the longest
/// text and 32 bytes more.
#[inline(never)]
unsafe fn gather_other_part(
    value_cell: *const ValueCell,
    gathered_bytes: *mut u8,
    gathered_length: usize,
) -> Option<usize> {
    let mut number_buffer = value_rules::ValueBuffer::default();
    // Safety: a cell.
    let cell_payload = unsafe { (*value_cell).cell_payload };
    let number_bytes: &[u8] = match value_cells::read_tag(value_cell) {
        INTEGER_TAG => {
            let (integer_buffer, _) = number_buffer.split_first_chunk_mut::<20>()?;
            value_rules::format_integer(cell_payload as i64, integer_buffer)
        }
        FLOAT_TAG => {
            value_rules::format_float(f64::from_bits(cell_payload), &mut number_buffer).ok()?
        }
        TRUE_TAG => b"1",
        FALSE_TAG | NULL_TAG => b"",
        _ => return None,
    };
    if number_bytes.len() > GATHERED_TEXT_SIZE - gathered_length {
        return None;
    }
    // Safety: it fits.
    unsafe {
        runtime_support::copy_text_part(
            gathered_bytes.add(gathered_length),
            number_bytes.as_ptr(),
            number_bytes.len(),
        );
    }
    Some(number_bytes.len())
}

/// All parts one after the other in `gathered_text`, in one pass: their
/// length together. `None` when a part has something PHP says about it
/// (a variable not set, NAN, an array), or when they are longer than
/// [`GATHERED_TEXT_SIZE`]: nothing but `gathered_text` was changed, and
/// the caller goes its long way.
///
/// # Safety
/// `first_slot` is the frame's first, and the parts are a record's, as
/// [`nphp_join_parts`] reads it.
#[inline(always)]
unsafe fn gather_parts(
    first_slot: *const ValueCell,
    joined_parts: &[JoinedPart],
    gathered_text: &mut GatheredText,
) -> Option<usize> {
    let gathered_bytes = gathered_text.as_mut_ptr().cast::<u8>();
    let mut gathered_length = 0;
    for joined_part in joined_parts {
        // Safety: a part is so many bytes in the constant data, or the
        // place of a slot of this frame, where a string's tag says it
        // holds a live block. The text and the part fit, checked before
        // each copy, with 32 bytes after them.
        unsafe {
            let (part_bytes, part_length) = if joined_part.is_slot == 0 {
                let part_bytes = joined_part.part_place as *const u8;
                let part_length = joined_part.text_length as usize;
                // Most are short: 16 bytes can be read, as the record is
                // after its parts' bytes in the constant data.
                if part_length <= 16 && gathered_length <= GATHERED_TEXT_SIZE - 16 {
                    gathered_bytes
                        .add(gathered_length)
                        .cast::<[u8; 16]>()
                        .write_unaligned(part_bytes.cast::<[u8; 16]>().read_unaligned());
                    gathered_length += part_length;
                    continue;
                }
                (part_bytes, part_length)
            } else {
                let value_cell =
                    first_slot.byte_add((joined_part.part_place & 0xFFFF_FFFF) as usize);
                let cell_payload = (*value_cell).cell_payload;
                let cell_tag = value_cells::read_tag(value_cell);
                if cell_tag == TEXT_TAG {
                    let text_block = cell_payload as *mut TextBlock;
                    (
                        text_heap::find_text_bytes(text_block).cast_const(),
                        (*text_block).text_length as usize,
                    )
                } else if cell_tag == INTEGER_TAG
                    && cell_payload < 10_000
                    && gathered_length <= GATHERED_TEXT_SIZE - 4
                {
                    gathered_length +=
                        write_short_number(gathered_bytes.add(gathered_length), cell_payload);
                    continue;
                } else {
                    gathered_length +=
                        gather_other_part(value_cell, gathered_bytes, gathered_length)?;
                    continue;
                }
            };
            if part_length > GATHERED_TEXT_SIZE - gathered_length {
                return None;
            }
            runtime_support::copy_next_part(
                gathered_bytes.add(gathered_length),
                part_bytes,
                part_length,
            );
            gathered_length += part_length;
        }
    }
    Some(gathered_length)
}

/// `target = <all parts>`: 0 (PHP's warnings for it are kept, each part's
/// in its turn), or the length of the message of why it fails.
/// `part_record`: the number of parts, as 8 bytes, the [`JoinedPart`]s,
/// the names of their variables.
///
/// # Safety
/// `target_cell` is a cell, `first_slot` the frame's first, and the record
/// is as above.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_join_parts(
    target_cell: *mut ValueCell,
    first_slot: *const ValueCell,
    part_record: *const u8,
) -> u64 {
    // Safety: the record is as the caller says.
    let joined_parts = unsafe {
        core::slice::from_raw_parts(
            part_record.add(8) as *const JoinedPart,
            (*(part_record as *const u64) as usize).min(JOINED_PART_COUNT),
        )
    };
    let mut gathered_text = GatheredText::uninit();
    // Safety: the caller's frame and record; so many bytes were written.
    // The text is apart from the target, whatever parts it was made of.
    unsafe {
        if let Some(gathered_length) = gather_parts(first_slot, joined_parts, &mut gathered_text) {
            let gathered_bytes = core::slice::from_raw_parts(
                gathered_text.as_ptr().cast::<u8>(),
                gathered_length,
            );
            return write_joined_text(target_cell, &[gathered_bytes], gathered_length, false);
        }
        join_long_parts(target_cell, first_slot, part_record, joined_parts)
    }
}

/// [`nphp_join_parts`] for a text [`gather_parts`] doesn't make.
///
/// # Safety
/// As [`nphp_join_parts`]; `joined_parts` are the record's.
#[cold]
#[inline(never)]
unsafe fn join_long_parts(
    target_cell: *mut ValueCell,
    first_slot: *const ValueCell,
    part_record: *const u8,
    joined_parts: &[JoinedPart],
) -> u64 {
    let mut number_buffers =
        [const { core::mem::MaybeUninit::<value_rules::ValueBuffer>::uninit() }; JOINED_PART_COUNT];
    let mut text_items: [&[u8]; JOINED_PART_COUNT] = [b""; JOINED_PART_COUNT];
    let mut joined_length = 0;
    let mut is_target_read = false;
    for ((joined_part, text_item), number_buffer) in
        joined_parts.iter().zip(&mut text_items).zip(&mut number_buffers)
    {
        if joined_part.is_slot == 0 {
            // Safety: the address of so many bytes in the constant data.
            *text_item = unsafe {
                core::slice::from_raw_parts(
                    joined_part.part_place as *const u8,
                    joined_part.text_length as usize,
                )
            };
        } else {
            // Safety: the place of a slot of this frame.
            let value_cell = unsafe {
                first_slot.byte_add((joined_part.part_place & 0xFFFF_FFFF) as usize)
            };
            if value_cells::read_tag(value_cell) == UNSET_TAG {
                // Safety: the record has the name there.
                let name_bytes = unsafe {
                    core::slice::from_raw_parts(
                        part_record.add((joined_part.part_place >> 32) as usize),
                        joined_part.text_length as usize,
                    )
                };
                keep_named_message(E_WARNING, "Undefined variable $", name_bytes, "");
                continue;
            }
            is_target_read |= core::ptr::eq(value_cell, target_cell);
            // Safety: the cell has a value; a string's tag says it holds a
            // live block. Strings and numbers at once, any other value with
            // what PHP says about it.
            *text_item = match unsafe { view_cell(value_cell) } {
                value_rules::ValueView::TextBytes(text_bytes) => text_bytes,
                value_rules::ValueView::IntegerNumber(integer_value) => {
                    let integer_buffer = (number_buffer.write([0; 32])
                        as *mut value_rules::ValueBuffer)
                        .cast::<value_rules::IntegerBuffer>();
                    // Safety: the first 20 of the 32 bytes just written.
                    value_rules::format_integer(integer_value, unsafe { &mut *integer_buffer })
                }
                value_rules::ValueView::FloatNumber(float_value) if !float_value.is_nan() => {
                    value_rules::format_float(float_value, number_buffer.write([0; 32]))
                        .unwrap_or(b"")
                }
                value_view => {
                    let notice_list = NoticeList::default();
                    let text_bytes = value_rules::format_value(
                        value_view,
                        number_buffer.write([0; 32]),
                        &notice_list,
                    );
                    keep_notices(&notice_list);
                    text_bytes
                }
            };
        }
        joined_length += text_item.len();
    }
    // Safety: the target is a cell, which no part is in unless
    // `is_target_read`.
    unsafe {
        write_joined_text(
            target_cell,
            &text_items[..joined_parts.len()],
            joined_length,
            is_target_read,
        )
    }
}

/// What [`nphp_compare_parts`] gives when it can't tell with no join:
/// the code joins and compares as written.
const NOT_COMPARED: u64 = 2;

/// `<other> <operator> <all parts>` for `==`, `!=`, `===` and `!==`
/// (the operator's number, as [`value_rules::ComparisonOperator`]),
/// without the joined string: 1 when true, 0 when not. `part_record` is
/// [`nphp_join_parts`]'s. [`NOT_COMPARED`] when `other_cell` is not a
/// string, when `==` or `!=` might compare it as a number (it may start
/// a number), or when a part is not a string, a whole number, a float
/// that is not NAN, `true`, `false` or `null`: those join and compare as
/// written, with PHP's warnings.
///
/// # Safety
/// `other_cell` is a cell, `first_slot` the frame's first, and the record
/// is as [`nphp_join_parts`] reads it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_compare_parts(
    other_cell: *const ValueCell,
    first_slot: *const ValueCell,
    part_record: *const u8,
    operator_number: u64,
) -> u64 {
    let is_negated = match value_rules::ComparisonOperator::find_operator(operator_number as u8) {
        Some(
            value_rules::ComparisonOperator::IsEqual | value_rules::ComparisonOperator::IsIdentical,
        ) => false,
        Some(
            value_rules::ComparisonOperator::NotEqual
            | value_rules::ComparisonOperator::NotIdentical,
        ) => true,
        _ => return NOT_COMPARED,
    };
    if value_cells::read_tag(other_cell) != TEXT_TAG {
        return NOT_COMPARED;
    }
    // Safety: the tag says the cell holds a live block.
    let other_bytes = unsafe {
        let text_block = (*other_cell).cell_payload as *mut text_heap::TextBlock;
        core::slice::from_raw_parts(
            text_heap::find_text_bytes(text_block),
            (*text_block).text_length as usize,
        )
    };
    // Two strings that are numbers compare as numbers with `==`; one that
    // can't start a number compares byte by byte with any string.
    let is_loose = operator_number as u8 == value_rules::ComparisonOperator::IsEqual as u8
        || operator_number as u8 == value_rules::ComparisonOperator::NotEqual as u8;
    if is_loose
        && other_bytes.first().is_some_and(|&first_byte| {
            first_byte.is_ascii_digit()
                || matches!(first_byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C | b'+' | b'-' | b'.')
        })
    {
        return NOT_COMPARED;
    }
    // Safety: the record is as the caller says.
    let joined_parts = unsafe {
        core::slice::from_raw_parts(
            part_record.add(8) as *const JoinedPart,
            (*(part_record as *const u64) as usize).min(JOINED_PART_COUNT),
        )
    };
    let mut gathered_text = GatheredText::uninit();
    // Safety: the caller's frame and record; so many bytes were written.
    unsafe {
        if let Some(gathered_length) = gather_parts(first_slot, joined_parts, &mut gathered_text) {
            let is_same = gathered_length == other_bytes.len()
                && runtime_support::is_same_text(
                    other_bytes.as_ptr(),
                    gathered_text.as_ptr().cast(),
                    gathered_length,
                );
            return u64::from(is_same != is_negated);
        }
        compare_long_parts(other_bytes, first_slot, joined_parts, is_negated)
    }
}

/// [`nphp_compare_parts`] for a text [`gather_parts`] doesn't make.
///
/// # Safety
/// As [`nphp_compare_parts`]; `joined_parts` are the record's.
#[cold]
#[inline(never)]
unsafe fn compare_long_parts(
    other_bytes: &[u8],
    first_slot: *const ValueCell,
    joined_parts: &[JoinedPart],
    is_negated: bool,
) -> u64 {
    let mut number_buffer = value_rules::ValueBuffer::default();
    let mut compared_length = 0;
    let mut is_same = true;
    for joined_part in joined_parts {
        let part_bytes: &[u8] = if joined_part.is_slot == 0 {
            // Safety: the address of so many bytes in the constant data.
            unsafe {
                core::slice::from_raw_parts(
                    joined_part.part_place as *const u8,
                    joined_part.text_length as usize,
                )
            }
        } else {
            // Safety: the place of a slot of this frame; a string's tag
            // says it holds a live block.
            unsafe {
                let value_cell =
                    first_slot.byte_add((joined_part.part_place & 0xFFFF_FFFF) as usize);
                match value_cells::read_tag(value_cell) {
                    TEXT_TAG => {
                        let text_block = (*value_cell).cell_payload as *mut text_heap::TextBlock;
                        core::slice::from_raw_parts(
                            text_heap::find_text_bytes(text_block),
                            (*text_block).text_length as usize,
                        )
                    }
                    INTEGER_TAG => {
                        let integer_buffer = (&mut number_buffer as *mut value_rules::ValueBuffer)
                            .cast::<value_rules::IntegerBuffer>();
                        value_rules::format_integer(
                            (*value_cell).cell_payload as i64,
                            &mut *integer_buffer,
                        )
                    }
                    FLOAT_TAG => match value_rules::format_float(
                        f64::from_bits((*value_cell).cell_payload),
                        &mut number_buffer,
                    ) {
                        Ok(float_text) => float_text,
                        Err(()) => return NOT_COMPARED,
                    },
                    TRUE_TAG => b"1",
                    FALSE_TAG | NULL_TAG => b"",
                    _ => return NOT_COMPARED,
                }
            }
        };
        // After a difference, the parts are only looked at for what PHP
        // would say about them.
        if is_same {
            let end_length = compared_length + part_bytes.len();
            is_same = other_bytes
                .get(compared_length..end_length)
                .is_some_and(|other_part| {
                    // Safety: both have `part_bytes.len()` bytes.
                    unsafe {
                        runtime_support::is_same_text(
                            other_part.as_ptr(),
                            part_bytes.as_ptr(),
                            part_bytes.len(),
                        )
                    }
                });
            compared_length = end_length;
        }
    }
    u64::from((is_same && compared_length == other_bytes.len()) != is_negated)
}

/// PHP's comparison of two values: below 0 when left < right, 0 when
/// equal, above 0 otherwise (also with NAN).
///
/// # Safety
/// Both are cells with values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_compare_values(left_cell: *const ValueCell, right_cell: *const ValueCell) -> i64 {
    // Two floats, or a whole number and a float: as PHP's
    // `ZEND_THREEWAY_COMPARE`, 1 when either is NAN.
    // Safety: the code checked that both cells have values.
    if let Some((left_float, right_float, _)) = unsafe { read_float_pair(left_cell, right_cell) } {
        return if left_float == right_float {
            0
        } else if left_float < right_float {
            -1
        } else {
            1
        };
    }
    // Safety: the code checked that both cells have values.
    i64::from(unsafe { value_rules::compare_loosely(view_cell(left_cell), view_cell(right_cell)) })
}

/// `left <operator> right` (the operator's number, as
/// [`value_rules::ComparisonOperator`]): 1 when true, 0 when not.
///
/// # Safety
/// Both are cells with values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_compare_with(
    operator_number: u64,
    left_cell: *const ValueCell,
    right_cell: *const ValueCell,
) -> u64 {
    let Some(comparison_operator) =
        value_rules::ComparisonOperator::find_operator(operator_number as u8)
    else {
        return 0;
    };
    // Safety: the code checked that both cells have values.
    if let Some((left_bytes, right_bytes)) = unsafe { view_text_pair(left_cell, right_cell) } {
        let text_order = value_rules::compare_text_order(left_bytes, right_bytes);
        match comparison_operator {
            value_rules::ComparisonOperator::IsLess => return u64::from(text_order < 0),
            value_rules::ComparisonOperator::IsLessOrEqual => return u64::from(text_order <= 0),
            value_rules::ComparisonOperator::IsGreater => return u64::from(text_order > 0),
            value_rules::ComparisonOperator::IsGreaterOrEqual => return u64::from(text_order >= 0),
            // `==`, `===` and their opposites have routines of their own.
            _ => {}
        }
    // Safety: as above.
    } else if let Some((left_number, right_number)) = unsafe { read_number_text(left_cell, right_cell) } {
        return u64::from(value_rules::compare_number_text(comparison_operator, left_number, right_number));
    // Safety: as above.
    } else if let Some((left_float, right_float, is_same_type)) = unsafe { read_float_pair(left_cell, right_cell) } {
        return u64::from(value_rules::compare_float_pair(
            comparison_operator,
            left_float,
            right_float,
            is_same_type,
        ));
    }
    // Safety: as above.
    u64::from(unsafe {
        value_rules::compare_values(comparison_operator, view_cell(left_cell), view_cell(right_cell))
    })
}

/// `left == right`: 1 when true, 0 when not. Its own routine, as this
/// and [`nphp_is_identical`] are nearly all the comparisons of strings;
/// what is rarer is out of the way, so a word needs nothing saved.
///
/// # Safety
/// Both are cells with values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_is_equal(left_cell: *const ValueCell, right_cell: *const ValueCell) -> u64 {
    // Safety: the code checked that both cells have values.
    if let Some((left_bytes, right_bytes)) = unsafe { view_text_pair(left_cell, right_cell) } {
        // Safety: both come from view_text_pair.
        if unsafe { is_same_view(left_bytes, right_bytes) } {
            return 1;
        }
        if value_rules::is_word_text(left_bytes) || value_rules::is_word_text(right_bytes) {
            return 0;
        }
    // Safety: as above.
    } else if let Some((left_number, right_number)) = unsafe { read_number_text(left_cell, right_cell) } {
        return u64::from(left_number == right_number);
    // Safety: as above.
    } else if let Some((left_float, right_float, _)) = unsafe { read_float_pair(left_cell, right_cell) } {
        return u64::from(left_float == right_float);
    }
    // Safety: as above.
    unsafe { check_equal_generally(left_cell, right_cell) }
}

/// A whole number and a string of digits, as in `5 == '5'`, as two whole
/// numbers in their order: `None` for any other pair. They compare as
/// these numbers do, with no step through the general rules.
///
/// # Safety
/// Both are cells with values.
#[inline(always)]
unsafe fn read_number_text(left_cell: *const ValueCell, right_cell: *const ValueCell) -> Option<(i64, i64)> {
    let read_digits = |text_cell: *const ValueCell| {
        // Safety: the cell is tagged as a string.
        match unsafe { view_cell(text_cell) } {
            value_rules::ValueView::TextBytes(text_bytes) => value_rules::read_digit_text(text_bytes),
            _ => None,
        }
    };
    // Safety: the caller's promise.
    let read_number = |number_cell: *const ValueCell| unsafe { (*number_cell).cell_payload as i64 };
    match (value_cells::read_tag(left_cell), value_cells::read_tag(right_cell)) {
        (INTEGER_TAG, TEXT_TAG) => Some((read_number(left_cell), read_digits(right_cell)?)),
        (TEXT_TAG, INTEGER_TAG) => Some((read_digits(left_cell)?, read_number(right_cell))),
        _ => None,
    }
}

/// Two floats (`true`: the same type), or a whole number and a float
/// (`false`), as two floats in their order: `None` for any other pair.
///
/// # Safety
/// Both are cells.
#[inline(always)]
unsafe fn read_float_pair(left_cell: *const ValueCell, right_cell: *const ValueCell) -> Option<(f64, f64, bool)> {
    // Safety: the caller's promise.
    let (left_payload, right_payload) = unsafe { ((*left_cell).cell_payload, (*right_cell).cell_payload) };
    match (value_cells::read_tag(left_cell), value_cells::read_tag(right_cell)) {
        (FLOAT_TAG, FLOAT_TAG) => Some((f64::from_bits(left_payload), f64::from_bits(right_payload), true)),
        (INTEGER_TAG, FLOAT_TAG) => Some((left_payload as i64 as f64, f64::from_bits(right_payload), false)),
        (FLOAT_TAG, INTEGER_TAG) => Some((f64::from_bits(left_payload), right_payload as i64 as f64, false)),
        _ => None,
    }
}

/// `left == right` by the rules.
///
/// # Safety
/// Both are cells with values.
#[inline(never)]
unsafe extern "C" fn check_equal_generally(left_cell: *const ValueCell, right_cell: *const ValueCell) -> u64 {
    // Safety: the caller's promise.
    if let Some((left_bytes, right_bytes)) = unsafe { view_text_pair(left_cell, right_cell) } {
        return u64::from(value_rules::compare_text_order(left_bytes, right_bytes) == 0);
    }
    // Safety: as above.
    u64::from(unsafe { value_rules::compare_loosely(view_cell(left_cell), view_cell(right_cell)) == 0 })
}

/// `left === right`: 1 when true, 0 when not.
///
/// # Safety
/// Both are cells with values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_is_identical(left_cell: *const ValueCell, right_cell: *const ValueCell) -> u64 {
    // Safety: the code checked that both cells have values.
    if let Some((left_bytes, right_bytes)) = unsafe { view_text_pair(left_cell, right_cell) } {
        // Safety: both come from view_text_pair.
        return u64::from(unsafe { is_same_view(left_bytes, right_bytes) });
    }
    // Safety: as above.
    unsafe { check_identical_generally(left_cell, right_cell) }
}

/// `left === right` by the rules.
///
/// # Safety
/// Both are cells with values.
#[inline(never)]
unsafe extern "C" fn check_identical_generally(left_cell: *const ValueCell, right_cell: *const ValueCell) -> u64 {
    // Safety: the caller's promise.
    u64::from(unsafe { value_rules::is_identical(view_cell(left_cell), view_cell(right_cell)) })
}

/// 1 when the value counts as true in a condition, 0 when not (NAN
/// counts as true, and PHP's warning for it is kept).
///
/// # Safety
/// `value_cell` is a cell with a value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_test_value(value_cell: *const ValueCell) -> u64 {
    let notice_list = NoticeList::default();
    // Safety: the code checked that the cell has a value.
    let is_true = value_rules::test_condition(unsafe { view_cell(value_cell) }, &notice_list);
    keep_notices(&notice_list);
    u64::from(is_true)
}

/// A whole number for `rand()`'s argument `argument_number` (1 or 2): (0,
/// the number) (PHP's warnings for it are kept), or (the message's
/// length, 0) when the value
/// can't be one.
///
/// # Safety
/// `value_cell` is a cell with a value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_read_argument(
    value_cell: *const ValueCell,
    argument_number: u64,
    minimum_cell: *const ValueCell,
    maximum_cell: *const ValueCell,
) -> NumberPair {
    let argument_spot = ArgumentSpot {
        function_name: "rand",
        argument_number: argument_number as u8,
        parameter_name: if argument_number == 1 { "min" } else { "max" },
    };
    let notice_list = NoticeList::default();
    let converted_result = value_rules::convert_to_integer_argument(
        argument_spot,
        // Safety: the code checked that the cell has a value.
        unsafe { view_cell(value_cell) },
        &notice_list,
    );
    keep_notices(&notice_list);
    match converted_result {
        Ok(integer_value) => NumberPair {
            first_number: 0,
            second_number: integer_value as u64,
        },
        Err(operation_failure) => {
            // The stack trace's first frame: `rand(min, max)`.
            let message_length = write_failure(operation_failure);
            let argument_views = [minimum_cell, maximum_cell]
                .into_iter()
                // Safety: both of `rand`'s values, which the code checked.
                .map(|argument_cell| unsafe { view_cell(argument_cell) });
            NumberPair {
                first_number: value_cells::append_frame_views(message_length, "rand", argument_views),
                second_number: 0,
            }
        }
    }
}

/// A block for a string of `text_length` bytes, used once; 0 when there
/// is no memory for it.
#[unsafe(no_mangle)]
pub extern "C" fn nphp_allocate_text(text_length: u64) -> *mut TextBlock {
    // Safety: the program's only heap state; any length is checked
    // against the heap's 1 GiB before it is used.
    unsafe { text_heap::allocate_text(find_heap_state(), text_length) }
}

const _: () = assert!(NULL_TAG != UNSET_TAG);
