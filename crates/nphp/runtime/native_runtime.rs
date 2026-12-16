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
    FLOAT_TAG, INTEGER_TAG, NULL_TAG, SCRATCH_ADDRESS, TEXT_TAG, UNSET_TAG,
};
use text_heap::TextBlock;
use php_messages::NoticeList;
use value_cells::{
    ValueCell, copy_cell, find_heap_state, keep_notices, is_same_view, release_value, view_cell, view_text_pair, write_failure,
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
    // Safety: the code checked that both cells have values.
    let (left_view, right_view) = unsafe { (view_cell(left_cell), view_cell(right_cell)) };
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
/// `variable_cell` is a cell with a value; `old_cell` a cell or null.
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
    let left_text =
        // Safety: the code checked that both cells have values.
        value_rules::format_value(unsafe { view_cell(left_cell) }, left_buffer, &notice_list);
    let right_text =
        // Safety: as above.
        value_rules::format_value(unsafe { view_cell(right_cell) }, right_buffer, &notice_list);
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
    // Safety: the program's only heap state. Two strings of at most
    // 1 GiB each can't overflow the sum, and the heap refuses past 1 GiB.
    let text_block = unsafe { text_heap::allocate_text(find_heap_state(), joined_length as u64) };
    if text_block.is_null() {
        return write_failure(crate::script_memory::find_text_failure());
    }
    // Safety: the block holds `joined_length` bytes; both halves are
    // copied before the target, which may be one of them, lets go of its
    // value.
    unsafe {
        let joined_bytes = text_heap::find_text_bytes(text_block);
        core::ptr::copy_nonoverlapping(left_text.as_ptr(), joined_bytes, left_text.len());
        core::ptr::copy_nonoverlapping(
            right_text.as_ptr(),
            joined_bytes.add(left_text.len()),
            right_text.len(),
        );
        // The target may be one of the two: let go of it only now.
        release_value(target_cell);
        (*target_cell) = ValueCell {
            cell_payload: text_block as u64,
            cell_tag: u64::from(TEXT_TAG),
        };
    }
    0
}

/// PHP's comparison of two values: below 0 when left < right, 0 when
/// equal, above 0 otherwise (also with NAN).
///
/// # Safety
/// Both are cells with values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_compare_values(left_cell: *const ValueCell, right_cell: *const ValueCell) -> i64 {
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
    }
    // Safety: as above.
    unsafe { check_equal_generally(left_cell, right_cell) }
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
