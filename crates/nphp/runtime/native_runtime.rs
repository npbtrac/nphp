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

use native_layout::{
    FLOAT_TAG, INTEGER_TAG, HEAP_STATE_ADDRESS, MESSAGE_ADDRESS, MESSAGE_SIZE, NULL_TAG,
    SCRATCH_ADDRESS, SCRATCH_SIZE, TEXT_TAG, TRUE_TAG, FALSE_TAG, UNSET_TAG,
};
use text_heap::{HeapState, TextBlock};
use value_rules::{
    ArithmeticOperator, BufferWriter, NumberValue, OperationFailure, StepDirection, ValueView,
};

/// A value: its payload, and its type in the low byte of `cell_tag`.
#[repr(C)]
pub struct ValueCell {
    cell_payload: u64,
    cell_tag: u64,
}

/// Two numbers, returned in rax and rdx.
#[repr(C)]
pub struct NumberPair {
    first_number: u64,
    second_number: u64,
}

/// The program's string heap.
fn find_heap_state() -> &'static mut HeapState {
    unsafe { &mut *(HEAP_STATE_ADDRESS as *mut HeapState) }
}

/// A cell's type.
fn read_tag(value_cell: *const ValueCell) -> u8 {
    unsafe { (*value_cell).cell_tag as u8 }
}

/// A cell's value, as the rules see it. The cell has a value.
unsafe fn view_cell<'cell>(value_cell: *const ValueCell) -> ValueView<'cell> {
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
unsafe fn release_value(value_cell: *mut ValueCell) {
    if read_tag(value_cell) == TEXT_TAG {
        unsafe {
            text_heap::release_text(find_heap_state(), (*value_cell).cell_payload as *mut TextBlock);
        }
    }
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

/// Writes a failure's message at MESSAGE_ADDRESS; gives its length.
fn write_failure(operation_failure: OperationFailure) -> u64 {
    let message_bytes =
        unsafe { core::slice::from_raw_parts_mut(MESSAGE_ADDRESS as *mut u8, MESSAGE_SIZE as usize) };
    let mut message_writer = BufferWriter {
        buffer_bytes: message_bytes,
        written_length: 0,
    };
    let _ = operation_failure.write_message(&mut message_writer);
    message_writer.written_length.max(1) as u64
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

#[panic_handler]
fn handle_panic(_panic_info: &core::panic::PanicInfo) -> ! {
    // The runtime's code checks what could fail; if it ever panics, the
    // program stops as a script error does (exit code 255).
    unsafe {
        core::arch::asm!(
            "syscall",
            in("rax") 231i64, // exit_group
            in("rdi") 255i64,
            options(noreturn, nostack),
        );
    }
}
// The memory routines the compiled Rust code calls; with no C library,
// the runtime has its own.

/// # Safety
/// As C's `memcpy`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcpy(target_bytes: *mut u8, source_bytes: *const u8, byte_count: usize) -> *mut u8 {
    unsafe {
        core::arch::asm!(
            "rep movsb",
            inout("rcx") byte_count => _,
            inout("rdi") target_bytes => _,
            inout("rsi") source_bytes => _,
            options(nostack, preserves_flags),
        );
    }
    target_bytes
}

/// # Safety
/// As C's `memmove`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memmove(target_bytes: *mut u8, source_bytes: *const u8, byte_count: usize) -> *mut u8 {
    if (target_bytes as usize) <= (source_bytes as usize)
        || (target_bytes as usize) >= (source_bytes as usize) + byte_count
    {
        return unsafe { memcpy(target_bytes, source_bytes, byte_count) };
    }
    // Overlapping, the target after the source: copy backwards.
    unsafe {
        core::arch::asm!(
            "std",
            "rep movsb",
            "cld",
            inout("rcx") byte_count => _,
            inout("rdi") target_bytes.add(byte_count - 1) => _,
            inout("rsi") source_bytes.add(byte_count - 1) => _,
            options(nostack),
        );
    }
    target_bytes
}

/// # Safety
/// As C's `memset`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memset(target_bytes: *mut u8, fill_value: i32, byte_count: usize) -> *mut u8 {
    unsafe {
        core::arch::asm!(
            "rep stosb",
            inout("rcx") byte_count => _,
            inout("rdi") target_bytes => _,
            in("al") fill_value as u8,
            options(nostack, preserves_flags),
        );
    }
    target_bytes
}

/// # Safety
/// As C's `memcmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcmp(left_bytes: *const u8, right_bytes: *const u8, byte_count: usize) -> i32 {
    for byte_index in 0..byte_count {
        let (left_byte, right_byte) = unsafe {
            (
                core::ptr::read_volatile(left_bytes.add(byte_index)),
                core::ptr::read_volatile(right_bytes.add(byte_index)),
            )
        };
        if left_byte != right_byte {
            return i32::from(left_byte) - i32::from(right_byte);
        }
    }
    0
}

/// # Safety
/// As C's `bcmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bcmp(left_bytes: *const u8, right_bytes: *const u8, byte_count: usize) -> i32 {
    unsafe { memcmp(left_bytes, right_bytes, byte_count) }
}
