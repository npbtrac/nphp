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

use crate::function_names::write_function_failure;
use crate::native_layout::{FALSE_TAG, FLOAT_TAG, INTEGER_TAG, NULL_TAG, SCRATCH_ADDRESS};
use crate::php_messages::{E_WARNING, NoticeList};
use crate::text_heap::{self, TextBlock};
use crate::value_cells::{ValueCell, copy_cell, keep_message, view_cell, write_failure};
use crate::value_rules::{
    ConstantKind, FunctionFailure, MAX_CONSTANTS, NamedConstant, OperationFailure, ValueBuffer,
    NameFilter, ValueView, find_named_constant, find_sorted_line,
};
use crate::variable_names::{StoreFailure, find_stored_cell, make_stored_cell};

/// The names of PHP 8.5.13's own constants, one a line, which exist.
const PHP_CONSTANT_NAMES: &str = include_str!("../src/php_constant_names.txt");
/// Says at once that most names are none of PHP's constants.
static PHP_NAME_FILTER: NameFilter = NameFilter::create_filter(PHP_CONSTANT_NAMES);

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
    // Safety: the name is a string written in the script, which the code
    // keeps in `name_cell` for as long as the program runs.
    let name_bytes = unsafe {
        let name_block = (*name_cell).cell_payload as *mut TextBlock;
        core::slice::from_raw_parts(
            text_heap::find_text_bytes(name_block),
            (*name_block).text_length as usize,
        )
    };
    // Safety: `store_cell` is the program's cell for its constants.
    match unsafe { find_stored_cell(store_cell, name_bytes) } {
        Some(stored_cell) => {
            // Safety: the cache cell has no value; the stored one has one.
            unsafe { copy_cell(cache_cell, stored_cell) };
            0
        }
        None => write_function_failure(FunctionFailure::UndefinedConstant(name_bytes)),
    }
}

/// `define(name, value)`: a constant that doesn't exist yet; `true` in
/// `target_cell`, which has no value, or `false` and PHP's warning when
/// it exists. Gives 0, or the length of the message of why it can't be
/// made.
///
/// # Safety
/// The cells have values; `store_cell` is the program's cell for its
/// constants.
pub(crate) unsafe fn define_constant(
    target_cell: *mut ValueCell,
    store_cell: *mut ValueCell,
    name_cell: *const ValueCell,
    value_cell: *const ValueCell,
    notice_list: &NoticeList,
) -> u64 {
    // Safety: the caller's promises are find_constant's.
    let defined_result =
        unsafe { find_constant(name_cell, store_cell, ConstantKind::MakeConstant, notice_list) };
    let name_bytes = match defined_result {
        // Safety: `store_cell` is the program's cell for its constants.
        Ok(NamedConstant::ScriptConstant(name_bytes))
            if unsafe { find_stored_cell(store_cell, name_bytes) }.is_none() =>
        {
            name_bytes
        }
        Ok(NamedConstant::ScriptConstant(name_bytes)) | Err(FunctionFailure::ConstantDefined(name_bytes)) => {
            keep_message(E_WARNING, |message_writer| {
                FunctionFailure::ConstantDefined(name_bytes).write_message(message_writer)
            });
            // Safety: the target is a cell with no value.
            unsafe { write_boolean(target_cell, false) };
            return 0;
        }
        // find_named_constant gives only a constant of the script or a
        // failure for ConstantKind::MakeConstant, so no script reaches it.
        Ok(_) => unreachable!("define names a constant of the script, or fails"),
        Err(function_failure) => return write_function_failure(function_failure),
    };
    // Safety: `store_cell` is the program's cell for its constants.
    match unsafe { make_stored_cell(store_cell, name_bytes, MAX_CONSTANTS) } {
        Ok(stored_cell) => {
            // Safety: a new stored cell with no value, and the caller's
            // cells.
            unsafe {
                copy_cell(stored_cell, value_cell);
                write_boolean(target_cell, true);
            }
            0
        }
        Err(StoreFailure::TooManyNames) => {
            write_function_failure(FunctionFailure::TooManyConstants)
        }
        Err(StoreFailure::NoMemory) => write_failure(crate::script_memory::find_text_failure()),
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
    notice_list: &NoticeList,
) -> u64 {
    // A string that names a constant the script made, as written (no `\\`
    // first): its value or `true`, with no look at PHP's names (`define`
    // made none of them).
    // Safety: the caller gives a cell with a value, and the program's cell for its constants.
    if let ValueView::TextBytes(name_bytes) = unsafe { view_cell(name_cell) }
        && name_bytes.first() != Some(&b'\\')
        && let Some(stored_cell) = unsafe { find_stored_cell(store_cell, name_bytes) }
    {
        // Safety: the target is a cell with no value; a stored cell has one.
        unsafe {
            if is_reading {
                copy_cell(target_cell, stored_cell);
            } else {
                *target_cell = ValueCell {
                    cell_payload: 0,
                    cell_tag: u64::from(FALSE_TAG + 1),
                };
            }
        }
        return 0;
    }
    let constant_kind = if is_reading {
        ConstantKind::ReadValue
    } else {
        ConstantKind::CheckExists
    };
    // Safety: the caller's promises are find_constant's.
    let named_constant = match unsafe { find_constant(name_cell, store_cell, constant_kind, notice_list) } {
        Ok(named_constant) => named_constant,
        Err(function_failure) => return write_function_failure(function_failure),
    };
    let stored_cell = match named_constant {
        NamedConstant::ScriptConstant(name_bytes) => {
            // Safety: `store_cell` is the program's cell for its constants.
            let stored_cell = unsafe { find_stored_cell(store_cell, name_bytes) };
            if is_reading && stored_cell.is_none() {
                return write_function_failure(FunctionFailure::UndefinedConstant(name_bytes));
            }
            stored_cell
        }
        NamedConstant::KnownValue(ValueView::TextBytes(text_bytes)) if is_reading => {
            // `PHP_EOL`: a string of its own, for the target.
            // Safety: the block is as long as the bytes; the target is a
            // cell with no value.
            unsafe {
                let text_block = text_heap::allocate_text(
                    crate::value_cells::find_heap_state(),
                    text_bytes.len() as u64,
                );
                if text_block.is_null() {
                    return write_failure(crate::script_memory::find_text_failure());
                }
                core::ptr::copy_nonoverlapping(
                    text_bytes.as_ptr(),
                    text_heap::find_text_bytes(text_block),
                    text_bytes.len(),
                );
                (*text_block).text_length = text_bytes.len() as u64;
                *target_cell = ValueCell {
                    cell_payload: text_block as u64,
                    cell_tag: u64::from(crate::native_layout::TEXT_TAG),
                };
            }
            return 0;
        }
        NamedConstant::KnownValue(known_value) => {
            let (cell_payload, cell_tag) = match (is_reading, known_value) {
                (false, _) => (0, FALSE_TAG + 1),
                (true, ValueView::BooleanValue(boolean_value)) => {
                    (0, FALSE_TAG + u8::from(boolean_value))
                }
                (true, ValueView::IntegerNumber(integer_value)) => (integer_value as u64, INTEGER_TAG),
                (true, ValueView::FloatNumber(float_value)) => (float_value.to_bits(), FLOAT_TAG),
                (true, _) => (0, NULL_TAG),
            };
            // Safety: the target is a cell with no value; no string is
            // written, so nothing is counted.
            unsafe {
                *target_cell = ValueCell {
                    cell_payload,
                    cell_tag: u64::from(cell_tag),
                };
            }
            return 0;
        }
        NamedConstant::PhpConstant => {
            // Safety: the target is a cell with no value.
            unsafe { write_boolean(target_cell, true) };
            return 0;
        }
        NamedConstant::MissingConstant => {
            // Safety: the target is a cell with no value.
            unsafe { write_boolean(target_cell, false) };
            return 0;
        }
    };
    // Safety: the target is a cell with no value; a stored cell has one.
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

/// What the string of a name names, by PHP's rules.
///
/// # Safety
/// `name_cell` has a value.
unsafe fn find_constant<'name>(
    name_cell: *const ValueCell,
    store_cell: *mut ValueCell,
    constant_kind: ConstantKind,
    notice_list: &NoticeList,
) -> Result<NamedConstant<'name>, FunctionFailure<'name>> {
    // Safety: the scratch room is a fixed field of the program's memory,
    // larger than a ValueBuffer, which nothing else uses while the name
    // that may be written there is used.
    let value_buffer = unsafe { &mut *(SCRATCH_ADDRESS as *mut ValueBuffer) };
    find_named_constant(
        // Safety: the caller gives a cell with a value.
        unsafe { view_cell(name_cell) },
        constant_kind,
        value_buffer,
        // One the script made is never PHP's (`define` refuses PHP's); the
        // filter says at once that most names are none of PHP's.
        |name_bytes| {
            PHP_NAME_FILTER.may_have(name_bytes)
                && find_sorted_line(PHP_CONSTANT_NAMES, name_bytes)
                // Safety: `store_cell` is the program's cell for its constants.
                && unsafe { find_stored_cell(store_cell, name_bytes) }.is_none()
        },
        notice_list,
    )
}

/// `true` or `false` in a cell with no value.
///
/// # Safety
/// `target_cell` is a cell.
unsafe fn write_boolean(target_cell: *mut ValueCell, boolean_value: bool) {
    // Safety: the caller gives a cell with no value to let go of.
    unsafe {
        *target_cell = ValueCell {
            cell_payload: 0,
            cell_tag: u64::from(FALSE_TAG + u8::from(boolean_value)),
        };
    }
}
