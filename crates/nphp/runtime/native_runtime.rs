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

#[path = "value_cells.rs"]
#[allow(dead_code)]
mod value_cells;
#[path = "runtime_support.rs"]
mod runtime_support;
#[path = "site_places.rs"]
#[allow(dead_code)]
mod site_places;

use native_layout::{
    FLOAT_TAG, INTEGER_TAG, NULL_TAG, SCRATCH_ADDRESS, TEXT_TAG, UNSET_TAG,
};
use text_heap::TextBlock;
use value_cells::{
    ValueCell, copy_cell, find_heap_state, release_value, view_cell, write_failure,
};
use value_rules::{ArithmeticOperator, NumberValue, OperationFailure, StepDirection};

/// Two numbers, returned in rax and rdx.
#[repr(C)]
pub struct NumberPair {
    first_number: u64,
    second_number: u64,
}

/// Puts a number in a cell, letting go of what it held.
unsafe fn write_number(target_cell: *mut ValueCell, number_value: NumberValue) {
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
    unsafe { copy_cell(target_cell, source_cell) }
}

/// `target = left <operator> right` (the operator's number, as
/// [`ArithmeticOperator`]): 0, or the message's length.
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
        return write_failure(OperationFailure::NotNumberText);
    };
    let computed_result = unsafe {
        value_rules::compute_arithmetic(arithmetic_operator, view_cell(left_cell), view_cell(right_cell))
    };
    match computed_result {
        Ok(number_value) => {
            unsafe { write_number(target_cell, number_value) };
            0
        }
        Err(operation_failure) => write_failure(operation_failure),
    }
}

/// `$name++` (direction 0) or `$name--` (1), in place; the value before
/// goes to `old_cell` when it isn't null. 0, or the message's length.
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
    match value_rules::step_value(step_direction, unsafe { view_cell(variable_cell) }) {
        Ok(number_value) => unsafe {
            if !old_cell.is_null() {
                nphp_copy_value(old_cell, variable_cell);
            }
            write_number(variable_cell, number_value);
            0
        },
        Err(operation_failure) => write_failure(operation_failure),
    }
}

/// The text a value prints as: (its address, its length). For a number,
/// the text is written at SCRATCH_ADDRESS. When it can't be printed
/// (NAN): (0, the message's length).
///
/// # Safety
/// `value_cell` is a cell with a value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_view_text(value_cell: *const ValueCell) -> NumberPair {
    let value_buffer = unsafe { &mut *(SCRATCH_ADDRESS as *mut value_rules::ValueBuffer) };
    let text_result = value_rules::format_value(unsafe { view_cell(value_cell) }, value_buffer);
    match text_result {
        // A text with no bytes still needs an address that isn't 0.
        Ok(text_bytes) => NumberPair {
            first_number: if text_bytes.is_empty() {
                SCRATCH_ADDRESS
            } else {
                text_bytes.as_ptr() as u64
            },
            second_number: text_bytes.len() as u64,
        },
        Err(operation_failure) => NumberPair {
            first_number: 0,
            second_number: write_failure(operation_failure),
        },
    }
}

/// `target = left . right`: 0, or the message's length.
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
    let (left_buffer, right_buffer) = unsafe {
        (
            &mut *(SCRATCH_ADDRESS as *mut value_rules::ValueBuffer),
            &mut *((SCRATCH_ADDRESS + 32) as *mut value_rules::ValueBuffer),
        )
    };
    let left_text = match value_rules::format_value(unsafe { view_cell(left_cell) }, left_buffer) {
        Ok(left_text) => left_text,
        Err(operation_failure) => return write_failure(operation_failure),
    };
    let right_text = match value_rules::format_value(unsafe { view_cell(right_cell) }, right_buffer)
    {
        Ok(right_text) => right_text,
        Err(operation_failure) => return write_failure(operation_failure),
    };
    let joined_length = left_text.len() + right_text.len();
    let text_block = unsafe { text_heap::allocate_text(find_heap_state(), joined_length as u64) };
    if text_block.is_null() {
        return write_failure(OperationFailure::TextTooLarge);
    }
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
    u64::from(unsafe {
        value_rules::compare_values(comparison_operator, view_cell(left_cell), view_cell(right_cell))
    })
}

/// 1 when the value counts as true in a condition, 0 when not; for NAN,
/// 2 + the message's length.
///
/// # Safety
/// `value_cell` is a cell with a value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_test_value(value_cell: *const ValueCell) -> u64 {
    match value_rules::test_condition(unsafe { view_cell(value_cell) }) {
        Ok(is_true) => u64::from(is_true),
        Err(operation_failure) => 2 + write_failure(operation_failure),
    }
}

/// A whole number for `rand()`: (0, the number), or (the message's
/// length, 0) when the value can't be one.
///
/// # Safety
/// `value_cell` is a cell with a value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_read_argument(value_cell: *const ValueCell) -> NumberPair {
    match value_rules::convert_to_integer_argument("rand", unsafe { view_cell(value_cell) }) {
        Ok(integer_value) => NumberPair {
            first_number: 0,
            second_number: integer_value as u64,
        },
        Err(operation_failure) => NumberPair {
            first_number: write_failure(operation_failure),
            second_number: 0,
        },
    }
}

/// A block for a string of `text_length` bytes, used once; 0 when there
/// is no memory for it.
#[unsafe(no_mangle)]
pub extern "C" fn nphp_allocate_text(text_length: u64) -> *mut TextBlock {
    unsafe { text_heap::allocate_text(find_heap_state(), text_length) }
}

const _: () = assert!(NULL_TAG != UNSET_TAG);
