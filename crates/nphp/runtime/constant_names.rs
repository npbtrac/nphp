//! Constants made while the script runs (`define`, `defined`,
//! `constant`, and a constant read by its name), in a compiled program:
//! part of the runtime's piece for names (`names_runtime.rs`).
//!
//! The constants are kept in a hash table, the same as the variables a
//! scope makes by name ([`crate::variable_names`]), which a cell of the
//! program's memory points at: nphp gives its address. A constant never
//! changes once it is made, so each place that reads one by its name has
//! a cell of its own, which keeps the value once it is read: the code
//! there reads that cell, and asks the runtime only the first time.
//!
//! The messages are those of interpreter mode: both write them with
//! `value_rules.rs`.

use crate::native_layout::{FALSE_TAG, NULL_TAG, SCRATCH_ADDRESS};
use crate::text_heap::{self, TextBlock};
use crate::value_cells::{ValueCell, copy_cell, view_cell, write_failure, write_message};
use crate::value_rules::{
    ConstantKind, FunctionFailure, MAX_CONSTANTS, NamedConstant, OperationFailure, ValueBuffer,
    ValueView, find_named_constant, find_sorted_line,
};
use crate::variable_names::{StoreFailure, find_stored_cell, make_stored_cell};

/// The names of PHP 8.5.13's own constants, one a line, which exist.
const PHP_CONSTANT_NAMES: &str = include_str!("../src/php_constant_names.txt");

/// `target = <NAME>` the first time a place reads it: the constant named
/// by the string in `name_cell` (which nphp checked is no keyword and
/// none of PHP's own) goes into the place's `cache_cell`, where the code
/// reads it. Gives 0, or the length of the message when no `define` has
/// made it.
///
/// # Safety
/// `cache_cell` has no value; `name_cell` holds a string; `store_cell` is
/// the program's cell for its constants.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_read_constant(
    cache_cell: *mut ValueCell,
    name_cell: *const ValueCell,
    store_cell: *mut ValueCell,
) -> u64 {
    let name_bytes = unsafe {
        let name_block = (*name_cell).cell_payload as *mut TextBlock;
        core::slice::from_raw_parts(
            text_heap::find_text_bytes(name_block),
            (*name_block).text_length as usize,
        )
    };
    match unsafe { find_stored_cell(store_cell, name_bytes) } {
        Some(stored_cell) => {
            unsafe { copy_cell(cache_cell, stored_cell) };
            0
        }
        None => write_function_failure(FunctionFailure::UndefinedConstant(name_bytes)),
    }
}

/// `define(name, value)`: a constant that doesn't exist yet. Gives 0, or
/// the length of the message of why it can't be made.
///
/// # Safety
/// The cells have values; `store_cell` is the program's cell for its
/// constants.
pub(crate) unsafe fn define_constant(
    store_cell: *mut ValueCell,
    name_cell: *const ValueCell,
    value_cell: *const ValueCell,
) -> u64 {
    let name_bytes = match unsafe { find_constant(name_cell, ConstantKind::MakeConstant) } {
        Ok(NamedConstant::ScriptConstant(name_bytes)) => name_bytes,
        Ok(_) => unreachable!("define names a constant of the script, or fails"),
        Err(message_length) => return message_length,
    };
    if unsafe { find_stored_cell(store_cell, name_bytes) }.is_some() {
        return write_function_failure(FunctionFailure::ConstantDefined(name_bytes));
    }
    match unsafe { make_stored_cell(store_cell, name_bytes, MAX_CONSTANTS) } {
        Ok(stored_cell) => {
            unsafe { copy_cell(stored_cell, value_cell) };
            0
        }
        Err(StoreFailure::TooManyNames) => {
            write_function_failure(FunctionFailure::TooManyConstants)
        }
        Err(StoreFailure::NoMemory) => write_failure(OperationFailure::TextTooLarge),
    }
}

/// `defined(name)` (`is_reading` false) or `constant(name)`: the value,
/// in `target_cell`, which has none; `defined` gives `true` or `false`.
/// Gives 0, or the length of the message of why it fails.
///
/// # Safety
/// `target_cell` is a cell with no value; `name_cell` has one;
/// `store_cell` is the program's cell for its constants.
pub(crate) unsafe fn find_constant_value(
    target_cell: *mut ValueCell,
    store_cell: *mut ValueCell,
    name_cell: *const ValueCell,
    is_reading: bool,
) -> u64 {
    let constant_kind = if is_reading {
        ConstantKind::ReadValue
    } else {
        ConstantKind::CheckExists
    };
    let named_constant = match unsafe { find_constant(name_cell, constant_kind) } {
        Ok(named_constant) => named_constant,
        Err(message_length) => return message_length,
    };
    let stored_cell = match named_constant {
        NamedConstant::ScriptConstant(name_bytes) => {
            let stored_cell = unsafe { find_stored_cell(store_cell, name_bytes) };
            if is_reading && stored_cell.is_none() {
                return write_function_failure(FunctionFailure::UndefinedConstant(name_bytes));
            }
            stored_cell
        }
        NamedConstant::KeywordValue(keyword_value) => {
            let cell_tag = match keyword_value {
                ValueView::BooleanValue(boolean_value) => FALSE_TAG + u8::from(boolean_value),
                _ => NULL_TAG,
            };
            let cell_tag = if is_reading { cell_tag } else { FALSE_TAG + 1 };
            unsafe {
                *target_cell = ValueCell {
                    cell_payload: 0,
                    cell_tag: u64::from(cell_tag),
                };
            }
            return 0;
        }
        NamedConstant::PhpConstant => {
            unsafe {
                *target_cell = ValueCell {
                    cell_payload: 0,
                    cell_tag: u64::from(FALSE_TAG + 1),
                };
            }
            return 0;
        }
    };
    unsafe {
        match (stored_cell, is_reading) {
            (Some(stored_cell), true) => copy_cell(target_cell, stored_cell),
            (stored_cell, _) => {
                *target_cell = ValueCell {
                    cell_payload: 0,
                    cell_tag: u64::from(FALSE_TAG + u8::from(stored_cell.is_some())),
                };
            }
        }
    }
    0
}

/// What the string of a name names, by PHP's rules, or the length of
/// the message of why it names none.
///
/// # Safety
/// `name_cell` has a value.
unsafe fn find_constant<'name>(
    name_cell: *const ValueCell,
    constant_kind: ConstantKind,
) -> Result<NamedConstant<'name>, u64> {
    let value_buffer = unsafe { &mut *(SCRATCH_ADDRESS as *mut ValueBuffer) };
    find_named_constant(unsafe { view_cell(name_cell) }, constant_kind, value_buffer, |name_bytes| {
        find_sorted_line(PHP_CONSTANT_NAMES, name_bytes)
    })
    .map_err(write_function_failure)
}

fn write_function_failure(function_failure: FunctionFailure<'_>) -> u64 {
    write_message(|message_writer| function_failure.write_message(message_writer))
}
