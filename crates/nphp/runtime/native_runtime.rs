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

#[path = "../src/name_lists.rs"]
#[allow(dead_code)]
mod name_lists;
#[path = "../src/native_layout.rs"]
#[allow(dead_code)]
mod native_layout;
#[path = "text_heap.rs"]
#[allow(dead_code)]
mod text_heap;
#[path = "../src/value_rules.rs"]
#[allow(dead_code)]
mod value_rules;
#[path = "../src/value_types.rs"]
#[allow(dead_code)]
mod value_types;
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
#[path = "../src/array_blocks.rs"]
#[allow(dead_code)]
mod array_blocks;
#[path = "../src/closure_blocks.rs"]
#[allow(dead_code)]
mod closure_blocks;
#[path = "../src/item_scans.rs"]
#[allow(dead_code)]
mod item_scans;
#[path = "../src/reference_blocks.rs"]
#[allow(dead_code)]
mod reference_blocks;
#[path = "../src/walk_records.rs"]
#[allow(dead_code)]
mod walk_records;
#[path = "../src/array_paths.rs"]
#[allow(dead_code)]
mod array_paths;
#[path = "array_items.rs"]
#[allow(dead_code)]
mod array_items;
#[path = "pointer_uses.rs"]
mod pointer_uses;
#[path = "../src/key_texts.rs"]
#[allow(dead_code)]
mod key_texts;
#[path = "../src/name_hasher.rs"]
#[allow(dead_code)]
mod name_hasher;
#[path = "named_calls.rs"]
#[allow(dead_code)]
mod named_calls;
#[path = "value_cells.rs"]
#[allow(dead_code)]
mod value_cells;
#[path = "runtime_support.rs"]
mod runtime_support;
#[path = "site_places.rs"]
#[allow(dead_code)]
mod site_places;
#[path = "call_places.rs"]
#[allow(dead_code)]
mod call_places;
#[path = "stop_reports.rs"]
mod stop_reports;

use core::arch::x86_64::{__m128i, _mm_cvtsi128_si64};
use native_layout::{
    ARRAY_TAG, FALSE_TAG, FLOAT_TAG, INTEGER_TAG, NULL_TAG, REFERENCE_TAG, SCRATCH_ADDRESS, TEXT_TAG, TRUE_TAG,
    UNSET_TAG, WALK_ADDS_KEY, WALK_STEPS_DOWN,
};
use array_blocks::{ArrayKey, ArrayValue, ArrayView, ByteKey};
use array_items::{ItemValue, KeyBlock, KeyText};
use error_handlers::LATE_VALUE_FLAG;
use pointer_uses::{read_pointed_item, refuse_pointer_value};
use array_paths::{PathAction, PathReader, change_path, find_read_item};
use text_heap::TextBlock;
use php_messages::{E_WARNING, NoticeList, ValueNotice};
use value_cells::{
    ValueCell, copy_cell, find_heap_state, is_same_view, keep_message, keep_notices, release_value,
    view_cell, view_text_pair, write_failure, write_text,
};
use value_rules::{PointerUse, 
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
    // Safety: the caller gives a cell; what it held is let go of last.
    unsafe {
        let held_words = value_cells::read_cell_words(target_cell);
        (*target_cell) = create_number_cell(number_value);
        if value_cells::holds_block(&held_words) {
            value_cells::release_words(held_words);
        }
    }
}

fn create_number_cell(number_value: NumberValue) -> ValueCell {
    match number_value {
        NumberValue::IntegerNumber(integer_value) => ValueCell {
            cell_payload: integer_value as u64,
            cell_tag: u64::from(INTEGER_TAG),
        },
        NumberValue::FloatNumber(float_value) => ValueCell {
            cell_payload: float_value.to_bits(),
            cell_tag: u64::from(FLOAT_TAG),
        },
    }
}


/// Keeps what an operation that warns gives, to be put in its cell once
/// the warnings are shown: an error handler still finds what the cell held.
#[cold]
#[inline(never)]
fn keep_late_value(target_cell: *mut ValueCell, late_cell: ValueCell) {
    let late_words = [target_cell as u64, late_cell.cell_payload, late_cell.cell_tag];
    // Safety: the bytes of three words.
    let late_bytes = unsafe { core::slice::from_raw_parts(late_words.as_ptr().cast::<u8>(), 24) };
    value_cells::keep_message_bytes(LATE_VALUE_FLAG, late_bytes);
}

/// Puts a value an array may hold in a cell, letting go of what it held.
///
/// # Safety
/// `target_cell` is a cell of the program's memory.
unsafe fn write_item(target_cell: *mut ValueCell, item_value: ItemValue) {
    // Safety: the caller gives a cell; what it held is let go of last, as
    // the item may come from it.
    unsafe {
        let old_cell = core::ptr::replace(target_cell, item_value.into_cell());
        let old_item = core::mem::ManuallyDrop::new(ItemValue::take_cell(old_cell));
        // Most often a number, or nothing: there is nothing to let go of.
        if old_item.is_block() {
            drop(core::mem::ManuallyDrop::into_inner(old_item));
        }
    }
}

/// Before the string at `new_block`, which the program has just counted
/// one use more of, is stored in the element at `element_cell`, which
/// holds a string: 1 when the element is done, 0 when it holds nothing
/// any more and the program stores the string.
///
/// A short string that the variable alone holds is written into the
/// block of the element's string, when nothing else uses that and it is
/// one of the two smallest sizes of blocks with room for the string
/// ([`text_heap::resize_kept_text`]): the use just counted is taken back, so
/// the variable's string stays its own, and the next string made for the
/// variable is written where this one is. A loop that keeps what it
/// makes in a variable and in an element then asks for no memory, where
/// sharing the string frees a block and takes another on each turn. The
/// element's block is not given back, as it would be if the string were
/// shared: no more memory than before the statement, but not less.
///
/// It stands with [`nphp_release_cell`] in the program's file, whose
/// place it takes: few scripts reach it, and code that is used far from
/// the rest has Linux map 64 KiB more of the file.
///
/// # Safety
/// `element_cell` is a cell with a string, and `new_block` a live block.
#[unsafe(no_mangle)]
#[unsafe(link_section = ".text.nphp_release_cell")]
pub unsafe extern "C" fn nphp_replace_text(
    element_cell: *mut ValueCell,
    new_block: *mut TextBlock,
) -> u64 {
    // Safety: the caller's promise; a block used once is the element's
    // alone, and never the new one, which has two uses.
    unsafe {
        let old_block = (*element_cell).cell_payload as *mut TextBlock;
        if (*new_block).reference_count == 2 && (*old_block).reference_count == 1 {
            let new_length = u64::from((*new_block).text_length);
            if text_heap::resize_kept_text(find_heap_state(), old_block, new_length) {
                runtime_support::copy_text_part(
                    text_heap::find_text_bytes(old_block),
                    text_heap::find_text_bytes(new_block),
                    new_length as usize,
                );
                (*new_block).reference_count = 1;
                return 1;
            }
        }
        release_value(element_cell);
        (*element_cell).cell_tag = u64::from(UNSET_TAG);
        0
    }
}

/// Lets go of the value in a cell (a string may be freed) and leaves the
/// cell with no value.
///
/// # Safety
/// `value_cell` is a cell of the program's memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_release_cell(value_cell: *mut ValueCell) {
    // Safety: the code gives one of its cells; it is marked unset before
    // its value is let go of, so that can't happen twice.
    unsafe {
        let held_words = value_cells::read_cell_words(value_cell);
        (*value_cell).cell_tag = u64::from(UNSET_TAG);
        if value_cells::holds_block(&held_words) {
            value_cells::release_words(held_words);
        }
    }
}

/// `target = source`: a string is shared, and counted once more.
///
/// # Safety
/// Both are cells; the source has a value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_copy_value(target_cell: *mut ValueCell, source_cell: *const ValueCell) {
    // Safety: the code's promise is copy_cell's.
    unsafe {
        // An array where nothing is to be let go of: most often one that a
        // call is given.
        if value_cells::read_tag(source_cell) == ARRAY_TAG && value_cells::read_tag(target_cell) < TEXT_TAG {
            let array_view = ArrayView::from_address((*source_cell).cell_payload);
            (*target_cell).cell_payload = array_view.share_array().into_address();
            (*target_cell).cell_tag = u64::from(ARRAY_TAG);
            return;
        }
        copy_cell(target_cell, source_cell);
    }
}

/// `target = source`, where an array is moved, and the source has `[]`.
///
/// # Safety
/// As [`nphp_copy_value`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_take_value(target_cell: *mut ValueCell, source_cell: *mut ValueCell) {
    // Safety: the caller's promise; the array's use goes to the target, and
    // the empty array needs no count.
    unsafe {
        if value_cells::read_tag(source_cell) != ARRAY_TAG {
            copy_cell(target_cell, source_cell);
            return;
        }
        release_value(target_cell);
        *target_cell = ValueCell {
            cell_payload: (*source_cell).cell_payload,
            cell_tag: u64::from(ARRAY_TAG),
        };
        (*source_cell).cell_payload = array_blocks::ArrayValue::create_empty().into_address();
    }
}

/// `target = $name`, a variable used with `&`: the value its reference
/// holds, when it has one. An array is moved when `is_taken` isn't 0.
///
/// # Safety
/// As [`nphp_take_value`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_read_shared(
    target_cell: *mut ValueCell,
    variable_cell: *mut ValueCell,
    is_taken: u64,
) {
    // Safety: the caller's promise; a reference's value is a cell.
    unsafe {
        let held_cell = value_cells::find_held_cell(variable_cell);
        if is_taken == 0 {
            copy_cell(target_cell, held_cell);
        } else {
            nphp_take_value(target_cell, held_cell);
        }
    }
}

/// `$name = source`, a variable used with `&`.
///
/// # Safety
/// As [`nphp_copy_value`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_write_shared(
    variable_cell: *mut ValueCell,
    source_cell: *const ValueCell,
) {
    // Safety: the caller's promise; a reference's value is a cell, which
    // no array this frees can hold, as the variable holds it.
    unsafe { copy_cell(value_cells::find_held_cell(variable_cell), source_cell) }
}

/// `$target = &$source`: 0, or the length of the message of why it fails.
///
/// # Safety
/// Both are cells of variables used with `&`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_share_value(
    target_cell: *mut ValueCell,
    source_cell: *mut ValueCell,
) -> u64 {
    // Safety: the caller's promise; the source's value goes to its
    // reference, and each use is one cell's.
    unsafe {
        if value_cells::read_tag(source_cell) != REFERENCE_TAG {
            if value_cells::read_tag(source_cell) == UNSET_TAG {
                (*source_cell).cell_tag = u64::from(NULL_TAG);
            }
            let held_value = ItemValue::take_cell(value_cells::read_cell_words(source_cell));
            (*source_cell).cell_tag = u64::from(UNSET_TAG);
            let Some(shared_value) = reference_blocks::ReferenceValue::create_reference(held_value)
            else {
                return write_failure(script_memory::find_text_failure());
            };
            *source_cell = ValueCell {
                cell_payload: shared_value.into_address(),
                cell_tag: u64::from(REFERENCE_TAG),
            };
        }
        copy_cell(target_cell, source_cell);
    }
    0
}

/// What a call gave, in `source_cell`: a reference becomes that of
/// `target_cell`, any other value goes to that variable, after the notice
/// at `text_bytes`, if any. With no target it stays where it is.
///
/// # Safety
/// The cells are the program's; the target is one of a variable used with
/// `&`, or null; `text_length` bytes are at `text_bytes`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_bind_result(
    target_cell: *mut ValueCell,
    source_cell: *mut ValueCell,
    text_bytes: *const u8,
    text_length: u64,
) {
    // Safety: the caller's promise.
    unsafe {
        let is_reference = value_cells::read_tag(source_cell) == REFERENCE_TAG;
        if !is_reference && text_length != 0 {
            let notice_text = core::slice::from_raw_parts(text_bytes, text_length as usize);
            value_cells::keep_message(crate::php_messages::E_NOTICE, |message_writer| {
                core::fmt::Write::write_str(
                    message_writer,
                    core::str::from_utf8(notice_text).unwrap_or_default(),
                )
            });
        }
        if target_cell.is_null() {
            return;
        }
        if is_reference {
            copy_cell(target_cell, source_cell);
            nphp_release_cell(source_cell);
        } else {
            nphp_write_shared(target_cell, source_cell);
        }
    }
}

/// Before `...$name` is read, with `source_cell`: its elements that a call
/// takes by reference become references; `array_cell` has the call's values
/// before them, if any. With none: the array of all of them in `array_cell`
/// gets them as the function takes them. 0, or the length of the message of
/// why it fails.
///
/// # Safety
/// The cells are the program's, or null; `sharing_length` bytes that
/// [`reference_blocks::SpreadSharing`] reads are at `sharing_bytes`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_share_spread(
    array_cell: *mut ValueCell,
    source_cell: *mut ValueCell,
    sharing_bytes: *const u8,
    sharing_length: u64,
) -> u64 {
    // Safety: the caller's promise; a cell is an item's.
    unsafe {
        let spread_sharing = reference_blocks::SpreadSharing::read_bytes(core::slice::from_raw_parts(
            sharing_bytes,
            sharing_length as usize,
        ));
        if source_cell.is_null() {
            if value_cells::read_tag(array_cell) != ARRAY_TAG {
                return 0;
            }
            let value_list = (*(array_cell as *const ArrayValue)).settle_arguments(
                spread_sharing,
                |argument_position| {
                    value_cells::keep_message(E_WARNING, |message_writer| {
                        spread_sharing.write_warning(argument_position, message_writer)
                    });
                },
            );
            let Some(value_list) = value_list else {
                return write_failure(script_memory::find_text_failure());
            };
            (*(array_cell as *mut ItemValue)).write_over(ItemValue::create_array(value_list));
            return 0;
        }
        let first_position = if array_cell.is_null() {
            0
        } else {
            ArrayView::from_address((*array_cell).cell_payload).count_elements()
        };
        let source_cell = value_cells::find_held_cell(source_cell);
        if value_cells::read_tag(source_cell) == ARRAY_TAG
            && let Err(array_failure) = (*(source_cell as *mut ArrayValue))
                .share_elements(first_position, spread_sharing)
        {
            return write_failure(array_failure.into());
        }
    }
    0
}

/// The numbers of two cells that each hold a whole number, a float,
/// `null`, a boolean or a string of digits only ([`value_rules::read_digit_text`]); `None` for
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
                // Numbers in a sum, with no message.
                NULL_TAG | FALSE_TAG => Some(NumberValue::IntegerNumber(0)),
                TRUE_TAG => Some(NumberValue::IntegerNumber(1)),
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
    // Safety: the caller's promise.
    unsafe { compute_any_values(arithmetic_operator, target_cell, left_cell, right_cell) }
}

/// [`nphp_compute_arithmetic`] for the rest.
///
/// # Safety
/// As [`nphp_compute_arithmetic`].
#[inline(never)]
unsafe fn compute_any_values(
    arithmetic_operator: ArithmeticOperator,
    target_cell: *mut ValueCell,
    left_cell: *const ValueCell,
    right_cell: *const ValueCell,
) -> u64 {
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
            (*text_block).text_length = result_length as u32;
            release_value(target_cell);
            (*target_cell) = ValueCell {
                cell_payload: text_block as u64,
                cell_tag: u64::from(TEXT_TAG),
            };
        }
        return 0;
    }
    if let (ArithmeticOperator::AddOperator, value_rules::ValueView::ArrayItems(left_array), value_rules::ValueView::ArrayItems(right_array)) =
        (arithmetic_operator, left_view, right_view)
    {
        // `$list += $list`: nothing to add, and the list stays the one
        // it is.
        let is_combined = core::ptr::eq(target_cell.cast_const(), left_cell);
        if is_combined && left_array == right_array {
            return 0;
        }
        // `+=` adds to the array where it is, as PHP does: one with no
        // element stays the table or the list it was, and the array's
        // own pointer stays where it is.
        if is_combined {
            // Safety: the cell holds the left array, which is taken out
            // of it and put back; the right one is another array.
            unsafe {
                let mut left_item = ItemValue::take_cell(core::ptr::read(target_cell));
                let add_result = match left_item.find_array_mut() {
                    Some(changed_array) => array_paths::add_to_array(changed_array, right_array),
                    None => Ok(()),
                };
                core::ptr::write(target_cell, left_item.into_cell());
                return match add_result {
                    Ok(()) => 0,
                    Err(array_failure) => write_failure(array_failure.into()),
                };
            }
        }
        // Safety: a cell; the views are not used any more once the sum
        // is made.
        return match array_paths::add_arrays(left_array, right_array) {
            Ok(sum_array) => unsafe {
                write_item(target_cell, ItemValue::create_array(sum_array));
                0
            },
            Err(array_failure) => write_failure(array_failure.into()),
        };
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
    let has_warned = notice_list.has_notices();
    keep_notices(&notice_list);
    match computed_result {
        Ok(number_value) => {
            if has_warned {
                keep_late_value(target_cell, create_number_cell(number_value));
                return 0;
            }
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
    let has_warned = notice_list.has_notices();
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
            StepOutcome::SteppedNumber(number_value) if has_warned => {
                keep_late_value(variable_cell, create_number_cell(number_value));
            }
            StepOutcome::SteppedNumber(number_value) => write_number(variable_cell, number_value),
            StepOutcome::KeptValue => {}
            StepOutcome::RefusedArray => {
                return write_failure(OperationFailure::ArrayStep(step_direction));
            }
            StepOutcome::RefusedClosure => {
                return write_failure(OperationFailure::ClosureStep(step_direction));
            }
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
                (*text_block).text_length = next_length as u32;
                let next_cell = ValueCell {
                    cell_payload: text_block as u64,
                    cell_tag: u64::from(TEXT_TAG),
                };
                if has_warned {
                    keep_late_value(variable_cell, next_cell);
                } else {
                    release_value(variable_cell);
                    (*variable_cell) = next_cell;
                }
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
    // Most often a string, whose bytes are where they are.
    if value_cells::read_tag(value_cell) == TEXT_TAG {
        // Safety: the tag says the payload is a live block.
        let (text_bytes, text_length) = unsafe {
            let text_block = (*value_cell).cell_payload as *mut TextBlock;
            (text_heap::find_text_bytes(text_block), (*text_block).text_length)
        };
        if text_length != 0 {
            return NumberPair {
                first_number: text_bytes as u64,
                second_number: u64::from(text_length),
            };
        }
    }
    // Safety: the caller's promise.
    unsafe { view_any_text(value_cell) }
}

/// [`nphp_view_text`] for the rest.
///
/// # Safety
/// As [`nphp_view_text`].
#[inline(never)]
unsafe fn view_any_text(value_cell: *const ValueCell) -> NumberPair {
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
                // All eight bytes a block has at least, as they are read
                // next (`value_cells::is_same_view`).
                text_heap::find_text_bytes(text_block)
                    .cast::<u64>()
                    .write_unaligned(u64::from(text_byte));
                return 0;
            }
        }
        write_text(target_cell, &[text_byte])
    }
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

/// PHP's warning for a key an array doesn't have.
#[cold]
#[inline(never)]
fn warn_missing_key(array_key: ArrayKey<'_>) {
    keep_message(E_WARNING, |message_writer| {
        let mut write_result = Ok(());
        value_rules::write_missing_key(array_key, |key_bytes| {
            if write_result.is_ok() {
                write_result = message_writer.write_bytes(key_bytes);
            }
        });
        write_result
    });
}

/// Puts an element that was read in a cell; for `isset` and `empty`, of an
/// array only whether it has elements, which is all they ask, so that the
/// array isn't shared.
///
/// # Safety
/// Both are cells; the element has a value.
#[inline(always)]
unsafe fn copy_read_item(
    target_cell: *mut ValueCell,
    item_cell: *const ValueCell,
    read_kind: value_rules::OffsetReadKind,
) {
    // Safety: the caller's promise.
    unsafe {
        if read_kind.is_test()
            && let value_rules::ValueView::ArrayItems(array_view) = view_cell(item_cell)
        {
            let has_elements = array_view.count_elements() != 0;
            release_value(target_cell);
            (*target_cell) = ValueCell {
                cell_payload: 0,
                cell_tag: u64::from(if has_elements { TRUE_TAG } else { FALSE_TAG }),
            };
            return;
        }
        copy_cell(target_cell, item_cell);
    }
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
    if let value_rules::ValueView::ArrayItems(array_view) = container_view {
        // Safety: the key has a value; the target lets go of its own, which
        // may be the array, once the element is copied.
        unsafe {
            let found_result = find_read_item(array_view, view_cell(key_cell), read_kind, &notice_list);
            keep_notices(&notice_list);
            match found_result {
                Ok((_, Some(item_value))) => copy_read_item(target_cell, item_value.find_cell(), read_kind),
                Ok((array_key, None)) => {
                    if !IS_QUIET {
                        warn_missing_key(array_key);
                    }
                    write_null(target_cell);
                }
                Err(operation_failure) => return write_failure(operation_failure),
            }
        }
        return 0;
    }
    if read_kind == value_rules::OffsetReadKind::ListRead {
        value_rules::warn_other_source(container_view, &notice_list);
        keep_notices(&notice_list);
        // Safety: the view is not used any more.
        unsafe { write_null(target_cell) };
        return 0;
    }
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
            let text_length = u64::from((*text_block).text_length);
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
    if value_cells::read_tag(container_cell) == ARRAY_TAG {
        // Safety: the caller's promise, and the tag.
        return unsafe { read_array_item(target_cell, container_cell, key_cell) };
    }
    // Safety: the caller's promise.
    unsafe { read_other_offset(target_cell, container_cell, key_cell) }
}

/// [`nphp_read_offset`] of an array: apart from it, so that a character
/// needs nothing saved.
///
/// # Safety
/// As [`nphp_read_offset`]; the container holds an array.
#[inline(never)]
unsafe fn read_array_item(
    target_cell: *mut ValueCell,
    container_cell: *const ValueCell,
    key_cell: *const ValueCell,
) -> u64 {
    // Safety: the tags say what the payloads are; the element is
    // counted once more before the target lets go of its value.
    unsafe {
        let array_view = ArrayView::from_address((*container_cell).cell_payload);
        let array_key = match value_cells::read_tag(key_cell) {
            INTEGER_TAG => Some(ArrayKey::WholeNumber((*key_cell).cell_payload as i64)),
            TEXT_TAG => match view_cell(key_cell) {
                value_rules::ValueView::TextBytes(key_bytes) => {
                    Some(value_rules::find_text_key(key_bytes))
                }
                _ => None,
            },
            _ => None,
        };
        if let Some(array_key) = array_key
            && let Some(item_value) = array_view.find_item(array_key)
        {
            copy_cell(target_cell, item_value.find_cell());
            return 0;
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
    let read_kind = value_rules::OffsetReadKind::find_kind(read_kind as u8);
    // Safety: the caller's promise.
    unsafe {
        if read_kind.is_quiet() {
            read_any_offset::<true>(read_kind, target_cell, container_cell, key_cell)
        } else {
            read_any_offset::<false>(read_kind, target_cell, container_cell, key_cell)
        }
    }
}

/// Where a path finds the cells of its keys and of the value it writes,
/// with the names of those that are variables.
enum PathCells {
    /// `$name[key] = source`, with the record of [`nphp_write_offset`].
    SingleKey {
        key_cell: *const ValueCell,
        source_cell: *const ValueCell,
        name_record: *const u8,
    },
    /// Any other, as [`nphp_change_path`] is given it.
    KeyRecord {
        first_slot: *const ValueCell,
        path_record: *const u8,
    },
}

/// One item of a path's record: the value written first, then the keys.
#[repr(C)]
struct PathItem {
    /// Of a value written in the script, its cell's address; of a slot,
    /// its place after slot 0 in the low half and where the variable's name
    /// is in the record in the high half.
    item_place: u64,
    name_length: u32,
    /// 0: none (`[]`); 1: a slot; 2: a value written in the script.
    item_kind: u32,
}

impl PathCells {
    /// The cell of an item (0: the value written) and its variable's name;
    /// `None` for `[]`.
    fn find_item(&self, item_index: usize) -> Option<(*const ValueCell, &'static [u8])> {
        match *self {
            PathCells::SingleKey {
                key_cell,
                source_cell,
                name_record,
            } => {
                // Safety: the record is as the compiled code gives it.
                let name_bytes = unsafe {
                    let length_items = (name_record as *const [u32; 2]).read_unaligned();
                    let name_start = if item_index == 0 { length_items[0] as usize } else { 0 };
                    core::slice::from_raw_parts(
                        name_record.add(8 + name_start),
                        length_items[usize::from(item_index == 0)] as usize,
                    )
                };
                Some((if item_index == 0 { source_cell } else { key_cell }, name_bytes))
            }
            PathCells::KeyRecord {
                first_slot,
                path_record,
            } => {
                // Safety: the record is as the compiled code gives it.
                unsafe {
                    let path_item = &*(path_record.add(8) as *const PathItem).add(item_index);
                    match path_item.item_kind {
                        0 => None,
                        1 => Some((
                            (first_slot as *const u8).add(path_item.item_place as u32 as usize)
                                as *const ValueCell,
                            core::slice::from_raw_parts(
                                path_record.add((path_item.item_place >> 32) as usize),
                                path_item.name_length as usize,
                            ),
                        )),
                        _ => Some((path_item.item_place as *const ValueCell, b"")),
                    }
                }
            }
        }
    }

    /// The value of an item, with PHP's warning when it is a variable that
    /// has none. Called, not copied into its callers: every compiled program
    /// has this code.
    #[inline(never)]
    fn view_item<'cell>(&self, item_index: usize) -> Option<value_rules::ValueView<'cell>> {
        let (value_cell, name_bytes) = self.find_item(item_index)?;
        if value_cells::read_tag(value_cell) == UNSET_TAG {
            keep_named_message(E_WARNING, "Undefined variable $", name_bytes, "");
            return Some(value_rules::ValueView::NullValue);
        }
        // Safety: the cell has a value.
        Some(unsafe { view_cell(value_cell) })
    }
}

/// What a path of a compiled program reads and gives.
struct CellReader {
    path_cells: PathCells,
    notice_list: NoticeList,
    result_cell: *mut ValueCell,
    root_name: &'static [u8],
}

impl<'value> PathReader<'value> for CellReader {
    type PathFailure = u64;

    fn find_notices(&self) -> &NoticeList {
        &self.notice_list
    }

    fn keep_notices(&mut self) {
        keep_notices(&self.notice_list);
    }

    fn fail_operation(&mut self, operation_failure: OperationFailure) -> u64 {
        keep_notices(&self.notice_list);
        write_failure(operation_failure)
    }

    fn refuse_pointer(&mut self, pointer_use: PointerUse, given_item: &ItemValue) -> u64 {
        keep_notices(&self.notice_list);
        refuse_pointer_value(pointer_use, given_item)
    }

    fn read_key(&mut self, key_index: usize) -> Option<value_rules::ValueView<'value>> {
        self.path_cells.view_item(key_index + 1)
    }

    fn create_key_text(&mut self, key_index: usize, key_bytes: &[u8]) -> Option<KeyText> {
        match self.path_cells.find_item(key_index + 1) {
            // Safety: the tag says the payload is a live block.
            Some((key_cell, _)) if value_cells::read_tag(key_cell) == TEXT_TAG => {
                Some(unsafe { KeyBlock::share_key((*key_cell).cell_payload as *mut TextBlock) })
            }
            _ => KeyText::create_text(key_bytes),
        }
    }

    fn warn_missing_key(&mut self, array_key: ArrayKey<'_>) {
        warn_missing_key(array_key);
    }

    fn warn_illegal_key(&mut self, key_bytes: &[u8]) {
        warn_illegal_key(key_bytes);
    }

    fn warn_missing_root(&mut self) {
        keep_named_message(E_WARNING, "Undefined variable $", self.root_name, "");
    }

    fn view_source(&mut self) -> value_rules::ValueView<'value> {
        self.path_cells
            .view_item(0)
            .unwrap_or(value_rules::ValueView::NullValue)
    }

    fn copy_source(&mut self) -> Option<ItemValue> {
        let source_view = self.view_source();
        Some(match (self.path_cells.find_item(0), source_view) {
            // Safety: a live reference, in a cell.
            (Some((source_cell, _)), value_rules::ValueView::NullValue)
                if value_cells::read_tag(source_cell) == REFERENCE_TAG =>
            unsafe { ItemValue::copy_from(source_cell) },
            (_, value_rules::ValueView::NullValue) | (None, _) => ItemValue::NULL_VALUE,
            // Safety: the cell has a value.
            (Some((source_cell, _)), _) => unsafe { ItemValue::copy_from(source_cell) },
        })
    }

    fn give_result(&mut self, result_item: &ItemValue) -> Result<(), u64> {
        if !self.result_cell.is_null() {
            // Safety: a cell; the item has a value.
            unsafe { copy_cell(self.result_cell, result_item.find_cell()) };
        }
        Ok(())
    }

    fn give_character(&mut self, text_byte: Option<u8>) -> Result<(), u64> {
        if self.result_cell.is_null() {
            return Ok(());
        }
        // Safety: a cell.
        unsafe {
            match text_byte {
                Some(text_byte) => match write_character(self.result_cell, text_byte) {
                    0 => Ok(()),
                    message_length => Err(message_length),
                },
                None => {
                    write_null(self.result_cell);
                    Ok(())
                }
            }
        }
    }
}

/// The name of the variable a path starts from.
///
/// # Safety
/// `path_record` is a record of [`nphp_change_path`].
unsafe fn find_root_name(path_record: *const u8) -> &'static [u8] {
    // Safety: the record's own layout.
    unsafe {
        let [key_count, name_length] = *(path_record as *const [u32; 2]);
        core::slice::from_raw_parts(
            path_record.add(8 + 16 * (key_count as usize + 1)),
            name_length as usize,
        )
    }
}

/// `$name[<key>][<key>]` changed where the path ends (`action_number`, as
/// [`PathAction`]): 0 (PHP's warnings for it are kept), or the length of the
/// message of why it fails. `path_record`: how many keys there are (4
/// bytes), the length of the variable's name (4), the [`PathItem`]s, the
/// variable's name, then the others.
///
/// # Safety
/// `root_cell` is a cell, `result_cell` one or null, and the record is as
/// above, of slots after `first_slot`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_change_path(
    action_number: u64,
    root_cell: *mut ValueCell,
    result_cell: *mut ValueCell,
    path_record: *const u8,
    first_slot: *const ValueCell,
) -> u64 {
    // Safety: the caller's promise; a cell is an item's.
    unsafe {
        let key_count = *(path_record as *const u32);
        // `$row[] = <value>` where the array has keys of its own and room:
        // nothing of the path is left to look at.
        let path_items = path_record.add(8) as *const PathItem;
        if key_count == 1
            && (*path_items.add(1)).item_kind == 0
            && result_cell.is_null()
            && action_number == u64::from(PathAction::StoreValue.find_number())
            && value_cells::read_tag(root_cell) == ARRAY_TAG
            && (*path_items).item_kind == 1
        {
            let source_cell = (first_slot as *const u8)
                .add((*path_items).item_place as u32 as usize)
                as *const ValueCell;
            // A value that holds no memory: its bytes are the element's.
            if matches!(
                value_cells::read_tag(source_cell),
                NULL_TAG | FALSE_TAG | TRUE_TAG | INTEGER_TAG | FLOAT_TAG
            ) {
                let stored_item = core::ptr::read(source_cell as *const ItemValue);
                if (*(root_cell as *mut ArrayValue)).append_to_table(stored_item).is_none() {
                    return 0;
                }
            }
        }
        let mut path_reader = CellReader {
            path_cells: PathCells::KeyRecord {
                first_slot,
                path_record,
            },
            notice_list: NoticeList::default(),
            result_cell,
            root_name: find_root_name(path_record),
        };
        change_path(
            &mut *(root_cell as *mut ItemValue),
            key_count as usize,
            PathAction::find_action(action_number as u8),
            &mut path_reader,
        )
        .map_or_else(|message_length| message_length, |_| 0)
    }
}

/// `target = $name[<key>][<key>]`, with no copy of the arrays between
/// (`read_kind` as [`value_rules::OffsetReadKind`]'s number, that of the
/// last key): 0 (PHP's warnings for it are kept), or the length of the
/// message of why it fails. The record is that of [`nphp_change_path`].
///
/// # Safety
/// As there; the container is a cell, which may have no value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_read_path(
    target_cell: *mut ValueCell,
    container_cell: *const ValueCell,
    read_kind: u64,
    path_record: *const u8,
    first_slot: *const ValueCell,
) -> u64 {
    let last_kind = value_rules::OffsetReadKind::find_kind(read_kind as u8);
    let path_cells = PathCells::KeyRecord {
        first_slot,
        path_record,
    };
    // Safety: the record's first bytes.
    let key_count = unsafe { *(path_record as *const u32) } as usize;
    let notice_list = NoticeList::default();
    let mut current_cell = container_cell;
    // What isn't an array's element: a string's character, or `null`.
    let mut held_item = ItemValue::NULL_VALUE;
    if value_cells::read_tag(container_cell) == UNSET_TAG {
        if !last_kind.is_quiet() {
            // Safety: the record's name of the variable.
            keep_named_message(
                E_WARNING,
                "Undefined variable $",
                unsafe { find_root_name(path_record) },
                "",
            );
        }
        current_cell = held_item.find_cell();
    }
    for key_index in 0..key_count {
        let is_last = key_index + 1 == key_count;
        let read_kind = if is_last {
            last_kind
        } else {
            last_kind.find_outer_kind()
        };
        let key_view = path_cells
            .view_item(key_index + 1)
            .unwrap_or(value_rules::ValueView::NullValue);
        // Safety: each cell is the container's, an element's of an array
        // that lives on, or the held item's.
        unsafe {
            if value_cells::read_tag(current_cell) == ARRAY_TAG {
                let array_view = ArrayView::from_address((*current_cell).cell_payload);
                let found_result = find_read_item(array_view, key_view, read_kind, &notice_list);
                keep_notices(&notice_list);
                match found_result {
                    Ok((_, Some(item_value))) => {
                        current_cell = item_value.find_cell();
                    }
                    Ok((array_key, None)) => {
                        if !last_kind.is_quiet() {
                            warn_missing_key(array_key);
                        }
                        held_item = ItemValue::NULL_VALUE;
                        current_cell = held_item.find_cell();
                    }
                    Err(operation_failure) => return write_failure(operation_failure),
                }
                continue;
            }
            let null_cell = ItemValue::NULL_VALUE;
            let key_cell = match path_cells.find_item(key_index + 1) {
                Some((key_cell, _)) if value_cells::read_tag(key_cell) != UNSET_TAG => key_cell,
                _ => null_cell.find_cell(),
            };
            let mut next_item = ItemValue::NO_VALUE;
            let message_length = if last_kind.is_quiet() {
                nphp_check_offset(next_item.find_cell_mut(), current_cell, key_cell, read_kind as u64)
            } else {
                nphp_read_offset(next_item.find_cell_mut(), current_cell, key_cell)
            };
            if message_length != 0 {
                return message_length;
            }
            held_item = next_item;
            current_cell = held_item.find_cell();
        }
    }
    // Safety: the element is copied before anything is let go of.
    unsafe { copy_read_item(target_cell, current_cell, last_kind) };
    0
}

/// `target = [...]`: an empty array, with room for as many elements as
/// are written in it (`has_keys`: a table, for a key that is a string), or
/// for none, when the first element makes the block (`[key => value]`). 0,
/// or the length of the message of why it fails. `kept_cell`: the variable
/// an array with keys goes to, whose own array's block it may take, or null.
///
/// # Safety
/// `target_cell` is a cell of the program's memory, as `kept_cell` is.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_start_array(
    target_cell: *mut ValueCell,
    element_count: u64,
    has_keys: u64,
    kept_cell: *mut ValueCell,
) -> u64 {
    let room_count = element_count as usize;
    // Safety: the caller's promise; a cell is an item's.
    let kept_item = unsafe { (kept_cell as *mut ItemValue).as_mut() };
    let new_array = kept_item
        .and_then(|kept_item| ArrayValue::create_over(kept_item, (true, room_count.max(1))))
        .or_else(|| ArrayValue::create_started((has_keys != 0, room_count)));
    match new_array {
        Some(array_value) => {
            // Safety: the caller's promise.
            unsafe { write_item(target_cell, ItemValue::create_array(array_value)) };
            0
        }
        None => write_failure(array_blocks::ArrayFailure::MemoryShortage.into()),
    }
}

/// `target = next(source)` and the others of an array's own pointer
/// (`use_number`, as [`PointerUse`]): 0, or the length of the message of
/// why it fails. Those that move it change the source's array, or a copy
/// of it that takes its place when it is shared.
///
/// # Safety
/// Both are cells.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_use_pointer(
    target_cell: *mut ValueCell,
    source_cell: *mut ValueCell,
    use_number: u64,
) -> u64 {
    let Some(pointer_use) = PointerUse::find_number(use_number as u8) else {
        return 0;
    };
    // Safety: the caller's promise; a cell is an item's. One in the
    // program's constant data is only read: nothing moves its pointer.
    unsafe {
        if value_cells::read_tag(source_cell) != ARRAY_TAG {
            if value_cells::read_tag(source_cell) == UNSET_TAG {
                return refuse_pointer_value(pointer_use, &ItemValue::NULL_VALUE);
            }
            return refuse_pointer_value(pointer_use, &*(source_cell as *const ItemValue));
        }
        if let Some(array_value) = (*(source_cell as *mut ItemValue)).find_array_mut()
            && let Some(item_place) = array_value.move_pointer_quickly(pointer_use)
        {
            let array_view = array_value.find_view();
            if pointer_use != PointerUse::ReadKey {
                if let Some(found_item) = array_view.find_place_value(item_place) {
                    copy_cell(target_cell, (found_item as *const ItemValue).cast());
                    return 0;
                }
            } else if array_view.is_list() {
                write_number(target_cell, NumberValue::IntegerNumber(item_place as i64));
                return 0;
            }
        }
        use_any_pointer(target_cell, source_cell, pointer_use)
    }
}

/// [`nphp_use_pointer`] of an array, for the rest.
///
/// # Safety
/// As [`nphp_use_pointer`]; the source holds an array.
#[inline(never)]
unsafe fn use_any_pointer(
    target_cell: *mut ValueCell,
    source_cell: *mut ValueCell,
    pointer_use: PointerUse,
) -> u64 {
    // Safety: the caller's promise; a cell is an item's.
    unsafe {
        if pointer_use.is_moving()
            && let Some(array_value) = (*(source_cell as *mut ItemValue)).find_array_mut()
            && let Err(array_failure) = array_value.move_pointer(pointer_use)
        {
            return write_failure(array_failure.into());
        }
        let array_view = ArrayView::from_address((*source_cell).cell_payload);
        write_item(target_cell, read_pointed_item(array_view, pointer_use));
    }
    0
}

/// `next(<value>)` of what is no variable: the length of PHP's message.
#[cold]
#[unsafe(no_mangle)]
pub extern "C" fn nphp_refuse_reference(function_number: i64) -> u64 {
    write_failure(value_rules::refuse_plain_value(function_number))
}

/// PHP's warning for a `foreach` over a value that is no array; a closure
/// is an object with nothing to walk, and no warning.
#[cold]
#[inline(never)]
fn keep_walk_warning(value_view: value_rules::ValueView<'_>) {
    if !matches!(value_view, value_rules::ValueView::ClosureItem(_)) {
        value_cells::keep_message(E_WARNING, |message_writer| {
            value_rules::write_walk_warning(value_view, message_writer)
        });
    }
}

/// The start of a `foreach` over the source: its array in `list_cell`,
/// or an empty one, with PHP's warning kept, when it has none; and the
/// first place to look at in the cell after it.
///
/// # Safety
/// Two cells at `list_cell`; the source has a value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_start_walk(list_cell: *mut ValueCell, source_cell: *const ValueCell) {
    // Safety: the caller's promise; an empty array needs no count.
    unsafe {
        if value_cells::read_tag(source_cell) == ARRAY_TAG {
            copy_cell(list_cell, source_cell);
        } else {
            keep_walk_warning(view_cell(source_cell));
            release_value(list_cell);
            *list_cell = ValueCell {
                cell_payload: array_blocks::ArrayValue::create_empty().into_address(),
                cell_tag: u64::from(ARRAY_TAG),
            };
        }
        *list_cell.add(1) = ValueCell {
            cell_payload: 0,
            cell_tag: u64::from(INTEGER_TAG),
        };
    }
}

/// The start of a `foreach` by reference: the reference in `list_cell`,
/// or one made of the value there, holds an array, or an empty one, with
/// PHP's warning kept; and the loop's record in the cell after it. 0, or
/// the length of the message of why it fails.
///
/// # Safety
/// Two cells at `list_cell`, of a loop that starts; `walked_cell` is the
/// first of them, or a variable's cell, which then has the array.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_start_shared_walk(
    list_cell: *mut ValueCell,
    walked_cell: *mut ValueCell,
) -> u64 {
    // Safety: the caller's promise; the value goes to its reference, and
    // each use is one cell's.
    unsafe {
        if walked_cell != list_cell {
            if value_cells::read_tag(walked_cell) != ARRAY_TAG {
                keep_walk_warning(view_cell(walked_cell));
                return 0;
            }
            let Some(record_address) = walk_records::start_walk() else {
                return write_failure(script_memory::find_text_failure());
            };
            *list_cell.add(1) = ValueCell {
                cell_payload: record_address,
                cell_tag: u64::from(INTEGER_TAG),
            };
            return 0;
        }
        let given_item = if value_cells::read_tag(list_cell) == UNSET_TAG {
            ItemValue::NULL_VALUE
        } else {
            ItemValue::take_cell(value_cells::read_cell_words(list_cell))
        };
        (*list_cell).cell_tag = u64::from(UNSET_TAG);
        let mut shared_result = match given_item.take_reference() {
            Ok(shared_value) => Some(shared_value),
            Err(walked_item) => reference_blocks::ReferenceValue::create_reference(walked_item),
        };
        if let Some(shared_value) = &shared_result
            && shared_value.find_value().view_array().is_none()
        {
            keep_walk_warning(shared_value.view_value());
            shared_result = reference_blocks::ReferenceValue::create_reference(
                ItemValue::create_array(array_blocks::ArrayValue::create_empty()),
            );
        }
        let (Some(shared_value), Some(record_address)) = (shared_result, walk_records::start_walk())
        else {
            return write_failure(script_memory::find_text_failure());
        };
        *list_cell = ValueCell {
            cell_payload: shared_value.into_address(),
            cell_tag: u64::from(REFERENCE_TAG),
        };
        *list_cell.add(1) = ValueCell {
            cell_payload: record_address,
            cell_tag: u64::from(INTEGER_TAG),
        };
    }
    0
}

/// The next turn of a `foreach` by reference: `value_cell` becomes the
/// element, and `key_cell`, when there is one, gets its key. The record's
/// cell has no value when there is no turn left. 0, or the length of the
/// message of why it fails.
///
/// # Safety
/// The cells of a loop [`nphp_start_shared_walk`] started, and two others.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_walk_shared(
    list_cell: *mut ValueCell,
    value_cell: *mut ValueCell,
    key_cell: *mut ValueCell,
    walked_cell: *mut ValueCell,
) -> u64 {
    // Safety: the caller's promise; the array's reference stays in its
    // cell while this looks at it, or the array in a variable's that is
    // never a reference: the value's cell is another.
    unsafe {
        let record_cell = list_cell.add(1);
        if value_cells::read_tag(record_cell) != INTEGER_TAG {
            return 0;
        }
        let record_address = (*record_cell).cell_payload;
        let walked_item = (*(walked_cell as *mut ItemValue)).see_through_mut();
        let turned_place =
            walk_records::turn_quickly(record_address, walked_item, &*(value_cell as *const ItemValue));
        if turned_place.is_some() && key_cell.is_null() {
            return 0;
        }
        let found_element = match turned_place {
            Some(item_place) => Ok((None, item_place)),
            None => walk_records::find_next(record_address, walked_item)
                .map(|(shared_value, item_place)| (Some(shared_value), item_place)),
        };
        let (shared_value, item_place) = match found_element {
            Ok(found_element) => found_element,
            Err(walk_end) => {
                walk_records::end_walk(record_address);
                (*record_cell).cell_tag = u64::from(UNSET_TAG);
                return match walk_end {
                    walk_records::WalkEnd::LastElement => 0,
                    walk_records::WalkEnd::OtherValue => {
                        keep_walk_warning(walked_item.view_value());
                        0
                    }
                    walk_records::WalkEnd::ArrayFailed(array_failure) => write_failure(array_failure.into()),
                };
            }
        };
        if let Some(shared_value) = shared_value {
            write_item(value_cell, ItemValue::create_shared(shared_value));
            walk_records::settle_last(record_address, walked_item, item_place);
        }
        if !key_cell.is_null()
            && let Some(array_view) = walked_item.view_array()
        {
            let key_item = match array_view.find_place_key(item_place) {
                ArrayKey::WholeNumber(key_number) => {
                    Some(ItemValue::create_number(NumberValue::IntegerNumber(key_number)))
                }
                ArrayKey::TextKey(key_bytes) => ItemValue::create_filled(key_bytes.len(), |text_bytes| {
                    text_bytes.copy_from_slice(key_bytes);
                    key_bytes.len()
                }),
            };
            match key_item {
                Some(key_item) => write_item(key_cell, key_item),
                None => return write_failure(script_memory::find_text_failure()),
            }
        }
    }
    0
}

/// The start of the turns of a `foreach` by reference that only calculate
/// with numbers: 1, with the first element in `plain_cell` and its place in
/// `list_cell`, or 0 for a loop whose turns are the ordinary ones.
///
/// # Safety
/// The cells of a loop [`nphp_start_shared_walk`] started, and one of a
/// temporary number.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_start_plain_walk(
    list_cell: *mut ValueCell,
    walked_cell: *mut ValueCell,
    plain_cell: *mut ValueCell,
) -> u64 {
    // Safety: the caller's promise; a cell is an item's.
    unsafe {
        if value_cells::read_tag(list_cell.add(1)) != INTEGER_TAG {
            return 0;
        }
        let Some(first_item) = walk_records::start_plain_walk(&mut *(walked_cell as *mut ItemValue))
        else {
            return 0;
        };
        write_item(plain_cell, first_item);
        *list_cell = ValueCell {
            cell_payload: 0,
            cell_tag: u64::from(INTEGER_TAG),
        };
    }
    1
}

/// After the last of those turns, whose place is in `list_cell`: its
/// element is the reference in `value_cell`. 0, or the length of the
/// message of why it fails.
///
/// # Safety
/// The cells of a loop [`nphp_start_plain_walk`] started, and its
/// variable's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_end_plain_walk(
    list_cell: *mut ValueCell,
    walked_cell: *mut ValueCell,
    value_cell: *mut ValueCell,
) -> u64 {
    // Safety: the caller's promise; a cell is an item's.
    unsafe {
        let shared_value = walk_records::end_plain_walk(
            (*list_cell.add(1)).cell_payload,
            &mut *(walked_cell as *mut ItemValue),
            (*list_cell).cell_payload as usize,
        );
        let Some(shared_value) = shared_value else {
            return write_failure(script_memory::find_text_failure());
        };
        write_item(value_cell, ItemValue::create_shared(shared_value));
    }
    0
}

/// The end of a `foreach` by reference, by any way out of it.
///
/// # Safety
/// The cells of a loop [`nphp_start_shared_walk`] started.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_end_shared_walk(list_cell: *mut ValueCell) {
    // Safety: the caller's promise; the record's cell has it until the
    // loop ends.
    unsafe {
        let record_cell = list_cell.add(1);
        if value_cells::read_tag(record_cell) == INTEGER_TAG {
            walk_records::end_walk((*record_cell).cell_payload);
            (*record_cell).cell_tag = u64::from(UNSET_TAG);
        }
        release_value(list_cell);
        (*list_cell).cell_tag = u64::from(UNSET_TAG);
    }
}

/// `[..., key => source]`: one more element of the array being made in
/// `target_cell` (`key_cell` null: at the next whole number). 0 (PHP's
/// warnings for it are kept), or the length of the message of why it fails.
///
/// # Safety
/// The target is a cell with an array; the others have values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_add_element(
    target_cell: *mut ValueCell,
    key_cell: *const ValueCell,
    source_cell: *const ValueCell,
) -> u64 {
    // Safety: the caller's promise; a cell is an item's. The array has the
    // value's bytes, and that is one use more of its block, when it has
    // one; the other way counts its own when nothing was done here.
    unsafe {
        let source_item = source_cell as *const ItemValue;
        if !key_cell.is_null()
            && let Some(array_value) = (*(target_cell as *mut ItemValue)).find_array_mut()
        {
            let key_item = &*(key_cell as *const ItemValue);
            match array_value.add_plain_key(key_item, source_item.read()) {
                Ok(()) if (*source_item).is_block() => return count_added_block(source_cell),
                Ok(()) => return 0,
                Err(item_value) => core::mem::forget(item_value),
            }
        }
        add_any_element(target_cell, key_cell, source_cell)
    }
}

/// Counts the use of a value's block that a copy of its bytes is. 0, which
/// [`nphp_add_element`] gives.
///
/// # Safety
/// The cell has a value.
#[inline(never)]
unsafe extern "C" fn count_added_block(source_cell: *const ValueCell) -> u64 {
    // Safety: the caller's promise; the array has the copy already.
    core::mem::forget(unsafe { ItemValue::copy_from(source_cell) });
    0
}

/// [`nphp_add_element`] of any key and value.
///
/// # Safety
/// As [`nphp_add_element`]'s.
#[inline(never)]
unsafe extern "C" fn add_any_element(
    target_cell: *mut ValueCell,
    key_cell: *const ValueCell,
    source_cell: *const ValueCell,
) -> u64 {
    // Safety: the caller's promise; a cell is an item's.
    unsafe {
        let Some(array_value) = (*(target_cell as *mut ItemValue)).find_array_mut() else {
            return 0;
        };
        let item_value = ItemValue::copy_from(source_cell);
        let add_result = if key_cell.is_null() {
            array_value.append_item(item_value).map_err(OperationFailure::from)
        } else {
            let notice_list = NoticeList::default();
            let found_key = value_rules::find_array_key(
                view_cell(key_cell),
                value_rules::KeyUse::PlainKey,
                &notice_list,
            );
            keep_notices(&notice_list);
            found_key.and_then(|array_key| {
                array_value
                    .set_item(
                        array_key,
                        || {
                            if value_cells::read_tag(key_cell) == TEXT_TAG {
                                let text_block = (*key_cell).cell_payload as *mut TextBlock;
                                return Some(KeyBlock::share_key(text_block));
                            }
                            KeyText::create_text(b"")
                        },
                        item_value,
                    )
                    .map_err(OperationFailure::from)
            })
        };
        add_result.map_or_else(write_failure, |_| 0)
    }
}

/// `[..., ...source]`: the source's elements in the array being made in
/// `target_cell`, which is of the values of a call when `use_number` is odd;
/// its half is how many elements are written after. 0, or the length of the message
/// of why it fails.
///
/// # Safety
/// The target is a cell with an array; the source has a value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_spread_array(
    target_cell: *mut ValueCell,
    source_cell: *const ValueCell,
    use_number: u64,
) -> u64 {
    // Safety: the caller's promise; a cell is an item's.
    unsafe {
        let Some(array_value) = (*(target_cell as *mut ItemValue)).find_array_mut() else {
            return 0;
        };
        let value_rules::ValueView::ArrayItems(source_view) = view_cell(source_cell) else {
            return write_failure(OperationFailure::NotUnpacked(
                value_rules::find_given_name(view_cell(source_cell)),
                use_number & 1 != 0,
            ));
        };
        let add_result = if use_number & 1 != 0 && source_view.has_references() {
            array_value.add_arguments(source_view)
        } else {
            array_value.add_spread(source_view, (use_number >> 1) as usize)
        };
        add_result.map_or_else(|array_failure| write_failure(array_failure.into()), |_| 0)
    }
}

/// The element at `place_index` of the array being made in `target_cell`, a
/// copy of a constant: 0, or the length of the message of why it fails.
///
/// # Safety
/// The target is a cell with an array that has the place; the source has a
/// value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_set_place(
    target_cell: *mut ValueCell,
    place_index: u64,
    source_cell: *const ValueCell,
) -> u64 {
    // Safety: the caller's promise; a cell is an item's.
    unsafe {
        let Some(array_value) = (*(target_cell as *mut ItemValue)).find_array_mut() else {
            return 0;
        };
        array_value
            .replace_item(place_index as usize, ItemValue::copy_from(source_cell))
            .map_or_else(|array_failure| write_failure(array_failure.into()), |_| 0)
    }
}

/// Moves the array at a place of the one in `kept_cell` to `target_cell`
/// ([`ArrayValue::take_inner_array`]); `null` there when it can't.
///
/// # Safety
/// Both are cells.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_take_inner_array(
    target_cell: *mut ValueCell,
    kept_cell: *mut ValueCell,
    place_index: u64,
) {
    // Safety: the caller's promise; a cell is an item's.
    unsafe {
        let inner_item = (*(kept_cell as *mut ItemValue))
            .find_array_mut()
            .and_then(|kept_array| kept_array.take_inner_array(place_index as usize))
            .map_or(ItemValue::NULL_VALUE, ItemValue::create_array);
        (*(target_cell as *mut ItemValue)).write_over(inner_item);
    }
}

/// Makes the array of `kept_cell` ready to be written over as a new copy
/// of the array written in the script at `written_block`: its block's
/// address, when nothing else uses it and it has that array's keys at the
/// same places and no other, with the values written in the script back
/// in their places and `null` in those of `filled_places` (a bit each),
/// which the program writes next. 0, with nothing done, for any other
/// cell: the program then takes a copy of the array as it is written.
///
/// # Safety
/// `kept_cell` is a cell; the address is that of a live array.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_refill_array(
    kept_cell: *mut ValueCell,
    written_block: u64,
    filled_places: u64,
) -> u64 {
    // Safety: the caller's promise; a cell is an item's.
    unsafe {
        let written_view = ArrayView::from_address(written_block);
        let place_count = written_view.count_places();
        if place_count > 64 || (place_count < 64 && filled_places >> place_count != 0) {
            return 0;
        }
        let Some(kept_array) = (*(kept_cell as *mut ItemValue)).find_array_mut() else {
            return 0;
        };
        let Some(kept_items) = kept_array.find_refilled_items(written_view) else {
            return 0;
        };
        for (place_index, kept_item) in kept_items.iter_mut().enumerate() {
            if filled_places >> place_index & 1 != 0 {
                kept_item.write_over(ItemValue::NULL_VALUE);
            } else if let Some(written_item) = written_view.find_place_value(place_index) {
                kept_item.write_over(written_item.clone());
            }
        }
        (*kept_cell).cell_payload
    }
}

/// `$kept = <$source with $stored at $key>`, written over the array
/// `kept_cell` holds: 1 when nothing else uses that array and it has the
/// keys of the source at the same places and no other (as after an
/// earlier turn of the same statement), and the key is one of them. No
/// block is asked for and none given back. 0, with nothing done, for
/// anything else: the program then copies, writes and moves as written.
///
/// # Safety
/// All are cells.
#[inline(never)]
unsafe fn write_changed_copy(
    kept_cell: *mut ValueCell,
    source_cell: *const ValueCell,
    stored_cell: *const ValueCell,
    array_key: ArrayKey<'_>,
) -> u64 {
    // Safety: the caller's promise; a cell is an item's.
    unsafe {
        // A variable with no value gives PHP's warning.
        if value_cells::read_tag(source_cell) != ARRAY_TAG
            || value_cells::read_tag(stored_cell) == UNSET_TAG
        {
            return 0;
        }
        let source_view = ArrayView::from_address((*source_cell).cell_payload);
        // A key the array has not is a new element.
        let Some(changed_place) = source_view.find_key_place(array_key) else {
            return 0;
        };
        let Some(kept_array) = (*(kept_cell as *mut ItemValue)).find_array_mut() else {
            return 0;
        };
        let Some(kept_items) = kept_array.find_refilled_items(source_view) else {
            return 0;
        };
        // As many places in both, each with a value.
        for (kept_item, source_item) in kept_items.iter_mut().zip(source_view.read_place_items()) {
            if kept_item.is_block() || source_item.is_block() {
                copy_cell(
                    core::ptr::from_mut(kept_item).cast(),
                    core::ptr::from_ref(source_item).cast(),
                );
            } else {
                // Neither is counted: the bytes, as they are.
                core::ptr::copy_nonoverlapping(source_item, kept_item, 1);
            }
        }
        if let Some(changed_item) = kept_items.get_mut(changed_place) {
            copy_cell(core::ptr::from_mut(changed_item).cast(), stored_cell);
        }
        1
    }
}

/// [`write_changed_copy`] with the key in a cell: a whole number or a
/// string, as any other key may give a message.
///
/// # Safety
/// All are cells.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_write_changed_copy(
    kept_cell: *mut ValueCell,
    source_cell: *const ValueCell,
    stored_cell: *const ValueCell,
    key_cell: *const ValueCell,
) -> u64 {
    // Safety: the caller's promise.
    unsafe {
        let array_key = match view_cell(key_cell) {
            value_rules::ValueView::IntegerNumber(key_number) => ArrayKey::WholeNumber(key_number),
            value_rules::ValueView::TextBytes(key_bytes) => value_rules::find_text_key(key_bytes),
            _ => return 0,
        };
        write_changed_copy(kept_cell, source_cell, stored_cell, array_key)
    }
}

/// [`write_changed_copy`] with a whole number written in the script as
/// the key.
///
/// # Safety
/// The first three are cells.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_write_changed_number(
    kept_cell: *mut ValueCell,
    source_cell: *const ValueCell,
    stored_cell: *const ValueCell,
    key_number: i64,
) -> u64 {
    // Safety: the caller's promise.
    unsafe {
        write_changed_copy(kept_cell, source_cell, stored_cell, ArrayKey::WholeNumber(key_number))
    }
}

/// The address of the element with this key of the array at `block_address`,
/// or 0.
///
/// # Safety
/// The address is that of a live array.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_find_number_item(block_address: u64, key_number: i64) -> u64 {
    // Safety: the caller's promise.
    let array_view = unsafe { ArrayView::from_address(block_address) };
    find_item_address(array_view, ArrayKey::WholeNumber(key_number))
}

/// As [`nphp_find_number_item`], for a string.
///
/// # Safety
/// As there, and `text_block` is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_find_text_item(block_address: u64, text_block: *mut TextBlock) -> u64 {
    // Safety: the caller's promise.
    unsafe {
        let key_bytes = core::slice::from_raw_parts(
            text_heap::find_text_bytes(text_block),
            (*text_block).text_length as usize,
        );
        // A key found where one like it was found last: no table has a
        // whole number's string as a key, so nothing else is looked at.
        if let Some(item_value) = ArrayView::from_address(block_address).find_hinted_text(ByteKey::create_key(key_bytes))
        {
            return item_value.find_cell() as u64;
        }
        find_text_item_slowly(block_address, text_block)
    }
}

/// [`nphp_find_text_item`] by the key's hash, or as the whole number the
/// string is.
///
/// # Safety
/// As [`nphp_find_text_item`].
#[inline(never)]
unsafe fn find_text_item_slowly(block_address: u64, text_block: *mut TextBlock) -> u64 {
    // Safety: the caller's promise.
    unsafe {
        let key_bytes = core::slice::from_raw_parts(
            text_heap::find_text_bytes(text_block),
            (*text_block).text_length as usize,
        );
        let array_view = ArrayView::from_address(block_address);
        if let Some(key_word) = ItemValue::read_block_word(text_block) {
            return array_view
                .find_packed_text(key_word, key_bytes)
                .map_or(0, |item_value| item_value.find_cell() as u64);
        }
        match value_rules::find_text_key(key_bytes) {
            ArrayKey::TextKey(key_bytes) => array_view
                .find_text_quickly(key_bytes)
                .map_or(0, |item_value| item_value.find_cell() as u64),
            array_key => find_item_address(array_view, array_key),
        }
    }
}

/// Whether the array at `block_address` has the whole number as a key: 1 or
/// 0 (`array_key_exists`).
///
/// # Safety
/// The address is that of a live array.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_has_number_key(block_address: u64, key_number: i64) -> u64 {
    // Safety: the caller's promise.
    let array_view = unsafe { ArrayView::from_address(block_address) };
    u64::from(array_view.has_whole_key(key_number))
}

/// Whether the array at `block_address` has the string as a key: 1 or 0.
///
/// # Safety
/// As [`nphp_find_text_item`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_has_text_key(block_address: u64, text_block: *mut TextBlock) -> u64 {
    // Safety: the caller's promise.
    unsafe {
        match ItemValue::read_block_word(text_block) {
            Some(key_word) => u64::from(ArrayView::from_address(block_address).has_word_key(key_word)),
            None => u64::from(nphp_find_text_item(block_address, text_block) != 0),
        }
    }
}

/// As [`nphp_find_text_item`], for a string written in the script that is no
/// whole number: the place found is kept in `place_hint`, where the
/// compiled code looks first the next time.
///
/// # Safety
/// As there; the hint is 4 bytes of the program's memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_find_written_item(
    block_address: u64,
    text_block: *mut TextBlock,
    place_hint: *mut u32,
) -> u64 {
    // Safety: the caller's promise.
    unsafe {
        let key_bytes = core::slice::from_raw_parts(
            text_heap::find_text_bytes(text_block),
            (*text_block).text_length as usize,
        );
        let array_view = ArrayView::from_address(block_address);
        // No string is a key of a list, or of a table of whole numbers.
        if array_view.lacks_text_keys() {
            return 0;
        }
        let Some(place_index) = array_view.find_key_place(ArrayKey::TextKey(key_bytes)) else {
            return 0;
        };
        *place_hint = place_index as u32;
        array_view
            .find_place_value(place_index)
            .map_or(0, |item_value| item_value.find_cell() as u64)
    }
}

/// The address of the element with a key, a whole number or (`is_text` not 0)
/// a string's block, for a value to be written there: `null` when it is new,
/// in an array the cell alone has. An array is made of a cell with no
/// value or `null`. 0, with the general way left to say why, for any
/// other cell, and past a memory limit.
///
/// # Safety
/// `container_cell` is a cell, and a string's block is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_open_item(
    container_cell: *mut ValueCell,
    key_payload: u64,
    is_text: u64,
) -> u64 {
    // Safety: the caller's promise.
    unsafe {
        let container_tag = value_cells::read_tag(container_cell);
        // A whole number in a table of the cell's own: one walk, or none
        // in a table of a few places.
        if is_text == 0
            && container_tag == ARRAY_TAG
            && let Some(item_address) = (*(container_cell as *mut ArrayValue))
                .open_number_item(key_payload as i64)
        {
            return (*item_address.as_ptr()).find_cell_mut() as u64;
        }
        if is_text != 0 && container_tag == ARRAY_TAG {
            return open_text_item(container_cell, key_payload);
        }
        // An array of this key alone, made and freed before: taken as it
        // was kept, when the key is the very string. The cell holds
        // nothing to let go of.
        if (container_tag == UNSET_TAG || container_tag == NULL_TAG) && is_text != 0 {
            let text_block = key_payload as *mut TextBlock;
            if let Ok(kept_array) = ArrayValue::create_from_kept(
                KeyBlock::find_key_word(text_block),
                ItemValue::NULL_VALUE,
            ) {
                let block_address = kept_array.into_address();
                *container_cell = ValueCell {
                    cell_payload: block_address,
                    cell_tag: u64::from(ARRAY_TAG),
                };
                return block_address + crate::array_blocks::ARRAY_HEADER_SIZE as u64;
            }
        }
        open_item_slowly(container_cell, key_payload, is_text)
    }
}

/// [`nphp_open_item`] for a string in a cell that holds an array. A
/// string that is no whole number (none starts with any other byte than
/// a digit or `-`) in a table of the cell's own is found where it was
/// found last, or by its hash once, and added when it isn't there.
///
/// # Safety
/// As [`nphp_open_item`]; the cell holds an array and the key is a string.
#[inline(never)]
unsafe fn open_text_item(container_cell: *mut ValueCell, key_payload: u64) -> u64 {
    // Safety: the caller's promise; a cell is an item's.
    unsafe {
        let text_block = key_payload as *mut TextBlock;
        let key_bytes = core::slice::from_raw_parts(
            text_heap::find_text_bytes(text_block),
            (*text_block).text_length as usize,
        );
        let array_value = &mut *(container_cell as *mut ArrayValue);
        if array_value.is_unshared()
            && let Some(item_value) = array_value.find_view().find_hinted_text(ByteKey::create_key(key_bytes))
        {
            return item_value.find_cell() as u64;
        }
        open_text_slowly(container_cell, key_payload)
    }
}

/// [`open_text_item`] by the key's hash.
///
/// # Safety
/// As [`open_text_item`].
#[inline(never)]
unsafe fn open_text_slowly(container_cell: *mut ValueCell, key_payload: u64) -> u64 {
    // Safety: the caller's promise; a cell is an item's.
    unsafe {
        let text_block = key_payload as *mut TextBlock;
        let key_bytes = core::slice::from_raw_parts(
            text_heap::find_text_bytes(text_block),
            (*text_block).text_length as usize,
        );
        let array_value = &mut *(container_cell as *mut ArrayValue);
        if let Some(&first_byte) = key_bytes.first()
            && !first_byte.is_ascii_digit()
            && first_byte != b'-'
            && let Some(found_item) = array_value.search_own_text(ByteKey::create_key(key_bytes))
        {
            let item_address = match found_item {
                Ok(item_address) => item_address.as_ptr(),
                // With what the search knows of the key: no second hash
                // and no second walk.
                Err(missed_key) => match array_value.add_missed_text(
                    missed_key,
                    KeyBlock::share_key(text_block),
                    ItemValue::NULL_VALUE,
                ) {
                    Ok(item_address) => item_address.as_ptr(),
                    Err((key_text, item_value)) => {
                        let Ok(place_index) = array_value.insert_item(
                            ArrayKey::TextKey(key_bytes),
                            Some(key_text),
                            item_value,
                        ) else {
                            return 0;
                        };
                        array_value.find_place_mut(place_index) as *mut ItemValue
                    }
                },
            };
            return (*item_address).find_cell_mut() as u64;
        }
        open_item_slowly(container_cell, key_payload, 1)
    }
}

/// [`nphp_open_item`] for all it does not do at once.
///
/// # Safety
/// As [`nphp_open_item`].
#[inline(never)]
unsafe fn open_item_slowly(container_cell: *mut ValueCell, key_payload: u64, is_text: u64) -> u64 {
    // Safety: the caller's promise; a cell is an item's.
    unsafe {
        let container_tag = value_cells::read_tag(container_cell);
        let text_block = key_payload as *mut TextBlock;
        if container_tag == UNSET_TAG || container_tag == NULL_TAG {
            let empty_item = ItemValue::create_array(ArrayValue::create_empty());
            write_item(container_cell, empty_item);
        }
        let Some(array_value) = (*(container_cell as *mut ItemValue)).find_array_mut() else {
            return 0;
        };
        // A whole number in a table of the cell's own: one walk.
        if is_text == 0
            && let Some(item_address) = array_value.open_number_item(key_payload as i64)
        {
            return (*item_address.as_ptr()).find_cell_mut() as u64;
        }
        let array_key = if is_text == 0 {
            ArrayKey::WholeNumber(key_payload as i64)
        } else {
            value_rules::find_text_key(core::slice::from_raw_parts(
                text_heap::find_text_bytes(text_block),
                (*text_block).text_length as usize,
            ))
        };
        let place_index = match array_value.find_own_place(array_key) {
            Ok(Some(place_index)) => place_index,
            Ok(None) => {
                let key_text = match array_key {
                    ArrayKey::WholeNumber(_) => None,
                    ArrayKey::TextKey(_) => Some(KeyBlock::share_key(text_block)),
                };
                match array_value.insert_item(array_key, key_text, ItemValue::NULL_VALUE) {
                    Ok(place_index) => place_index,
                    Err(_) => return 0,
                }
            }
            Err(_) => return 0,
        };
        array_value.find_place_mut(place_index).find_cell_mut() as u64
    }
}

/// Makes the cell's array one of its own, with room for `[] = ...`, or an
/// array of a cell with no value or `null`: its block's address; 0 when it
/// is no list, and past a memory limit.
///
/// # Safety
/// `container_cell` is a cell.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_make_list_room(container_cell: *mut ValueCell) -> u64 {
    // Safety: the caller's promise; a cell is an item's.
    unsafe {
        let container_tag = value_cells::read_tag(container_cell);
        if container_tag == UNSET_TAG || container_tag == NULL_TAG {
            // The cell holds nothing to let go of.
            let Some(new_array) = ArrayValue::create_list_room() else {
                return 0;
            };
            let block_address = new_array.into_address();
            *container_cell = ValueCell {
                cell_payload: block_address,
                cell_tag: u64::from(ARRAY_TAG),
            };
            return block_address;
        }
        let has_room = (*(container_cell as *mut ItemValue))
            .find_array_mut()
            .is_some_and(|array_value| array_value.make_next_room());
        if has_room { (*container_cell).cell_payload } else { 0 }
    }
}

/// The longest string written in the script that [`nphp_find_joined_item`]
/// joins a number to.
pub const MOST_JOINED_KEY: usize = 24;

/// The element whose key is the string written in the script at
/// `left_record` joined with a whole number, in the array at
/// `block_address`: its address, or 0. No string is made. The record is
/// the string's length in 8 bytes, then [`MOST_JOINED_KEY`] bytes that
/// begin with the string; the string has a byte at least and begins with
/// no digit and no `-`, so the key is never a whole number.
///
/// # Safety
/// The address is that of a live array; the record is such a one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_find_joined_item(
    block_address: u64,
    left_record: *const u64,
    right_number: i64,
) -> u64 {
    // Safety: the caller's promise.
    let array_view = unsafe { ArrayView::from_address(block_address) };
    if array_view.has_number_keys() {
        return 0;
    }
    // A key the table has in its own 8 bytes, of a number of four digits at
    // most: with nothing for the processor to guess about how many.
    // Safety: the caller's promise; bytes of 0 follow the string's.
    let (left_length, left_word) =
        unsafe { (*left_record as usize, *left_record.add(1)) };
    if left_length < key_texts::MOST_PACKED_KEY
        && let Some((number_size, sign_count)) = split_short_number(right_number)
    {
        let (digit_bytes, digit_count) = value_rules::pack_short_number(number_size);
        let digit_start = left_length + sign_count;
        let text_length = digit_start + digit_count;
        if text_length <= key_texts::MOST_PACKED_KEY {
            let sign_word = (sign_count as u64 * u64::from(b'-')) << (8 * left_length);
            let digit_word = u64::from(u32::from_le_bytes(digit_bytes)) << (8 * digit_start);
            let text_word = left_word | sign_word | digit_word;
            let key_word = key_texts::join_key_word(text_word, text_length);
            return array_view
                .find_word_quickly(key_word)
                .map_or(0, |item_value| item_value.find_cell() as u64);
        }
    }
    find_long_joined(array_view, left_record, right_number)
}

/// [`nphp_find_joined_item`] of a longer key.
#[inline(never)]
fn find_long_joined(array_view: ArrayView<'_>, left_record: *const u64, right_number: i64) -> u64 {
    let mut key_bytes = [0u8; MOST_JOINED_KEY + 20];
    // Safety: the caller's promise; the room is longer than the record's
    // bytes.
    let left_length = unsafe {
        core::ptr::copy_nonoverlapping(
            left_record.add(1) as *const [u8; MOST_JOINED_KEY],
            key_bytes.as_mut_ptr() as *mut [u8; MOST_JOINED_KEY],
            1,
        );
        (*left_record as usize).min(MOST_JOINED_KEY)
    };
    let digit_start = left_length + usize::from(right_number < 0);
    let left_number = right_number.unsigned_abs();
    let mut digit_count = 1;
    let mut digit_limit = 10;
    while left_number >= digit_limit && digit_count < 20 {
        digit_count += 1;
        digit_limit = digit_limit.saturating_mul(10);
    }
    key_bytes[left_length] = b'-';
    let mut left_number = left_number;
    for digit_place in (digit_start..digit_start + digit_count).rev() {
        key_bytes[digit_place] = b'0' + (left_number % 10) as u8;
        left_number /= 10;
    }
    let key_bytes = &key_bytes[..digit_start + digit_count];
    array_view
        .find_text_quickly(key_bytes)
        .map_or(0, |item_value| item_value.find_cell() as u64)
}

/// The four slots a loop of one step on a list names, each as its
/// distance in cells from the loop's counter ([`nphp_append_turns`]).
#[inline(always)]
fn read_turn_offsets(slot_offsets: u64) -> [isize; 4] {
    [0, 16, 32, 48].map(|bit_shift| (slot_offsets >> bit_shift) as i16 as isize)
}

/// Where a loop of one step on a list ends: the number in the slot
/// `limit_offset` cells from the counter, or `limit_number` when it is 0.
/// `None` for a slot that holds no whole number.
///
/// # Safety
/// `key_cell` is a slot, and so is the cell at that distance.
#[inline(always)]
unsafe fn read_turn_limit(
    key_cell: *const ValueCell,
    limit_offset: isize,
    limit_number: i64,
) -> Option<i64> {
    if limit_offset == 0 {
        return Some(limit_number);
    }
    // Safety: the caller's promise.
    unsafe {
        let limit_cell = key_cell.offset(limit_offset);
        (value_cells::read_tag(limit_cell) == INTEGER_TAG).then(|| (*limit_cell).cell_payload as i64)
    }
}

/// Writes a whole number over a temporary value.
///
/// # Safety
/// `target_cell` is a slot.
#[inline(always)]
unsafe fn write_turn_number(target_cell: *mut ValueCell, whole_number: i64) {
    // Safety: the caller's promise; what the slot held is let go of.
    unsafe {
        if value_cells::read_tag(target_cell) >= TEXT_TAG {
            value_cells::release_value(target_cell);
        }
        *target_cell = ValueCell {
            cell_payload: whole_number as u64,
            cell_tag: u64::from(INTEGER_TAG),
        };
    }
}

/// The turns of `for (...; $key < <limit>; $key++) { $list[] = $added +
/// $key; }` that are usual ones, at once: whole numbers, put at the end
/// of a list of the variable's own for as long as it has room. The
/// counter is stepped for each, and the temporary value holds the last
/// sum. 1 when the loop is over; 0, with the turns left for the loop's
/// own code (none done, when nothing was usual), when it is not.
/// `slot_offsets`: where the list, `$added`, the temporary value and the
/// limit are ([`read_turn_offsets`]).
///
/// # Safety
/// `key_cell` is a slot, and so are the cells at those distances.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_append_turns(
    key_cell: *mut ValueCell,
    slot_offsets: u64,
    limit_number: i64,
) -> u64 {
    let [list_offset, added_offset, target_offset, limit_offset] = read_turn_offsets(slot_offsets);
    // Safety: the caller's promise; a cell is an item's.
    unsafe {
        let added_cell = key_cell.offset(added_offset);
        let list_cell = key_cell.offset(list_offset);
        if value_cells::read_tag(key_cell) != INTEGER_TAG
            || value_cells::read_tag(added_cell) != INTEGER_TAG
        {
            return 0;
        }
        let Some(limit_value) = read_turn_limit(key_cell, limit_offset, limit_number) else {
            return 0;
        };
        let key_number = (*key_cell).cell_payload as i64;
        let Some(first_number) = ((*added_cell).cell_payload as i64).checked_add(key_number) else {
            return 0;
        };
        let wanted_count = match limit_value.checked_sub(key_number) {
            Some(wanted_count) if wanted_count > 0 => wanted_count as usize,
            _ => return 0,
        };
        let Some(array_value) = (*(list_cell as *mut ItemValue)).find_array_mut() else {
            return 0;
        };
        let done_count = array_value.append_number_run(first_number, wanted_count);
        if done_count == 0 {
            return 0;
        }
        (*key_cell).cell_payload = (key_number + done_count as i64) as u64;
        write_turn_number(
            key_cell.offset(target_offset),
            first_number + (done_count as i64 - 1),
        );
        u64::from(done_count == wanted_count)
    }
}

/// The turns of `for (...; $key < <limit>; $key++) { $total +=
/// $list[$key]; }` that are usual ones, at once: whole numbers read from
/// a list one after the other, for as long as the total stays one. As
/// [`nphp_append_turns`]; `slot_offsets` names the list, `$total`, the
/// temporary value (which holds the last element read) and the limit.
///
/// # Safety
/// `key_cell` is a slot, and so are the cells at those distances.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_add_turns(
    key_cell: *mut ValueCell,
    slot_offsets: u64,
    limit_number: i64,
) -> u64 {
    let [list_offset, total_offset, target_offset, limit_offset] = read_turn_offsets(slot_offsets);
    // Safety: the caller's promise; the list is not changed while its
    // elements are read.
    unsafe {
        let total_cell = key_cell.offset(total_offset);
        let list_cell = key_cell.offset(list_offset);
        if value_cells::read_tag(key_cell) != INTEGER_TAG
            || value_cells::read_tag(total_cell) != INTEGER_TAG
            || value_cells::read_tag(list_cell) != ARRAY_TAG
        {
            return 0;
        }
        let Some(limit_value) = read_turn_limit(key_cell, limit_offset, limit_number) else {
            return 0;
        };
        let Some(list_items) = ArrayView::from_address((*list_cell).cell_payload).read_list_items()
        else {
            return 0;
        };
        let first_key = (*key_cell).cell_payload as i64;
        if first_key < 0 {
            return 0;
        }
        let end_place = list_items.len().min(limit_value.max(0) as usize);
        let Some(turn_items) = list_items.get(first_key as usize..end_place) else {
            return 0;
        };
        let mut done_count = 0;
        let mut total_number = (*total_cell).cell_payload as i64;
        let mut last_number = 0;
        for turn_item in turn_items {
            let Some(item_number) = turn_item.read_whole() else {
                break;
            };
            let Some(new_total) = total_number.checked_add(item_number) else {
                break;
            };
            total_number = new_total;
            last_number = item_number;
            done_count += 1;
        }
        if done_count == 0 {
            return 0;
        }
        let key_number = first_key + done_count;
        (*key_cell).cell_payload = key_number as u64;
        (*total_cell).cell_payload = total_number as u64;
        write_turn_number(key_cell.offset(target_offset), last_number);
        u64::from(key_number >= limit_value)
    }
}

/// The turns of `foreach ($list as $key => $value) { $total += $value; }`
/// that are usual ones, at once, from the list's next place on: whole
/// numbers of a list, for as long as the total stays one. The body may
/// add the key instead, step a counter by one first, or begin with
/// `if ($value < $limit) { break; }`. Every slot is left as the turns'
/// own code leaves it. 1 when the last of them left the loop by its
/// `break`; 0 when not, with the turns left (all, when nothing was
/// usual) for the loop's own code.
///
/// `slot_offsets`: where the value, the key, the total and the counter
/// are, each as its distance in cells from the list's ([`read_turn_offsets`];
/// 0 for a key or a counter there is none of). `turn_shape`: the limit's
/// distance in its lowest 16 bits (0 for none), then
/// [`WALK_ADDS_KEY`] and [`WALK_STEPS_DOWN`].
///
/// # Safety
/// `list_cell` is the slot of a `foreach` that began, the next its place,
/// and the cells at those distances are slots.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_walk_turns(list_cell: *mut ValueCell, slot_offsets: u64, turn_shape: u64) -> u64 {
    let [value_offset, key_offset, total_offset, count_offset] = read_turn_offsets(slot_offsets);
    let limit_offset = turn_shape as i16 as isize;
    // Safety: the caller's promise; the list is not changed while its
    // elements are read.
    unsafe {
        let place_cell = list_cell.add(1);
        let total_cell = list_cell.offset(total_offset);
        if value_cells::read_tag(list_cell) != ARRAY_TAG
            || value_cells::read_tag(place_cell) != INTEGER_TAG
            || value_cells::read_tag(total_cell) != INTEGER_TAG
        {
            return 0;
        }
        let Some(list_items) = ArrayView::from_address((*list_cell).cell_payload).read_list_items() else {
            return 0;
        };
        let limit_number = if limit_offset == 0 {
            None
        } else {
            let limit_cell = list_cell.offset(limit_offset);
            if value_cells::read_tag(limit_cell) != INTEGER_TAG {
                return 0;
            }
            Some((*limit_cell).cell_payload as i64)
        };
        let count_step: i64 = if turn_shape & WALK_STEPS_DOWN != 0 { -1 } else { 1 };
        let count_cell = list_cell.offset(count_offset);
        if count_offset != 0 {
            // The counter after every turn there can be: a whole number,
            // or none of the turns run here.
            let stays_whole = value_cells::read_tag(count_cell) == INTEGER_TAG
                && ((*count_cell).cell_payload as i64)
                    .checked_add(count_step * list_items.len() as i64)
                    .is_some();
            if !stays_whole {
                return 0;
            }
        }
        let first_place = (*place_cell).cell_payload as usize;
        let mut place_index = first_place;
        let mut total_number = (*total_cell).cell_payload as i64;
        let mut last_number = 0;
        let mut is_left = false;
        while let Some(list_item) = list_items.get(place_index)
            && let Some(item_number) = list_item.read_whole()
        {
            if let Some(limit_number) = limit_number
                && item_number < limit_number
            {
                // The element is walked to, and the loop left.
                last_number = item_number;
                place_index += 1;
                is_left = true;
                break;
            }
            let added_number = if turn_shape & WALK_ADDS_KEY != 0 {
                place_index as i64
            } else {
                item_number
            };
            let Some(new_total) = total_number.checked_add(added_number) else {
                break;
            };
            total_number = new_total;
            last_number = item_number;
            place_index += 1;
        }
        let turn_count = place_index - first_place;
        if turn_count == 0 {
            return 0;
        }
        (*place_cell).cell_payload = place_index as u64;
        (*total_cell).cell_payload = total_number as u64;
        write_turn_number(list_cell.offset(value_offset), last_number);
        if key_offset != 0 {
            write_turn_number(list_cell.offset(key_offset), place_index as i64 - 1);
        }
        if count_offset != 0 {
            // As many steps as turns: checked above for the most there are.
            (*count_cell).cell_payload = ((*count_cell).cell_payload as i64 + count_step * turn_count as i64) as u64;
        }
        u64::from(is_left)
    }
}

/// Writes a short key a table keeps itself, its word as the table has it
/// ([`key_texts`]), over a cell as a string: over the string there, when
/// it can be, or a new one. `key_place` is where the element after it is
/// in its table. 0, or as [`nphp_join_values`] past a memory limit.
///
/// # Safety
/// `target_cell` is a cell, and `key_word` the word of a packed key.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_write_key(target_cell: *mut ValueCell, key_word: u64, key_place: usize) -> u64 {
    let key_text = key_texts::KeyText::hold_packed(key_word);
    // Safety: the caller's promise; the tag says the payload is a live
    // block, whose string is let go of.
    unsafe {
        if let Some(kept_block) = key_texts::share_kept_key(key_place, key_word) {
            write_item(target_cell, ItemValue::take_cell(kept_block.into_cell()));
            return 0;
        }
        if value_cells::read_tag(target_cell) == TEXT_TAG {
            let key_bytes = key_text.find_bytes();
            let text_block = text_heap::reuse_text(
                find_heap_state(),
                (*target_cell).cell_payload as *mut TextBlock,
                key_bytes.len() as u64,
            );
            if !text_block.is_null() {
                runtime_support::copy_text_part(
                    text_heap::find_text_bytes(text_block),
                    key_bytes.as_ptr(),
                    key_bytes.len(),
                );
                return 0;
            }
        }
        let (key_number, key_length) = (key_word >> 8, key_text.find_bytes().len());
        match array_items::KeyBlock::create_packed(key_number, key_length) {
            Some(key_block) => {
                write_item(target_cell, ItemValue::take_cell(key_block.into_cell()));
                0
            }
            None => write_failure(array_blocks::ArrayFailure::MemoryShortage.into()),
        }
    }
}

/// `$list = []` for the list of a cell, when it is the cell's own and
/// small: 1, with its values let go of and its room kept
/// ([`ArrayValue::empty_list`]). 0, with nothing done, for any other cell.
///
/// # Safety
/// `list_cell` is a cell.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_empty_list(list_cell: *mut ValueCell) -> u64 {
    // Safety: the caller's promise; a cell is an item's.
    unsafe {
        u64::from(
            (*(list_cell as *mut ItemValue))
                .find_array_mut()
                .is_some_and(ArrayValue::empty_list),
        )
    }
}

/// `$list = [1, 2]`, an array written in the script, for the list of a
/// cell ([`ArrayValue::refill_list`]): 1, or 0 with nothing done.
///
/// # Safety
/// Both are cells, the second one of an array.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_refill_list(
    list_cell: *mut ValueCell,
    written_cell: *const ValueCell,
) -> u64 {
    // Safety: the caller's promise; a cell is an item's.
    unsafe {
        let written_view = ArrayView::from_address((*written_cell).cell_payload);
        u64::from(
            (*(list_cell as *mut ItemValue))
                .find_array_mut()
                .is_some_and(|array_value| array_value.refill_list(written_view)),
        )
    }
}

fn find_item_address(array_view: ArrayView<'_>, array_key: ArrayKey<'_>) -> u64 {
    array_view
        .find_item(array_key)
        .map_or(0, |item_value| item_value.find_cell() as u64)
}

/// `unset` of the element with a key, a whole number or (`is_text`) a
/// string's block, of an array with one use.
///
/// # Safety
/// The addresses are those of a live array and, for a string, of a live
/// block.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_remove_own_item(
    block_address: u64,
    key_payload: u64,
    is_text: u64,
) -> u64 {
    // Safety: the caller's promise. The use of the array stays the
    // cell's, and an array of its own is changed where it is.
    unsafe {
        let mut array_value = core::mem::ManuallyDrop::new(ArrayValue::from_address(block_address));
        // A list with more room than PHP has for it may move.
        if array_value.exceeds_php_room() {
            return 1;
        }
        let array_key = if is_text == 0 {
            if array_value.remove_number_item(key_payload as i64) {
                return 0;
            }
            ArrayKey::WholeNumber(key_payload as i64)
        } else {
            let text_block = key_payload as *mut TextBlock;
            match value_rules::find_text_key(core::slice::from_raw_parts(
                text_heap::find_text_bytes(text_block),
                (*text_block).text_length as usize,
            )) {
                ArrayKey::TextKey(key_bytes)
                    if array_value.remove_text_item(ByteKey::create_key(key_bytes)) =>
                {
                    return 0;
                }
                array_key => array_key,
            }
        };
        let _ = array_value.remove_item(array_key);
    }
    0
}

/// `count(source)` of a value that is no array (`is_size_name`: called as
/// `sizeof`): the length of the message of why it fails.
///
/// # Safety
/// The source is a cell with a value.
#[cold]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_refuse_count(source_cell: *const ValueCell, is_size_name: u64) -> u64 {
    let function_number = if is_size_name == 0 {
        value_rules::COUNT_FUNCTION
    } else {
        value_rules::SIZE_FUNCTION
    };
    // Safety: the caller's promise.
    let source_view = unsafe { view_cell(source_cell) };
    match value_rules::count_items(function_number, source_view, None, &NoticeList::default()) {
        Err(value_rules::FunctionFailure::OperationFailed(operation_failure)) => {
            write_failure(operation_failure)
        }
        _ => 0,
    }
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
    let cast_kind = value_rules::CastKind::find_cast(cast_number as u8);
    let source_tag = value_cells::read_tag(source_cell);
    // `(int) '12 pieces'` and `(string) 12`, which say nothing.
    if source_tag == TEXT_TAG && cast_kind == value_rules::CastKind::IntegerNumber {
        // Safety: the tag says it is text; the view is not used any more
        // once the number is read.
        unsafe {
            if let value_rules::ValueView::TextBytes(text_bytes) = view_cell(source_cell)
                && let Some(whole_number) = value_rules::read_first_digits(text_bytes)
            {
                write_number(target_cell, NumberValue::IntegerNumber(whole_number));
                return 0;
            }
        }
    } else if source_tag == INTEGER_TAG && cast_kind == value_rules::CastKind::TextBytes {
        // Safety: the caller's promise, and the tag.
        let whole_number = unsafe { (*source_cell).cell_payload } as i64;
        if let long_number @ 0..100_000_000 = whole_number {
            // Safety: the target is a cell.
            return unsafe { write_number_text(target_cell, long_number as u32) };
        }
        // Safety: the target is a cell.
        return unsafe { write_integer_text(target_cell, whole_number) };
    }
    // Safety: the caller's promise.
    unsafe { cast_any_value(target_cell, source_cell, cast_kind) }
}

/// A cell's value: the digits of a whole number of any length. Apart from
/// [`nphp_cast_value`], which so takes no room on the stack.
///
/// # Safety
/// `target_cell` is a cell of the program's memory.
#[inline(never)]
unsafe fn write_integer_text(target_cell: *mut ValueCell, whole_number: i64) -> u64 {
    let mut integer_buffer = [0; 20];
    let number_text = value_rules::format_integer(whole_number, &mut integer_buffer);
    // Safety: the text is in the buffer, not in the target.
    unsafe { write_joined_text(target_cell, &[number_text], number_text.len(), false) }
}

/// Puts the digits of a number below 100,000,000 in a cell, as
/// [`write_joined_text`] puts a string there.
///
/// # Safety
/// `target_cell` is a cell.
#[inline(always)]
unsafe fn write_number_text(target_cell: *mut ValueCell, long_number: u32) -> u64 {
    let (digit_items, digit_count) = value_rules::pack_long_number(long_number);
    let heap_state = find_heap_state();
    // Safety: the tag says whether the payload is a live block, whose bytes
    // are written over only when nothing else uses it.
    unsafe {
        let mut text_block = core::ptr::null_mut();
        if value_cells::read_tag(target_cell) == TEXT_TAG {
            text_block = text_heap::reuse_text(
                heap_state,
                (*target_cell).cell_payload as *mut TextBlock,
                digit_count as u64,
            );
        }
        if text_block.is_null() {
            text_block = text_heap::allocate_text(heap_state, digit_count as u64);
            if text_block.is_null() {
                return write_failure(crate::script_memory::find_text_failure());
            }
            release_value(target_cell);
            (*target_cell) = ValueCell {
                cell_payload: text_block as u64,
                cell_tag: u64::from(TEXT_TAG),
            };
        }
        write_last_digits(text_block, 0, digit_items.to_le_bytes(), digit_count);
    }
    0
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
    if cast_kind == value_rules::CastKind::OwnKey {
        // Safety: the caller's promise.
        unsafe {
            if value_cells::read_tag(source_cell) == FALSE_TAG {
                write_item(
                    target_cell,
                    ItemValue::create_array(ArrayValue::create_empty()),
                );
            } else {
                copy_cell(target_cell, source_cell);
            }
        }
        return 0;
    }
    if cast_kind == value_rules::CastKind::ArrayItems {
        // Safety: the caller's promise; the source is copied before the
        // target, which may be it, lets go of its value.
        return unsafe {
            let source_item = ItemValue::copy_from(source_cell);
            let array_item = match source_item.take_array() {
                Ok(array_value) => Some(array_value),
                Err(other_item) => array_paths::cast_to_array(other_item),
            };
            match array_item {
                Some(array_value) => {
                    write_item(target_cell, ItemValue::create_array(array_value));
                    0
                }
                None => write_failure(array_blocks::ArrayFailure::MemoryShortage.into()),
            }
        };
    }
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

/// `$text[key] = source`, in the cell `container_cell`; what is written
/// goes to `result_cell`, unless it is null. 0 (PHP's warnings for it are
/// kept), or the length of the message of why it fails. `name_record`: the
/// names of the key's and the source's variables: their two lengths (4
/// bytes each), then their bytes.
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
    // Nearly always: a character the string has, changed where it is.
    if value_cells::read_tag(container_cell) == TEXT_TAG
        && result_cell.is_null()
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
                && byte_offset < u64::from((*text_block).text_length)
                && (*source_block).text_length == 1
            {
                *text_heap::find_text_bytes(text_block).add(byte_offset as usize) =
                    *text_heap::find_text_bytes(source_block);
                return 0;
            }
        }
    }
    if value_cells::read_tag(container_cell) == ARRAY_TAG {
        // Safety: the caller's promise, and the tag.
        return unsafe {
            write_array_item(result_cell, container_cell, key_cell, source_cell, name_record)
        };
    }
    // Safety: the caller's promise.
    unsafe { write_other_offset(result_cell, container_cell, key_cell, source_cell, name_record) }
}

/// [`nphp_write_offset`] of an array: an element of an array this cell
/// alone has, at a key it has, is written at once. Apart from it, so that a
/// character needs nothing saved.
///
/// # Safety
/// As [`nphp_write_offset`]; the container holds an array.
#[inline(never)]
unsafe fn write_array_item(
    result_cell: *mut ValueCell,
    container_cell: *mut ValueCell,
    key_cell: *const ValueCell,
    source_cell: *const ValueCell,
    name_record: *const u8,
) -> u64 {
    // Safety: the tags say what the payloads are.
    unsafe {
        if result_cell.is_null()
            && value_cells::read_tag(key_cell) == INTEGER_TAG
            && value_cells::read_tag(source_cell) != UNSET_TAG
            && let Some(array_value) = (*(container_cell as *mut ItemValue)).find_array_mut()
            && array_value.is_unshared()
            && let Some(place_index) = array_value
                .find_view()
                .find_key_place(ArrayKey::WholeNumber((*key_cell).cell_payload as i64))
        {
            let new_item = ItemValue::copy_from(source_cell);
            *array_value.find_place_mut(place_index) = new_item;
            return 0;
        }
        write_other_offset(result_cell, container_cell, key_cell, source_cell, name_record)
    }
}

/// [`nphp_write_offset`] for the rest.
///
/// # Safety
/// As there.
#[inline(never)]
unsafe fn write_other_offset(
    result_cell: *mut ValueCell,
    container_cell: *mut ValueCell,
    key_cell: *const ValueCell,
    source_cell: *const ValueCell,
    name_record: *const u8,
) -> u64 {
    let mut path_reader = CellReader {
        path_cells: PathCells::SingleKey {
            key_cell,
            source_cell,
            name_record,
        },
        notice_list: NoticeList::default(),
        result_cell,
        root_name: b"",
    };
    // Safety: a cell is an item's.
    let root_item = unsafe { &mut *(container_cell as *mut ItemValue) };
    change_path(root_item, 1, PathAction::StoreValue, &mut path_reader)
        .map_or_else(|message_length| message_length, |_| 0)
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
    if unsafe {
        join_short_texts(target_cell, left_cell, right_cell)
            || join_short_number(target_cell, left_cell, right_cell)
    } {
        return 0;
    }
    // Safety: as above.
    unsafe { join_any_values(target_cell, left_cell, right_cell) }
}

/// `target = <string> . <string>` for two of at most 16 bytes, written over
/// the string the target holds when nothing else uses it: `false`, with
/// nothing done, for any other join. The same steps for every length: a
/// processor can't guess the lengths of the strings a loop goes through,
/// and a wrong guess takes longer than the copy.
///
/// # Safety
/// All three are cells; left and right have values.
#[inline(always)]
unsafe fn join_short_texts(
    target_cell: *mut ValueCell,
    left_cell: *const ValueCell,
    right_cell: *const ValueCell,
) -> bool {
    if value_cells::read_tag(left_cell) != TEXT_TAG
        || value_cells::read_tag(right_cell) != TEXT_TAG
        || value_cells::read_tag(target_cell) != TEXT_TAG
        || core::ptr::eq(target_cell, left_cell)
        || core::ptr::eq(target_cell, right_cell)
    {
        return false;
    }
    // Safety: the tags say what the payloads are. The target's block is
    // used once, so the two strings' are others.
    unsafe {
        let target_block = (*target_cell).cell_payload as *mut TextBlock;
        let left_block = (*left_cell).cell_payload as *mut TextBlock;
        let right_block = (*right_cell).cell_payload as *mut TextBlock;
        let (left_length, right_length) =
            (u64::from((*left_block).text_length), u64::from((*right_block).text_length));
        let joined_length = left_length + right_length;
        if left_length > 16 || right_length > 16 || (*target_block).reference_count != 1 {
            return false;
        }
        let (left_bytes, right_bytes) = (
            text_heap::find_text_bytes(left_block),
            text_heap::find_text_bytes(right_block),
        );
        if !runtime_support::has_text_room(left_bytes)
            || !runtime_support::has_text_room(right_bytes)
        {
            return false;
        }
        let block_size = u64::from((*target_block).block_size);
        // Room for 16 bytes after 16, whatever the lengths are.
        let has_large_room = block_size >= text_heap::TEXT_HEADER_SIZE + 32;
        // An empty string's block may be its header alone.
        let has_small_room = joined_length <= 8 && block_size >= text_heap::TEXT_HEADER_SIZE + 8;
        if !(has_large_room || has_small_room)
            || !text_heap::resize_kept_text(find_heap_state(), target_block, joined_length)
        {
            return false;
        }
        let target_bytes = text_heap::find_text_bytes(target_block);
        let left_piece = runtime_support::read_text_piece(left_bytes);
        let right_piece = runtime_support::read_text_piece(right_bytes);
        // What is past the last byte, inside the block, is nobody's.
        if has_large_room {
            target_bytes.cast::<__m128i>().write_unaligned(left_piece);
            target_bytes
                .add(left_length as usize)
                .cast::<__m128i>()
                .write_unaligned(right_piece);
        } else {
            // A small block: eight bytes, all in one number.
            let left_number = _mm_cvtsi128_si64(left_piece) as u64 as u128;
            let right_number = _mm_cvtsi128_si64(right_piece) as u64 as u128;
            let left_bits = 8 * left_length as u32;
            let joined_number =
                left_number & ((1 << left_bits) - 1) | right_number << left_bits;
            target_bytes.cast::<u64>().write_unaligned(joined_number as u64);
        }
    }
    true
}

/// `target = <string> . <number below 100,000,000>` or the other way round,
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
        let long_number = (*number_cell).cell_payload;
        if long_number >= 100_000_000 {
            return false;
        }
        let part_block = (*text_cell).cell_payload as *mut TextBlock;
        let part_length = u64::from((*part_block).text_length);
        let (digit_items, digit_count) = value_rules::pack_long_number(long_number as u32);
        let digit_bytes = digit_items.to_le_bytes();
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

/// The digits of a number after the first `left_length` bytes of a
/// block: the bytes of 0 after them, inside the block, are nobody's.
///
/// # Safety
/// The block has room for the digits.
#[inline(always)]
unsafe fn write_last_digits<const DIGIT_ROOM: usize>(
    text_block: *mut TextBlock,
    left_length: usize,
    digit_bytes: [u8; DIGIT_ROOM],
    digit_count: usize,
) {
    // Safety: all the bytes when the block has them, else the digits alone.
    unsafe {
        let last_bytes = text_heap::find_text_bytes(text_block).add(left_length);
        if text_heap::TEXT_HEADER_SIZE as usize + left_length + DIGIT_ROOM
            <= (*text_block).block_size as usize
        {
            last_bytes.cast::<[u8; DIGIT_ROOM]>().write_unaligned(digit_bytes);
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

/// A whole number of four digits at most, without its sign, and how many
/// bytes its sign takes: with no branch on the sign, which a processor
/// can't guess when numbers of both come one after the other.
#[inline(always)]
fn split_short_number(whole_number: i64) -> Option<(u32, usize)> {
    let number_size = whole_number.unsigned_abs();
    (number_size < 10_000).then_some((number_size as u32, usize::from(whole_number < 0)))
}

/// `target = '<text>' . <number>`, written over the string the target
/// holds when nothing else uses it and its block is the size a new one
/// would be (since improvement 14.4; one digit alone in 15.2), in a new
/// string otherwise (since improvement 18.1): 0. 1, with nothing done,
/// past a memory limit: the join runs as written, and says so.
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
    // Safety: a string's tag says the payload is a live block; the left
    // part is constant data, never in it.
    unsafe {
        // A number of four digits at most, with its sign, over the short string the
        // target holds alone, of the same length or of another its block
        // has room for: the bytes change, the length is counted, and
        // nothing is called (most numbers of a loop have as many digits
        // as the one before, or one more or less; which, a processor
        // can't guess, so both go one way, and so do both signs).
        if let Some((number_size, sign_count)) = split_short_number(right_number)
            && value_cells::read_tag(target_cell) == TEXT_TAG
        {
            let text_block = (*target_cell).cell_payload as *mut TextBlock;
            if (*text_block).reference_count == 1 {
                let left_length = *left_part;
                let (digit_bytes, digit_count) = value_rules::pack_short_number(number_size);
                let digit_start = left_length as usize + sign_count;
                let joined_length = (digit_start + digit_count) as u64;
                if text_heap::resize_kept_text(find_heap_state(), text_block, joined_length) {
                    runtime_support::copy_text_part(
                        text_heap::find_text_bytes(text_block),
                        left_part.add(1) as *const u8,
                        left_length as usize,
                    );
                    // The first digit is written over a sign that isn't there.
                    *text_heap::find_text_bytes(text_block).add(left_length as usize) = b'-';
                    write_last_digits(text_block, digit_start, digit_bytes, digit_count);
                    return 0;
                }
            }
        }
        join_number_slowly(target_cell, left_part, right_number)
    }
}

/// [`nphp_join_number`] for a string of another length, or a new one.
///
/// # Safety
/// As [`nphp_join_number`].
#[inline(never)]
unsafe fn join_number_slowly(
    target_cell: *mut ValueCell,
    left_part: *const u64,
    right_number: i64,
) -> u64 {
    // Safety: as [`nphp_join_number`].
    unsafe {
        let left_length = *left_part;
        let left_bytes = left_part.add(1) as *const u8;
        let mut held_block = core::ptr::null_mut();
        if value_cells::read_tag(target_cell) == TEXT_TAG {
            let text_block = (*target_cell).cell_payload as *mut TextBlock;
            if (*text_block).reference_count == 1 {
                held_block = text_block;
                // One digit in place of another, as names made in a loop
                // often end with: nothing but the bytes changes.
                if right_number as u64 <= 9 && u64::from((*text_block).text_length) == left_length + 1 {
                    let joined_bytes = text_heap::find_text_bytes(text_block);
                    runtime_support::copy_text_part(joined_bytes, left_bytes, left_length as usize);
                    *joined_bytes.add(left_length as usize) = b'0' + right_number as u8;
                    return 0;
                }
            }
        }
        let left_length = left_length as usize;
        // Up to four digits: the bytes after the last one, 0 and inside
        // the block's own room, are nobody's.
        if (right_number as u64) < 10_000 {
            let (digit_bytes, digit_count) = value_rules::pack_short_number(right_number as u32);
            let joined_length = (left_length + digit_count) as u64;
            // As long as the string it holds alone: the bytes change,
            // and nothing else (most numbers of a loop have as many
            // digits as the one before).
            let text_block = if !held_block.is_null() && u64::from((*held_block).text_length) == joined_length
            {
                held_block
            } else {
                take_joined_block(target_cell, held_block, joined_length)
            };
            if text_block.is_null() {
                return 1;
            }
            let joined_bytes = text_heap::find_text_bytes(text_block);
            runtime_support::copy_text_part(joined_bytes, left_bytes, left_length);
            write_last_digits(text_block, left_length, digit_bytes, digit_count);
            return 0;
        }
        // Five digits to eight, with a sign or not, over the string it holds
        // alone: written where they go.
        let number_size = right_number.unsigned_abs();
        if let 10_000..100_000_000 = number_size
            && !held_block.is_null()
        {
            let (digit_bytes, digit_count) = value_rules::pack_long_number(number_size as u32);
            let digit_start = left_length + usize::from(right_number < 0);
            let joined_length = digit_start + digit_count;
            if text_heap::resize_kept_text(find_heap_state(), held_block, joined_length as u64) {
                let joined_bytes = text_heap::find_text_bytes(held_block);
                runtime_support::copy_text_part(joined_bytes, left_bytes, left_length);
                // The first digit is written over a sign that isn't there.
                *joined_bytes.add(left_length) = b'-';
                // The first four and the last four, which may overlap: no
                // byte after the string's last one is written.
                let last_digits = digit_bytes >> (8 * (digit_count - 4));
                joined_bytes.add(digit_start).cast::<u32>().write_unaligned(digit_bytes as u32);
                joined_bytes
                    .add(joined_length - 4)
                    .cast::<u32>()
                    .write_unaligned(last_digits as u32);
                return 0;
            }
        }
        let mut integer_buffer = [0; 20];
        let number_bytes = value_rules::format_integer(right_number, &mut integer_buffer);
        let text_block = take_joined_block(
            target_cell,
            held_block,
            (left_length + number_bytes.len()) as u64,
        );
        if text_block.is_null() {
            return 1;
        }
        let joined_bytes = text_heap::find_text_bytes(text_block);
        runtime_support::copy_text_part(joined_bytes, left_bytes, left_length);
        runtime_support::copy_text_part(
            joined_bytes.add(left_length),
            number_bytes.as_ptr(),
            number_bytes.len(),
        );
    }
    0
}

/// The block [`nphp_join_number`] writes a string of `joined_length`
/// bytes in, the target's when it is done: the one it holds alone
/// (`held_block`, or null) when that is the size a new one would be, else
/// a new one, put in the target in place of what it held. Null, with
/// nothing done, past a memory limit.
///
/// # Safety
/// `target_cell` is a cell; `held_block` is null or the block of the
/// string it holds, used once, whose bytes the caller no longer needs.
#[inline(never)]
unsafe fn take_joined_block(
    target_cell: *mut ValueCell,
    held_block: *mut TextBlock,
    joined_length: u64,
) -> *mut TextBlock {
    let heap_state = find_heap_state();
    // Safety: the caller's promise; a new block is the target's alone.
    unsafe {
        if !held_block.is_null() {
            let reused_block = text_heap::reuse_text(heap_state, held_block, joined_length);
            if !reused_block.is_null() {
                return reused_block;
            }
        }
        let text_block = text_heap::allocate_text(heap_state, joined_length);
        if text_block.is_null() {
            return text_block;
        }
        release_value(target_cell);
        (*target_cell) = ValueCell {
            cell_payload: text_block as u64,
            cell_tag: u64::from(TEXT_TAG),
        };
        text_block
    }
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
    // Safety: the caller's promise; the bytes are as many as the block has
    // room for.
    unsafe {
        fill_target_text(target_cell, joined_length, is_target_read, |mut joined_bytes| {
            for text_bytes in text_items {
                runtime_support::copy_text_part(joined_bytes, text_bytes.as_ptr(), text_bytes.len());
                joined_bytes = joined_bytes.add(text_bytes.len());
            }
        })
    }
}

/// [`write_joined_text`] of a text that `write_bytes` writes at the place it
/// gets. A block's size is a multiple of 8, so there is room after the text
/// up to the next multiple.
///
/// # Safety
/// As [`write_joined_text`]; `write_bytes` writes nothing past that room.
#[inline(always)]
unsafe fn fill_target_text(
    target_cell: *mut ValueCell,
    joined_length: usize,
    is_target_read: bool,
    write_bytes: impl FnOnce(*mut u8),
) -> u64 {
    let heap_state = find_heap_state();
    // Safety: the tag says whether the payload is a live block. Two or more
    // strings of at most 1 GiB each can't overflow the sum, and the heap
    // refuses past 1 GiB. All parts are copied before the target, which may
    // be one of them, lets go of its value.
    unsafe {
        let mut text_block = core::ptr::null_mut();
        if !is_target_read && value_cells::read_tag(target_cell) == TEXT_TAG {
            text_block = (*target_cell).cell_payload as *mut TextBlock;
            // A short string first, the same way whatever its length: the
            // processor can't guess whether the next one is as long.
            if (*text_block).reference_count != 1
                || !text_heap::resize_kept_text(heap_state, text_block, joined_length as u64)
            {
                text_block =
                    text_heap::reuse_text(heap_state, text_block, joined_length as u64);
            }
        }
        let is_reused = !text_block.is_null();
        if !is_reused {
            text_block = text_heap::allocate_text(heap_state, joined_length as u64);
            if text_block.is_null() {
                return write_failure(crate::script_memory::find_text_failure());
            }
        }
        write_bytes(text_heap::find_text_bytes(text_block));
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

/// A part of [`gather_parts`] that is no string and no number below
/// 100,000,000: the length of its text, or `None`, as there.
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
    // Safety: a cell.
    let cell_payload = unsafe { (*value_cell).cell_payload };
    let part_tag = value_cells::read_tag(value_cell);
    let mut number_buffer = value_rules::ValueBuffer::default();
    let number_bytes: &[u8] = match part_tag {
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
                    && let Some((number_size, sign_count)) =
                        split_short_number(cell_payload as i64)
                    && gathered_length <= GATHERED_TEXT_SIZE - 5
                {
                    let (digit_bytes, digit_count) = value_rules::pack_short_number(number_size);
                    // The first digit is written over a sign that isn't there.
                    let number_bytes = gathered_bytes.add(gathered_length);
                    *number_bytes = b'-';
                    number_bytes
                        .add(sign_count)
                        .cast::<[u8; 4]>()
                        .write_unaligned(digit_bytes);
                    gathered_length += sign_count + digit_count;
                    continue;
                } else if cell_tag == INTEGER_TAG
                    && let number_size = (cell_payload as i64).unsigned_abs()
                    && number_size < 100_000_000
                    && gathered_length <= GATHERED_TEXT_SIZE - 9
                {
                    // Up to eight digits, in one write as well.
                    let sign_count = usize::from((cell_payload as i64) < 0);
                    let (digit_bytes, digit_count) =
                        value_rules::pack_long_number(number_size as u32);
                    let number_bytes = gathered_bytes.add(gathered_length);
                    *number_bytes = b'-';
                    number_bytes.add(sign_count).cast::<u64>().write_unaligned(digit_bytes);
                    gathered_length += sign_count + digit_count;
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
            let gathered_bytes = gathered_text.as_ptr().cast::<u8>();
            return fill_target_text(target_cell, gathered_length, false, |joined_bytes| {
                copy_gathered_text(joined_bytes, gathered_bytes, gathered_length);
            });
        }
        join_long_parts(target_cell, first_slot, part_record, joined_parts)
    }
}

/// Copies a text [`gather_parts`] made to its block: 16 bytes at most in one
/// write, so that whoever reads them next, both ends at once, waits for no
/// second one.
///
/// # Safety
/// `gathered_bytes` are a [`GatheredText`]'s, and `joined_bytes` have room
/// for as many up to the next multiple of 8.
#[inline(always)]
unsafe fn copy_gathered_text(
    joined_bytes: *mut u8,
    gathered_bytes: *const u8,
    gathered_length: usize,
) {
    // Bytes past the text may never have been written: they are copied as
    // they are, and nobody reads them.
    type EightBytes = core::mem::MaybeUninit<u64>;
    type SixteenBytes = core::mem::MaybeUninit<core::arch::x86_64::__m128i>;
    // Safety: the gathered text has room for more than 16 bytes; the block
    // for 8 when there is one byte, for 16 when there are nine.
    unsafe {
        match gathered_length {
            0 => {}
            1..=8 => {
                let text_bytes = gathered_bytes.cast::<EightBytes>().read_unaligned();
                joined_bytes.cast::<EightBytes>().write_unaligned(text_bytes);
            }
            9..=16 => {
                let text_bytes = gathered_bytes.cast::<SixteenBytes>().read_unaligned();
                joined_bytes.cast::<SixteenBytes>().write_unaligned(text_bytes);
            }
            _ => runtime_support::copy_text_part(joined_bytes, gathered_bytes, gathered_length),
        }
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

/// The longest string written in the script that
/// [`nphp_compare_number_join`] compares.
pub const MOST_COMPARED_TEXT: usize = 24;

/// Whether the string at `text_block` is the string written in the
/// script at `left_record` joined with a whole number: 1 or 0. The record
/// is the string's length in 8 bytes, then [`MOST_COMPARED_TEXT`] bytes
/// that begin with the string. No string is made.
///
/// # Safety
/// The block is a live string's; the record is such a one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_compare_number_join(
    text_block: *const TextBlock,
    left_record: *const u64,
    right_number: i64,
) -> u64 {
    // Safety: the caller's promise; the digits compared are inside the
    // string, as its length says.
    unsafe {
        let left_length = (*left_record as usize).min(MOST_COMPARED_TEXT);
        let text_length = (*text_block).text_length as usize;
        let text_bytes = text_heap::find_text_bytes(text_block as *mut TextBlock) as *const u8;
        if text_length <= left_length
            || !runtime_support::is_same_text(text_bytes, left_record.add(1) as *const u8, left_length)
        {
            return 0;
        }
        let digit_count = text_length - left_length;
        let digit_start = text_bytes.add(left_length);
        if (right_number as u64) < 10_000 {
            let (digit_bytes, short_count) = value_rules::pack_short_number(right_number as u32);
            return u64::from(
                short_count == digit_count
                    && runtime_support::is_same_text(digit_start, digit_bytes.as_ptr(), digit_count),
            );
        }
        let mut integer_buffer = [0; 20];
        let number_bytes = value_rules::format_integer(right_number, &mut integer_buffer);
        u64::from(
            number_bytes.len() == digit_count
                && runtime_support::is_same_text(digit_start, number_bytes.as_ptr(), digit_count),
        )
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
    // Two values of one tag that says all of them, or of two tags.
    let (left_tag, right_tag) = (value_cells::read_tag(left_cell), value_cells::read_tag(right_cell));
    if left_tag != right_tag {
        return 0;
    }
    if matches!(left_tag, NULL_TAG | FALSE_TAG | TRUE_TAG) {
        return 1;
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
    // Safety: the code checked that the cells have values, and the field is
    // in the program's memory.
    let (value_view, argument_views, is_strict) = unsafe {
        (
            view_cell(value_cell),
            [view_cell(minimum_cell), view_cell(maximum_cell)],
            *(native_layout::CALL_RULE_ADDRESS as *const u64)
                == value_types::CallRule::StrictCode as u64,
        )
    };
    let converted_result = value_rules::refuse_own_argument(
        value_rules::RAND_FUNCTION,
        if is_strict { 2 } else { 0 },
        &|argument_index| argument_views[argument_index],
        is_strict,
        &notice_list,
    )
    .and_then(|()| {
        value_rules::convert_to_integer_argument(argument_spot, value_view, &notice_list)
    });
    keep_notices(&notice_list);
    match converted_result {
        Ok(integer_value) => NumberPair {
            first_number: 0,
            second_number: integer_value as u64,
        },
        Err(operation_failure) => {
            // The stack trace's first frame: `rand(min, max)`.
            let message_length = write_failure(operation_failure);
            NumberPair {
                first_number: value_cells::append_frame_views(message_length, "rand", argument_views.into_iter()),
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
