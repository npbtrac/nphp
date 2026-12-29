//! The closures of a compiled program (epic 19, story 5): what makes one,
//! and what finds the function a call of one runs.

use crate::array_items::ItemValue;
use crate::closure_blocks::{ClosureValue, ClosureView};
use crate::native_layout::{ASKED_SHARING_ADDRESS, ASKED_SHARING_COUNT, CALLED_CLOSURE_ADDRESS, EVAL_CLOSURE_ADDRESS, REFERENCE_TAG, UNSET_TAG};
use crate::php_messages::{E_WARNING, ThrownClass};
use crate::reference_blocks::{AskedUse, ReferenceValue, SpreadSharing, find_unbuilt_text};
use crate::value_cells::{
    OWN_LIMIT_KIND, ValueCell, copy_cell, keep_message, read_cell_words, read_tag, release_value, write_failure, write_stop,
};
use crate::value_rules::{EVAL_FUNCTION_BASE, find_closure_address};

/// See [`EvalClosureRoutine`].
pub const SHARING_QUESTION: u64 = 2;

/// The routine of the piece for `eval` for its closures: a mark, and 0, to
/// find the number of the mark's function; the number of a function and 1,
/// to find its mark; or that and [`SHARING_QUESTION`], for the address of
/// where the bytes are that say what it takes by reference, or 0.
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

/// What a function takes and gives by reference that a call found, by its
/// number; `None` for one that takes and gives values, and for the
/// program's own, of which its code knows.
fn find_sharing_bytes(function_number: i64) -> Option<FoundSharing> {
    let function_number = resolve_closure(function_number);
    if function_number < EVAL_FUNCTION_BASE {
        return None;
    }
    // Safety: the fields are in the program's memory, which this one thread
    // reads and writes.
    let [asked_number, sharing_address] = unsafe { &mut *find_asked_entry(function_number) };
    if *asked_number != function_number {
        *sharing_address =
            ask_eval_piece((function_number - EVAL_FUNCTION_BASE) as u64, SHARING_QUESTION);
        *asked_number = function_number;
    }
    // Safety: that piece keeps it for good, or gives 0.
    unsafe { (*sharing_address as *const FoundSharing).as_ref().copied() }
}

/// The entry of [`ASKED_SHARING_ADDRESS`] for this function: its number,
/// when it is there, and where what it takes by reference is.
#[inline(always)]
fn find_asked_entry(function_number: i64) -> *mut [i64; 2] {
    let entry_index = function_number as usize % ASKED_SHARING_COUNT;
    (ASKED_SHARING_ADDRESS as *mut [i64; 2]).wrapping_add(entry_index)
}

fn find_outside_sharing(function_number: i64) -> Option<SpreadSharing<'static>> {
    let found_sharing = find_sharing_bytes(function_number)?;
    // Safety: the bytes are kept for good, and stay as they are while the
    // question is answered.
    Some(SpreadSharing::read_bytes(unsafe {
        core::slice::from_raw_parts(found_sharing.sharing_bytes, found_sharing.sharing_length as usize)
    }))
}

/// [`crate::script_bytecode::CodeInstruction::AskParameter`] of the
/// function `function_number`: its parameter with the name of
/// `place_number` bytes at `parameter_name`, or, when that is null, the one
/// at that place; -1 stands for anything it takes or gives by reference.
///
/// # Safety
/// The name's bytes are readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_ask_parameter(
    function_number: i64,
    parameter_name: *const u8,
    place_number: i64,
    asked_use: u64,
) -> AskedAnswer {
    // Safety: the field is in the program's memory.
    let [asked_number, sharing_address] = unsafe { *find_asked_entry(function_number) };
    if asked_number == function_number && parameter_name.is_null() && place_number >= 0 {
        // Safety: the piece for `eval` keeps it for good, or gave 0.
        let is_shared = unsafe { (sharing_address as *const FoundSharing).as_ref() }.is_some_and(|found_sharing| {
            // Safety: as above.
            SpreadSharing::read_bytes(unsafe {
                core::slice::from_raw_parts(found_sharing.sharing_bytes, found_sharing.sharing_length as usize)
            })
            .is_shared(place_number as usize)
        });
        if !is_shared || asked_use == AskedUse::GiveAnswer as u64 {
            return AskedAnswer {
                message_length: 0,
                is_shared: u64::from(is_shared),
            };
        }
    }
    // Safety: as this function's contract.
    unsafe { answer_question(function_number, parameter_name, place_number, asked_use) }
}

/// [`nphp_ask_parameter`] of any function, in any way.
///
/// # Safety
/// The name's bytes are readable.
#[inline(never)]
unsafe fn answer_question(
    function_number: i64,
    parameter_name: *const u8,
    place_number: i64,
    asked_use: u64,
) -> AskedAnswer {
    let no_answer = AskedAnswer {
        message_length: 0,
        is_shared: 0,
    };
    let Some(spread_sharing) = find_outside_sharing(function_number) else {
        return no_answer;
    };
    let argument_position = if !parameter_name.is_null() {
        // Safety: the caller's promise.
        let name_bytes = unsafe { core::slice::from_raw_parts(parameter_name, place_number as usize) };
        spread_sharing.find_position(name_bytes)
    } else {
        usize::try_from(place_number).ok()
    };
    let refuse_callee = || write_stop(OWN_LIMIT_KIND, |message_writer| {
        message_writer.write_bytes(find_unbuilt_text(false).as_bytes())
    });
    let message_length = match argument_position {
        None if parameter_name.is_null() => refuse_callee(),
        Some(argument_position) if spread_sharing.is_shared(argument_position) => match asked_use {
            _ if asked_use == AskedUse::RefuseValue as u64 => write_stop(ThrownClass::Error as u8, |message_writer| {
                spread_sharing.write_refusal(argument_position, message_writer)
            }),
            _ if asked_use == AskedUse::WarnValue as u64 => {
                keep_message(E_WARNING, |message_writer| {
                    spread_sharing.write_warning(argument_position, message_writer)
                });
                0
            }
            _ if asked_use == AskedUse::RefuseUnbuilt as u64 => refuse_callee(),
            _ => 0,
        },
        _ => return no_answer,
    };
    AskedAnswer {
        message_length,
        is_shared: 1,
    }
}

/// Refuses a function of other code that takes or gives anything by
/// reference, where PHP itself is to call it: 0, or the length of the
/// message.
pub(crate) fn refuse_shared_callee(function_number: i64) -> u64 {
    match find_sharing_bytes(function_number) {
        Some(_) => write_stop(OWN_LIMIT_KIND, |message_writer| {
            message_writer.write_bytes(find_unbuilt_text(true).as_bytes())
        }),
        None => 0,
    }
}

/// What [`nphp_ask_parameter`] gives, in two registers.
#[repr(C)]
pub struct AskedAnswer {
    message_length: u64,
    is_shared: u64,
}

/// The bytes that say how the function `function_number`, one of other
/// code, takes the values of a call in the way `sharing_way`: what
/// `nphp_share_spread` reads. No bytes when it takes and gives values.
#[unsafe(no_mangle)]
pub extern "C" fn nphp_find_sharing(function_number: i64, sharing_way: u64) -> FoundSharing {
    let Some(found_sharing) = find_sharing_bytes(function_number) else {
        return FoundSharing {
            sharing_length: 0,
            sharing_bytes: core::ptr::null_mut(),
        };
    };
    // Safety: the bytes are kept for good, and nothing else looks at them
    // meanwhile.
    let sharing_bytes = unsafe {
        core::slice::from_raw_parts_mut(found_sharing.sharing_bytes, found_sharing.sharing_length as usize)
    };
    SpreadSharing::write_way(sharing_bytes, sharing_way as u8);
    found_sharing
}

/// Where the bytes are that [`SpreadSharing`] reads: the piece for `eval`
/// keeps one for each function asked about.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct FoundSharing {
    pub(crate) sharing_length: u64,
    pub(crate) sharing_bytes: *mut u8,
}

fn ask_eval_piece(given_number: u64, asked_kind: u64) -> i64 {
    // Safety: only the piece for `eval`, which made what is asked about,
    // writes this field, with a routine of this type.
    let closure_routine: EvalClosureRoutine =
        unsafe { core::mem::transmute(*(EVAL_CLOSURE_ADDRESS as *const u64)) };
    closure_routine(given_number, asked_kind)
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
    let closure_value = ClosureValue::create_filled(
        (function_index as i64, 0, false),
        value_count as usize,
        // Safety: the caller's promise; each value has one owner.
        |value_index| unsafe {
            let value_cell = first_cell.add(value_index);
            let item_value = ItemValue::take_cell(read_cell_words(value_cell));
            (*value_cell).cell_tag = u64::from(UNSET_TAG);
            item_value
        },
    );
    let Some(closure_value) = closure_value else {
        return write_failure(crate::script_memory::find_text_failure());
    };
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
