//! The closures of a compiled program (epic 19, story 5): what makes one,
//! and what finds the function a call of one runs.

use crate::array_items::ItemValue;
use crate::closure_blocks::{ClosureValue, ClosureView};
use crate::native_layout::{CALLED_CLOSURE_ADDRESS, EVAL_CLOSURE_ADDRESS, REFERENCE_TAG, UNSET_TAG};
use crate::reference_blocks::ReferenceValue;
use crate::value_cells::{ValueCell, copy_cell, read_cell_words, read_tag, release_value, write_failure};
use crate::value_rules::{EVAL_FUNCTION_BASE, find_closure_address};

/// The routine of the piece for `eval` for its closures: a mark, and 0, to
/// find the number of the mark's function; or the number of a function
/// and 1, to find its mark.
pub type EvalClosureRoutine = extern "C" fn(u64, u64) -> i64;

/// The number of the function to call for the number a call found: a
/// closure's is the one it calls, which takes the closure's values when it
/// starts.
#[inline(always)]
pub(crate) fn enter_closure(function_number: i64) -> i64 {
    let Some(closure_address) = find_closure_address(function_number) else {
        return function_number;
    };
    // Safety: the field is in the program's memory, which this one thread
    // reads and writes.
    unsafe { *(CALLED_CLOSURE_ADDRESS as *mut u64) = closure_address };
    resolve_closure(function_number)
}

/// [`enter_closure`] with no call of it.
#[inline(never)]
pub(crate) fn resolve_closure(function_number: i64) -> i64 {
    let Some(closure_address) = find_closure_address(function_number) else {
        return function_number;
    };
    // Safety: whoever found the number keeps the closure until the call.
    let closure_view = unsafe { ClosureView::from_address(closure_address) };
    match closure_view.find_program() {
        0 => closure_view.find_number(),
        program_mark => ask_eval_piece(u64::from(program_mark), 0),
    }
}

fn ask_eval_piece(given_number: u64, is_naming: u64) -> i64 {
    // Safety: only the piece for `eval`, which made what is asked about,
    // writes this field, with a routine of this type.
    let closure_routine: EvalClosureRoutine =
        unsafe { core::mem::transmute(*(EVAL_CLOSURE_ADDRESS as *const u64)) };
    closure_routine(given_number, is_naming)
}

/// Makes a closure of the program's function `function_index` in
/// `target_cell`, with the values of `value_count` cells, which it takes.
/// Gives 0, or the length of a message.
///
/// # Safety
/// The cells are the program's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_create_closure(
    function_index: u64,
    first_cell: *mut ValueCell,
    value_count: u64,
    target_cell: *mut ValueCell,
) -> u64 {
    let closure_value =
        ClosureValue::create_closure(function_index as i64, 0, false, value_count as usize);
    let Some(closure_value) = closure_value else {
        return write_failure(crate::script_memory::find_text_failure());
    };
    for value_index in 0..value_count as usize {
        // Safety: the caller's promise; each value has one owner.
        let item_value = unsafe {
            let value_cell = first_cell.add(value_index);
            let item_value = ItemValue::take_cell(read_cell_words(value_cell));
            (*value_cell).cell_tag = u64::from(UNSET_TAG);
            item_value
        };
        closure_value.write_value(value_index, item_value);
    }
    // Safety: as above.
    unsafe { store_closure(target_cell, closure_value) };
    0
}

/// `name(...)`: a closure of the function `function_number` in
/// `target_cell`, or the closure itself that the number is of. Gives 0, or
/// the length of a message.
///
/// # Safety
/// The number is one a call found, and the cell the program's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_give_function(function_number: i64, target_cell: *mut ValueCell) -> u64 {
    let closure_value = match find_closure_address(function_number) {
        // Safety: whoever found the number keeps the closure.
        Some(closure_address) => {
            Some(unsafe { ClosureView::from_address(closure_address) }.share_closure())
        }
        None if function_number >= EVAL_FUNCTION_BASE => {
            let program_mark = ask_eval_piece((function_number - EVAL_FUNCTION_BASE) as u64, 1);
            ClosureValue::create_closure(0, program_mark as u32, true, 0)
        }
        None => ClosureValue::create_closure(function_number, 0, true, 0),
    };
    let Some(closure_value) = closure_value else {
        return write_failure(crate::script_memory::find_text_failure());
    };
    // Safety: the caller's promise.
    unsafe { store_closure(target_cell, closure_value) };
    0
}

/// The number of the function that a found number calls.
#[unsafe(no_mangle)]
pub extern "C" fn nphp_read_callee(function_number: i64) -> i64 {
    resolve_closure(function_number)
}

/// A copy of a variable's value, or none when it has none.
///
/// # Safety
/// The cells are the program's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_copy_if_set(source_cell: *const ValueCell, target_cell: *mut ValueCell) {
    // Safety: the caller's promise; a reference's block has a cell.
    unsafe {
        release_value(target_cell);
        if read_tag(source_cell) == REFERENCE_TAG {
            let source_item = &*(source_cell as *const ItemValue);
            let shared_value = source_item.view_reference().expect("the tag says so");
            let held_item: *const ItemValue = shared_value.find_value();
            copy_cell(target_cell, held_item as *const ValueCell);
        } else {
            copy_cell(target_cell, source_cell);
        }
    }
}

/// Makes a cell's value one with a reference of its own. Gives 0, or the
/// length of a message.
///
/// # Safety
/// The cell is the program's, with a value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_wrap_value(value_cell: *mut ValueCell) -> u64 {
    // Safety: the caller's promise; the value's owner is the reference
    // then.
    unsafe {
        let held_value = ItemValue::take_cell(read_cell_words(value_cell));
        (*value_cell).cell_tag = u64::from(UNSET_TAG);
        let Some(shared_value) = ReferenceValue::create_reference(held_value) else {
            return write_failure(crate::script_memory::find_text_failure());
        };
        *value_cell = ValueCell {
            cell_payload: shared_value.into_address(),
            cell_tag: u64::from(REFERENCE_TAG),
        };
    }
    0
}

/// The start of a closure's function: the value `value_index` of the
/// closure called, in a variable with no value yet.
///
/// # Safety
/// The cell is the program's, and a closure with that value is called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_take_captured(value_index: u64, target_cell: *mut ValueCell) {
    // Safety: whoever called the function keeps the closure until its
    // values are taken.
    unsafe {
        let closure_view = ClosureView::from_address(*(CALLED_CLOSURE_ADDRESS as *const u64));
        let taken_item: *const ItemValue = closure_view.find_value(value_index as usize);
        copy_cell(target_cell, taken_item as *const ValueCell);
    }
}

/// Puts a closure in a cell, in place of its value.
///
/// # Safety
/// The cell is the program's.
unsafe fn store_closure(target_cell: *mut ValueCell, closure_value: ClosureValue) {
    // Safety: the caller's promise; the old value is let go of once.
    unsafe {
        release_value(target_cell);
        *target_cell = ItemValue::create_closure(closure_value).into_cell();
    }
}
