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

use crate::extension_links::read_extension_constant;
use crate::array_blocks::{ArrayFailure, ArrayValue};
use crate::array_items::ItemValue;
use crate::function_names::write_function_failure;
use crate::name_lists;
use crate::native_layout::{FALSE_TAG, FLOAT_TAG, INTEGER_TAG, NULL_TAG, SCRATCH_ADDRESS, TEXT_TAG};
use crate::php_messages::{E_WARNING, NoticeList};
use crate::text_heap::{self, TextBlock};
use crate::value_cells::{ValueCell, copy_cell, keep_message, read_tag, view_cell, write_failure};
use crate::value_rules::{
    ConstantKind, FunctionFailure, MAX_CONSTANTS, NamedConstant, OperationFailure, ValueBuffer,
    NameFilter, PhpName, ValueView, find_named_constant, find_sorted_line,
};
use crate::variable_names::{StoreFailure, find_stored_cell, make_stored_cell, visit_ordered_cells};

/// Says at once that most names are none of PHP's constants.
static PHP_NAME_FILTER: NameFilter = NameFilter::create_filter(name_lists::CONSTANT_NAMES);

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

/// Adds the constants the script made to an array, by name, in the order
/// they were made.
///
/// # Safety
/// `store_cell` is the program's cell for its constants.
pub(crate) unsafe fn add_own_constants(
    own_array: &mut ArrayValue,
    store_cell: *mut ValueCell,
) -> Result<(), ArrayFailure> {
    let mut add_result = Ok(());
    // Safety: the caller's promise; a constant has a value.
    let is_listed = unsafe {
        visit_ordered_cells(store_cell, |constant_name, constant_cell| {
            if add_result.is_ok() {
                add_result = crate::scope_rules::add_named_item(
                    own_array,
                    constant_name,
                    ItemValue::copy_from(constant_cell),
                );
            }
        })
    };
    if is_listed { add_result } else { Err(ArrayFailure::MemoryShortage) }
}

/// The longest name [`nphp_read_constant_named`] puts together on the
/// stack.
const JOINED_NAME_SIZE: usize = 64;
/// What `defined` gives for a constant it finds.
static TRUE_CELL: ValueCell = ValueCell {
    cell_payload: 0,
    cell_tag: FALSE_TAG as u64 + 1,
};

/// `defined(<name>)` (`is_reading` 0) or `constant(<name>)`, where the
/// name is the string or whole number in `right_cell` after the
/// `left_length` bytes at `left_bytes` (none for a variable alone), and
/// the call's own slots are read nowhere else: a constant `define` made
/// goes into `target_cell` (`true` for `defined`), with no call made and
/// no string joined. 0 when it was found; 1, with nothing done, when it
/// wasn't, the right side is of another type, the name starts with `\`
/// or doesn't fit: the code written for the call then runs, with PHP's
/// messages.
///
/// # Safety
/// `target_cell` and `right_cell` are cells, the right one with a value;
/// `left_bytes` is `left_length` bytes of constant data; `store_cell` is
/// the program's cell for its constants.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_read_constant_named(
    target_cell: *mut ValueCell,
    right_cell: *const ValueCell,
    store_cell: *mut ValueCell,
    left_bytes: *const u8,
    left_length: u64,
    is_reading: u64,
) -> u64 {
    let mut integer_buffer = [0u8; 20];
    // Safety: the right cell has a value of its type.
    let right_bytes = match unsafe { view_cell(right_cell) } {
        ValueView::TextBytes(text_bytes) => text_bytes,
        ValueView::IntegerNumber(integer_number) => {
            crate::value_rules::format_integer(integer_number, &mut integer_buffer)
        }
        _ => return 1,
    };
    let left_length = left_length as usize;
    let name_length = left_length + right_bytes.len();
    // Not cleared first: only the bytes written are read.
    let mut name_buffer = core::mem::MaybeUninit::<[u8; JOINED_NAME_SIZE]>::uninit();
    let name_bytes = if left_length == 0 {
        right_bytes
    } else {
        if name_length > JOINED_NAME_SIZE {
            return 1;
        }
        let buffer_start = name_buffer.as_mut_ptr() as *mut u8;
        // Safety: the caller gives `left_length` bytes of constant data,
        // both parts fit in the buffer, and the name is the bytes written.
        unsafe {
            crate::runtime_support::copy_text_part(buffer_start, left_bytes, left_length);
            crate::runtime_support::copy_text_part(
                buffer_start.add(left_length),
                right_bytes.as_ptr(),
                right_bytes.len(),
            );
            core::slice::from_raw_parts(buffer_start, name_length)
        }
    };
    if name_bytes.first() == Some(&b'\\') {
        return 1;
    }
    // Safety: `store_cell` is the program's cell for its constants.
    let Some(stored_cell) = (unsafe { crate::variable_names::find_stored_inline(store_cell, name_bytes) })
    else {
        return 1;
    };
    let source_cell = if is_reading != 0 {
        stored_cell as *const ValueCell
    } else {
        &raw const TRUE_CELL
    };
    // Safety: the target is a cell; a stored cell has a value.
    unsafe {
        if read_tag(source_cell) >= TEXT_TAG || read_tag(target_cell) >= TEXT_TAG {
            copy_cell(target_cell, source_cell);
        } else {
            // Neither holds a string or an array: nothing to count or let go of.
            *target_cell = ValueCell {
                cell_payload: (*source_cell).cell_payload,
                cell_tag: (*source_cell).cell_tag,
            };
        }
    }
    0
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
            if let Some(constant_value) = read_extension_constant(name_bytes) {
                return PhpName::KnownValue(constant_value);
            }
            if PHP_NAME_FILTER.may_have(name_bytes)
                && find_sorted_line(name_lists::view_constant_names(), name_bytes)
                // Safety: `store_cell` is the program's cell for its constants.
                && unsafe { find_stored_cell(store_cell, name_bytes) }.is_none()
            {
                PhpName::MissingValue
            } else {
                PhpName::OtherName
            }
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
