//! Where the calls of a compiled program are made: what the return
//! addresses in the frames (`rbp`) say, for the stack traces of
//! `runtime/stop_reports.rs` and the messages of `runtime/type_checks.rs`.
//!
//! The records nphp writes in the program's constant data (all numbers
//! little-endian):
//! - a place: the line (4 bytes), the length of the file's path below
//!   the site's root (4, with [`STRICT_PLACE_FLAG`] and
//!   [`INTERNAL_PLACE_FLAG`] in its top bits), the address of the record of the call copied
//!   there (8; 0 for none), the address of the path's bytes (8), which the
//!   places of a file share;
//! - a call copied into its caller: the call's line (4), the length of
//!   the function's name (4), how many parameters (4), the length of the
//!   caller's file's path (4), one more than how many values
//!   `call_user_func` gave when it made the call (8, 0 for none), the
//!   address of the record of the copied call whose body makes this one
//!   (8, 0 for none: [`INLINE_HEADER_SIZE`] bytes in all), for each parameter where its
//!   value is (16: a kind, then a value; see [`read_parameter_view`]),
//!   then the name's bytes and the path's, and what the frame of
//!   `call_user_func` shows: its function's name, then for each value its
//!   parameter (4) and its name, each name after its length (4);
//! - a call by name: [`FoundRecord`];
//! - a call: the address of its place (8; 0 for none), the length of the
//!   function's name (4), how many parameters (4), the size of the
//!   frame (8, for an entrance of calls by name), the name's bytes;
//! - an include: the address of its place (8), the length of its word
//!   (`include`, 4), the length of the file's path (4), the word's bytes
//!   and the path's;
//! - the table of call places, sorted by address: how many (8), then for
//!   each the return address (8), its kind (8, [`CALL_KIND`] ...) and
//!   the address of its record (8).
//!
//! Texts nphp knows when it compiles may hold a file's path below the
//! root between [`PATH_START`] and [`PATH_END`]: the root is put before
//! it when the text is printed.

use crate::array_blocks::ArrayView;
use crate::named_calls::NamedState;
use crate::native_layout::{
    DATA_ADDRESS, INTERNAL_PLACE_FLAG, PLACE_LENGTH_MASK, PLACE_PATH_OFFSET, STRICT_PLACE_FLAG, TRACE_TABLE_FIELD,
};
use crate::value_cells::ValueCell;
use crate::value_rules::{
    ARRAY_CALL_FUNCTION, SPREAD_ARRAY_CALL, SPREAD_CALL, USER_CALL_FUNCTION,
};

/// The bytes of a copied call's record before its parameters.
pub const INLINE_HEADER_SIZE: usize = 32;

/// Marks the start and the end of a path below the site's root in a text
/// nphp wrote when it compiled.
pub const PATH_START: u8 = 1;
pub const PATH_END: u8 = 2;

/// The kinds of the table of call places: a call written in the script
/// (its record is a call's), an entrance of calls by name (a call's
/// record, with the frame's size), a call by name (a [`FoundRecord`]).
pub const CALL_KIND: u64 = 0;
pub const ENTRANCE_KIND: u64 = 1;
pub const FOUND_KIND: u64 = 2;
/// As [`FOUND_KIND`], for a call whose last values have names: what it
/// keeps on the stack is above its return address
/// (`runtime/named_arguments.rs`).
pub const NAMED_KIND: u64 = 4;
/// The return address in the program's routine that calls a function for
/// the runtime (an error handler, a function for the end): the place the
/// call shows is the 8 bytes above it (0: none, `[internal function]`).
pub const HANDLER_KIND: u64 = 3;
/// The return address in the program's routine that calls a function for
/// code from `eval`, which kept who calls at [`CALL_RULE_ADDRESS`].
pub const EVAL_KIND: u64 = 5;

/// What a call keeps that code from `eval` makes of a function of the
/// script, at [`crate::native_layout::EVAL_GUARD_ADDRESS`] while it runs. An
/// error in the function has the interpreters' frames in its stack trace
/// too, which only they know: `runtime/stop_reports.rs` hands them the
/// report instead of printing it, and the compiled code goes back to the
/// call, which gives [`KEPT_REPORT_LENGTH`].
#[repr(C)]
pub struct EvalGuard {
    /// The stack where the call is made, which the compiled code writes.
    pub stack_pointer: u64,
    /// Takes the next bytes of a part of the report (a [`ReportPart`]'s
    /// number, the bytes, how many).
    pub keep_routine: unsafe extern "C" fn(u64, *const u8, u64),
}

/// In place of the length of a message: the report of the error is in the
/// parts [`EvalGuard::keep_routine`] took.
pub const KEPT_REPORT_LENGTH: u64 = u64::MAX;

/// The parts of a report code from `eval` has a share in, in the order they
/// are written: the message with its place, up to the frames; each frame
/// after a 0 byte, one whose place is not known yet starting with
/// [`crate::value_cells::PLACE_FRAME_MARK`]; what follows the frames.
#[derive(Clone, Copy, PartialEq)]
#[repr(u64)]
pub enum ReportPart {
    ReportHead = 0,
    CallFrames = 1,
    ReportTail = 2,
}

/// The name of a call of `call_user_func`, and where its values are.
pub type UserValues = (&'static str, *const ValueCell, usize);

/// The record of a call by name: its place, then where the number of the
/// function it found and the first of its values are (a kind and a value
/// each, as [`read_parameter_cell`] reads them), and how many values.
#[repr(C)]
pub struct FoundRecord {
    pub place_record: *const u8,
    callee_place: [u64; 2],
    argument_place: [u64; 2],
    argument_count: u64,
}

impl FoundRecord {
    /// The name and the values of the call when it is one of
    /// `call_user_func` or `call_user_func_array` that a name or the
    /// values of an array give, which PHP shows as a call of its own, in
    /// the frame `frame_pointer`.
    ///
    /// # Safety
    /// The record is one nphp wrote, of a call that runs in that frame.
    pub unsafe fn find_user_values(&self, frame_pointer: u64) -> Option<UserValues> {
        let first_cell = read_parameter_cell(self.argument_place, frame_pointer);
        // Safety: the callee's slot holds the number found while the call
        // runs; of a call with the values of an array, the first value is
        // the number, and the second the array, a list by then.
        unsafe {
            let callee_cell = read_parameter_cell(self.callee_place, frame_pointer);
            match (*callee_cell).cell_payload as i64 {
                SPREAD_CALL | SPREAD_ARRAY_CALL => {
                    let own_name = find_user_name((*first_cell).cell_payload as i64)?;
                    let array_view = ArrayView::from_address((*first_cell.add(1)).cell_payload);
                    let first_item = array_view.find_first_item()?;
                    Some((
                        own_name,
                        first_item as *const ValueCell,
                        array_view.count_elements(),
                    ))
                }
                function_number => Some((
                    find_user_name(function_number)?,
                    first_cell,
                    self.argument_count as usize,
                )),
            }
        }
    }
}

/// The name of `call_user_func` or `call_user_func_array`, by its number.
fn find_user_name(function_number: i64) -> Option<&'static str> {
    match function_number {
        USER_CALL_FUNCTION => Some("call_user_func"),
        ARRAY_CALL_FUNCTION => Some("call_user_func_array"),
        _ => None,
    }
}

/// The cell a kind and a value name: 0, at `value` bytes from the frame's
/// start; 1, at the address `value`.
pub fn read_parameter_cell([cell_kind, cell_value]: [u64; 2], frame_pointer: u64) -> *const ValueCell {
    match cell_kind {
        0 => frame_pointer.wrapping_add(cell_value) as *const ValueCell,
        _ => cell_value as *const ValueCell,
    }
}

/// What made the call of the function whose frame is asked for
/// ([`find_call_origin`]).
pub enum CallOrigin {
    /// The code at this place's record.
    ScriptCode(*const u8),
    /// Code from `eval`.
    EvalCode,
    /// PHP itself.
    PhpFunction,
}

/// What made the call whose function's frame is `frame_pointer`.
///
/// # Safety
/// `frame_pointer` is the frame of a function that runs.
pub unsafe fn find_call_origin(frame_pointer: u64) -> CallOrigin {
    // Safety: a frame has its return address and its caller's frame just
    // below it; the records are those the table names.
    unsafe {
        let return_address = *((frame_pointer - 16) as *const u64);
        let caller_frame = *((frame_pointer - 8) as *const u64);
        let Some((call_kind, call_record)) = find_call_place(return_address) else {
            return CallOrigin::PhpFunction;
        };
        if call_kind == CALL_KIND {
            return CallOrigin::ScriptCode(*(call_record as *const u64) as *const u8);
        }
        // An entrance of calls by name: the call is above its frame.
        let frame_size = u64::from(*(call_record.add(16) as *const u32));
        let outer_address = frame_pointer + frame_size + 8;
        match find_call_place(*(outer_address as *const u64)) {
            Some((FOUND_KIND, found_record)) => {
                let found_record = &*(found_record as *const FoundRecord);
                match found_record.find_user_values(caller_frame) {
                    Some(_) => CallOrigin::PhpFunction,
                    None => CallOrigin::ScriptCode(found_record.place_record),
                }
            }
            Some((NAMED_KIND, found_place)) => {
                let named_state = (outer_address + 8) as *const NamedState;
                if (*named_state).is_user_call() {
                    CallOrigin::PhpFunction
                } else {
                    CallOrigin::ScriptCode(found_place)
                }
            }
            Some((HANDLER_KIND, _)) => {
                let handler_place = *((outer_address + 8) as *const u64) as *const u8;
                if is_internal_place(handler_place) {
                    CallOrigin::PhpFunction
                } else {
                    CallOrigin::ScriptCode(handler_place)
                }
            }
            Some((EVAL_KIND, _)) => CallOrigin::EvalCode,
            _ => CallOrigin::PhpFunction,
        }
    }
}

/// The flags of a place's record ([`STRICT_PLACE_FLAG`],
/// [`INTERNAL_PLACE_FLAG`]).
///
/// # Safety
/// As [`read_place`].
pub unsafe fn read_place_flags(place_record: *const u8) -> u32 {
    // Safety: as this function's contract.
    unsafe { *(place_record.add(4) as *const u32) & !PLACE_LENGTH_MASK }
}

/// Whether the file of a place has `declare(strict_types=1)`.
///
/// # Safety
/// As [`read_place`]; the record is not null.
pub unsafe fn is_strict_place(place_record: *const u8) -> bool {
    // Safety: as this function's contract.
    unsafe { read_place_flags(place_record) & STRICT_PLACE_FLAG != 0 }
}

/// Whether one of PHP's functions runs at a place, or it is none.
///
/// # Safety
/// As [`read_place`].
pub unsafe fn is_internal_place(place_record: *const u8) -> bool {
    // Safety: as this function's contract.
    place_record.is_null() || unsafe { read_place_flags(place_record) } & INTERNAL_PLACE_FLAG != 0
}

/// A place's line, its file's path below the root, and the record of the
/// call copied there (null for none).
///
/// # Safety
/// `place_record` is a record of a place nphp wrote.
pub unsafe fn read_place<'record>(place_record: *const u8) -> (u32, &'record [u8], *const u8) {
    if place_record.is_null() {
        return (0, b"", core::ptr::null());
    }
    // Safety: a record nphp wrote has its line, its path's length, the
    // address of a copied call, then that of so many bytes of path.
    unsafe {
        let place_line = *(place_record as *const u32);
        let part_length = (*(place_record.add(4) as *const u32) & PLACE_LENGTH_MASK) as usize;
        let inline_record = *(place_record.add(8) as *const u64) as *const u8;
        let path_start = *(place_record.add(PLACE_PATH_OFFSET) as *const u64) as *const u8;
        (
            place_line,
            core::slice::from_raw_parts(path_start, part_length),
            inline_record,
        )
    }
}

/// The file's path below the root and the line of a copied call, from its
/// record.
///
/// # Safety
/// As [`write_inline_frame`]'s record.
pub unsafe fn read_inline_place<'record>(inline_record: *const u8) -> (&'record [u8], u32) {
    // Safety: as this function's contract.
    unsafe {
        let call_line = *(inline_record as *const u32);
        let name_length = *(inline_record.add(4) as *const u32) as usize;
        let parameter_count = *(inline_record.add(8) as *const u32) as usize;
        let part_length = *(inline_record.add(12) as *const u32) as usize;
        let part_start = inline_record.add(INLINE_HEADER_SIZE + 16 * parameter_count + name_length);
        (core::slice::from_raw_parts(part_start, part_length), call_line)
    }
}

/// The kind and the record of the call place whose return address is
/// `return_address`, from the program's table.
pub fn find_call_place(return_address: u64) -> Option<(u64, *const u8)> {
    // The field holds where the table's address is.
    // Safety: the field is in the program's data, written when it starts.
    let trace_link = unsafe { *((DATA_ADDRESS + u64::from(TRACE_TABLE_FIELD)) as *const u64) };
    if trace_link == 0 {
        return None;
    }
    // Safety: the field points to where nphp keeps the table's address.
    let trace_table = unsafe { *(trace_link as *const u64) };
    // Safety: the table nphp wrote starts with how many entries.
    let entry_count = unsafe { *(trace_table as *const u64) } as usize;
    // Safety: the table's entries follow its count, three words each.
    let entry_items =
        unsafe { core::slice::from_raw_parts((trace_table + 8) as *const [u64; 3], entry_count) };
    let entry_index = entry_items
        .binary_search_by_key(&return_address, |table_entry| table_entry[0])
        .ok()?;
    // The index is one the search found in the slice.
    let [_, call_kind, call_record] = entry_items[entry_index];
    Some((call_kind, call_record as *const u8))
}
