//! Functions found by name (`$name(...)`, `call_user_func`,
//! `function_exists`, `is_callable`) and the values of a call
//! (`func_num_args`, `func_get_arg`), in a compiled program: part of the
//! runtime's piece for names (`names_runtime.rs`).
//!
//! nphp writes a table of the script's functions in the program's
//! constant data: how many, then for each its name in lower case (where
//! its bytes are from the table's start, and their length), its number,
//! whether it is on from the start (bit 0), and where its record is; the
//! names' bytes follow, then the records ([`FunctionRecord`]).
//! A function of an included file is on once its switch, a byte of the
//! program's memory, is. nphp's own functions and PHP's other names are
//! known here. One declared inside an `if`, a loop or a function is on
//! once its declaration ran ([`nphp_declare_function`]): a name with
//! several declarations has an entry for each, and at most one is on.
//!
//! A function that asks for its call's values has two hidden cells after
//! its temporary values: how many values the call gave, then a list of
//! those past the parameters ([`STORE_TAG`]), which the end of the
//! function lets go of.
//!
//! The messages are those of interpreter mode: both write them with
//! `value_rules.rs`.

use core::fmt::Write;
use crate::closure_calls::{enter_closure, refuse_shared_callee};
use crate::error_handlers::retain_closure;
use crate::native_layout::{CLOSURE_TAG, HIDDEN_NAME_LENGTH};
use crate::array_blocks::{ArrayFailure, ArrayValue, ArrayView};
use crate::array_items::ItemValue;
use crate::constant_names::{define_constant, find_constant_value};
use crate::error_handlers::{
    DECLINED_LEVEL_FLAG, HANDLER_ANSWER_MASK, HANDLER_FAILED, HANDLER_TAKEN, HandlerEntry,
    call_level_handler, create_handler_state, find_handler_state, find_level_handler,
};
use crate::value_types::CallRule;
use crate::name_lists;
use crate::native_layout::{EXTENSION_NAME_INDEX, EXTENSION_RECORD_LINE, USER_CALL_ADDRESS};
use crate::native_layout::{FUNCTION_ENTRIES_START, FUNCTION_ENTRY_SIZE, FUNCTION_FILTER_SIZE, FUNCTION_FILTER_START};
use crate::native_layout::{CALL_RULE_ADDRESS, SHARED_PARAMETER_FLAG, SHARED_REST_FLAG, SHARED_RESULT_FLAG, 
    ARRAY_TAG, ERROR_LEVEL_ADDRESS, EVAL_CALL_ADDRESS, EVAL_FIND_ADDRESS, EVAL_PLACE_ADDRESS, FAILED_CALL_TAG, FALSE_TAG, INTEGER_TAG,
    PENDING_ADDRESS,
    NULL_TAG, ARRAY_CALL_ADDRESS, TEXT_CALL_ADDRESS, NUMBER_CALL_ADDRESS, SCRATCH_ADDRESS, STORE_TAG, TEXT_TAG, TRUE_TAG, UNSET_TAG,
};
use crate::php_messages::{
    E_ALL, E_DEPRECATED, E_USER_DEPRECATED, E_USER_ERROR, E_USER_NOTICE, E_USER_WARNING, E_WARNING, NoticeList, write_log_message,
};
use crate::php_settings::{
    OwnSetting, SettingChange, SettingPlace, change_setting, find_setting_value, read_quantity,
    restore_setting, write_failed_limit, write_limit_warning,
};
use crate::program_settings::{
    FixedValue, ProgramPlace, find_fixed_value, read_config_entry, read_loaded_file, read_own_block,
    read_scanned_files, write_level_value, write_own_block,
};
use crate::text_heap::{self, TextBlock};
use crate::value_cells::{
    FATAL_KIND, UserCall, ValueCell, allocate_uncounted, append_call_frame, copy_cell, find_heap_state, find_held_cell, find_stop_kind,
    keep_message, keep_message_bytes, keep_notices, read_cell_words, read_tag, release_uncounted, release_value, view_cell, write_exit_call,
    write_failure, write_stop,
};
use crate::value_rules::{
    ARRAY_CALL_FUNCTION, ArgumentSpot, CALLABLE_FUNCTION, CONFIG_VALUE_FUNCTION, CONSTANT_FUNCTION, COUNT_FUNCTION, CallFailure, DEFINED_CONSTANTS_FUNCTION, DEFINED_FUNCTION, DEFINED_FUNCTIONS_FUNCTION, DEFINE_FUNCTION, DIE_FUNCTION, ERROR_LOG_FUNCTION, ERROR_REPORTING_FUNCTION, EVAL_FUNCTION_BASE, EXISTS_FUNCTION, EXIT_FUNCTION, ExitRequest, FindKind, FunctionFailure, GET_HANDLER_FUNCTION, GIVEN_VALUE, INCLUDED_FILES_FUNCTION, INI_ALTER_FUNCTION, INI_GET_FUNCTION, INI_RESTORE_FUNCTION, INI_SET_FUNCTION, LOADED_FILE_FUNCTION, MEMORY_USAGE_FUNCTION, MISSING_FUNCTION, NAMED_ARGUMENT_FAILURE, NameFilter, OWN_FUNCTION_ITEMS, OWN_NAME_FILTER, OperationFailure, PARSE_QUANTITY_FUNCTION, PEAK_USAGE_FUNCTION, PointerUse, RAND_FUNCTION, REGISTER_SHUTDOWN_FUNCTION, REQUIRED_FILES_FUNCTION, RESET_PEAK_FUNCTION, RESTORE_HANDLER_FUNCTION, SCANNED_FILES_FUNCTION, SET_HANDLER_FUNCTION, SIZE_FUNCTION, SPREAD_ARRAY_CALL, SPREAD_CALL, TIME_LIMIT_FUNCTION, TRIGGER_ERROR_FUNCTION, USER_CALL_FUNCTION, USER_ERROR_FUNCTION, ValueBuffer, ValueView, check_argument_position, check_own_count, convert_error_level, convert_exit_argument, convert_time_limit, convert_to_integer_argument, convert_to_text_argument, count_items, find_dynamic_refusal, find_log_target, find_named_function, find_own_name, find_usage_value, find_user_level, format_integer, format_value, has_php_function, is_number_function, is_same_function_name, refuse_call_values, refuse_own_argument, is_array_function, is_text_function,
};

/// More bytes than the longest name of PHP's functions has.
const MAX_PHP_NAME_LENGTH: usize = 64;
/// The flag of a function that is on from the start.
const ALWAYS_ON_FLAG: u32 = 1;
/// The places of a new list of a call's extra values.
const FIRST_LIST_CAPACITY: u64 = 4;

/// The routine of the piece for `eval` that finds a function code from
/// `eval` declared, by its name (any case): its number, or -1.
pub type EvalFindRoutine = unsafe extern "C" fn(*const u8, u64) -> i64;
/// The routine of the piece for `eval` that calls a function code from
/// `eval` declared (by the number it found) with these values, and puts
/// what it gives in the last cell: 0, or the length of a message.
pub type EvalCallRoutine = unsafe extern "C" fn(u64, *const ValueCell, u64, *mut ValueCell) -> u64;

/// The routine of the piece for numbers that calls one of its functions
/// (`runtime/numbers_runtime.rs`), and that of the piece for arrays.
pub type NumberCallRoutine = unsafe extern "C" fn(*const ValueCell, u64, i64) -> NumberPair;

/// Where a function code from `eval` declared is declared: the bytes of
/// its code's path, which stay, and the line.
#[repr(C)]
pub struct EvalPlace {
    pub path_start: *const u8,
    pub path_length: u64,
    pub declared_line: u64,
}
/// The routine of the piece for `eval` that gives the [`EvalPlace`] of a
/// function code from `eval` declared, by its name (any case).
pub type EvalPlaceRoutine = unsafe extern "C" fn(*const u8, u64, *mut EvalPlace);

/// Two numbers given back at once, in rax and rdx.
#[repr(C)]
pub struct NumberPair {
    first_number: u64,
    second_number: u64,
}

/// A call by name as the compiled code gives it to
/// [`nphp_resolve_call`], which works it out: the function's number, the
/// first of its values' cells, how many values.
#[repr(C)]
pub struct CallState {
    function_number: i64,
    argument_cells: u64,
    argument_count: u64,
}

/// The start of the list of a call's values past the parameters; its
/// cells follow, as many as `list_capacity`.
#[repr(C)]
struct ArgumentList {
    list_capacity: u64,
    list_length: u64,
    /// The string block the list is in, which the heap doesn't count.
    list_block: u64,
    header_padding: u64,
}

const _: () = assert!(core::mem::size_of::<ArgumentList>() == 32);
const _: () = assert!(core::mem::size_of::<ValueCell>() == 16);

/// Finds the function the value of `name_cell` names (`find_kind` a
/// [`FindKind`]): gives 0 and its number for a call, or 1 or 0 when it is checked; or the
/// length of the message of why it can't be called.
///
/// # Safety
/// `name_cell` has a value; `function_table` is the program's table and
/// `switch_base` its functions' switches.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_find_function(
    name_cell: *const ValueCell,
    function_table: *const u8,
    switch_base: *const u8,
    find_kind: u64,
) -> NumberPair {
    // Most calls by name are of a function found before.
    // Safety: the emitted code passes a cell with a value, and the
    // program's switches, which the found names are just before.
    if find_kind == FindKind::VariableCall as u64
        && read_tag(name_cell) == TEXT_TAG
        && let crate::value_rules::ValueView::TextBytes(name_bytes) = unsafe { view_cell(name_cell) }
        && let Some(function_number) =
            unsafe { find_kept_name(name_bytes, FindKind::VariableCall, switch_base) }
    {
        return NumberPair {
            first_number: 0,
            second_number: function_number as u64,
        };
    }
    // Safety: the caller's promise.
    unsafe { find_any_function(name_cell, function_table, switch_base, find_kind) }
}

/// [`nphp_find_function`] for the rest.
///
/// # Safety
/// As [`nphp_find_function`].
#[inline(never)]
unsafe fn find_any_function(
    name_cell: *const ValueCell,
    function_table: *const u8,
    switch_base: *const u8,
    find_kind: u64,
) -> NumberPair {
    // Can't fail: the emitted code passes the number of a `FindKind`, a constant.
    let find_kind = FindKind::find_kind_of(find_kind as u8).expect("nphp passes a kind");
    let notice_list = NoticeList::default();
    if find_kind == FindKind::ExistsCheck && read_tag(name_cell) != TEXT_TAG {
        // It is no string: PHP's error, if it is one, with the call's frame.
        // Safety: the cell has a value, the call's only one.
        let message_length = unsafe { refuse_checked_name(name_cell) };
        if message_length != 0 {
            return NumberPair {
                first_number: message_length,
                second_number: 0,
            };
        }
    }
    // Safety: the emitted code passes a cell with a value and the program's table and switches.
    let found_result = unsafe {
        find_function(view_cell(name_cell), find_kind, function_table, switch_base, &notice_list)
    };
    keep_notices(&notice_list);
    match found_result {
        Ok(found_number) => NumberPair {
            first_number: 0,
            second_number: match find_kind {
                FindKind::VariableCall
                | FindKind::UserCall
                | FindKind::HandlerCheck
                | FindKind::ArrayCall
                | FindKind::ShutdownCheck => {
                    // Can't fail: find_named_function gives a call's kinds a number or an error, never none.
                    found_number.expect("a call finds a function, or fails") as u64
                }
                FindKind::ExistsCheck | FindKind::CallableCheck => {
                    u64::from(found_number.is_some())
                }
            },
        },
        Err(message_length) => NumberPair {
            first_number: message_length,
            second_number: 0,
        },
    }
}

/// Runs a declaration of a function whose name something else can have:
/// switches the function `function_index` on and gives 0, or gives the
/// length of PHP's message when the name is taken. `function_index` is
/// [`EXTENSION_NAME_INDEX`] when an extension has the name: the program
/// needn't carry one for this.
///
/// # Safety
/// `name_start` is the function's name, `name_length` bytes, as its
/// declaration writes it; the table and switches are the program's, and
/// the function is one of the table, or has a name of PHP's, which
/// `is_php_name` (0 or 1) says: the others are not looked for among
/// PHP's names, a list that takes memory once it is read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_declare_function(
    name_start: *const u8,
    name_length: u64,
    function_table: *const u8,
    switch_base: *mut u8,
    function_index: u64,
    is_php_name: u64,
) -> u64 {
    // Safety: the emitted code passes a name of its constant data with its length.
    let function_name = unsafe { core::slice::from_raw_parts(name_start, name_length as usize) };
    // Safety: the table and switches are the program's, as the caller promises.
    let found_number = unsafe {
        if is_php_name == 0 {
            find_script_function(function_name, function_table, switch_base)
        } else {
            find_switched_function(function_name, function_table, switch_base)
        }
    };
    let is_extension_name = function_index == u64::from(EXTENSION_NAME_INDEX);
    let found_number = found_number.or(is_extension_name.then_some(MISSING_FUNCTION));
    let Some(found_number) = found_number else {
        // Safety: the program has a switch for each of its functions.
        unsafe { *switch_base.add(function_index as usize) = 1 };
        return 0;
    };
    write_stop(FATAL_KIND, |message_writer| {
        message_writer.write_str("Cannot redeclare function ")?;
        message_writer.write_bytes(function_name)?;
        message_writer.write_str("()")?;
        let declared_line = if found_number >= EVAL_FUNCTION_BASE {
            let mut eval_place = EvalPlace {
                path_start: core::ptr::null(),
                path_length: 0,
                declared_line: 0,
            };
            // Safety: the piece for `eval` found the function, so it wrote
            // this field too, with a routine of this type, which gives the
            // place of any function it found.
            unsafe {
                let place_routine: EvalPlaceRoutine =
                    core::mem::transmute(*(EVAL_PLACE_ADDRESS as *const u64));
                place_routine(name_start, name_length, &raw mut eval_place);
            }
            if eval_place.path_start.is_null() {
                return Ok(());
            }
            message_writer.write_str(" (previously declared in ")?;
            // Safety: the routine gave the path's bytes, which stay.
            message_writer.write_bytes(unsafe {
                core::slice::from_raw_parts(eval_place.path_start, eval_place.path_length as usize)
            })?;
            eval_place.declared_line
        } else {
            // Safety: the table is the program's.
            let table_place = unsafe { find_table_place(function_table, found_number) };
            // One of PHP's own is declared nowhere.
            let Some((part_bytes, declared_line)) = table_place else {
                return Ok(());
            };
            message_writer.write_str(" (previously declared in ")?;
            let mut write_result = Ok(());
            crate::site_places::visit_site_path(part_bytes, |path_piece| {
                write_result = write_result.and_then(|()| message_writer.write_bytes(path_piece));
            });
            write_result?;
            u64::from(declared_line)
        };
        write!(message_writer, ":{declared_line})")
    })
}

/// The length of the message of `function_exists([...])`, or under
/// `strict_types` of a value that is no string; 0 when it is a name.
///
/// # Safety
/// `name_cell` has a value.
#[cold]
unsafe fn refuse_checked_name(name_cell: *const ValueCell) -> u64 {
    let call_state = CallState {
        function_number: EXISTS_FUNCTION,
        argument_cells: name_cell as u64,
        argument_count: 1,
    };
    // Safety: the caller's promise.
    unsafe {
        match refuse_own_argument(
            EXISTS_FUNCTION,
            1,
            &|_| view_cell(name_cell),
            is_call_strict(),
            &NoticeList::default(),
        ) {
            Err(operation_failure) => {
                append_own_frame(write_failure(operation_failure), &call_state)
            }
            Ok(()) => 0,
        }
    }
}

/// Whether the call being made of one of nphp's own functions is under
/// `strict_types`: its file kept that ([`CALL_RULE_ADDRESS`]).
#[inline(always)]
fn is_call_strict() -> bool {
    // Safety: the field is in the program's memory.
    unsafe { *(CALL_RULE_ADDRESS as *const u64) == CallRule::StrictCode as u64 }
}

/// Works out a call by name before the compiled code makes it: checks
/// how many values nphp's own functions get, finds the function each
/// `call_user_func` names, and does what the call of one of nphp's own
/// functions does. After it, `call_state` holds either a function of
/// the script with its values, or `rand` with its minimum and maximum,
/// or [`GIVEN_VALUE`] with the payload and the type of what the call
/// gives (whose string is counted once more). Gives 0, or the length of the message of why the
/// call fails (with the frame of nphp's own function that failed).
///
/// # Safety
/// `call_state` holds a function number nphp found, and cells with
/// values; the table, the switches and the cell for the constants are
/// the program's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_resolve_call(
    call_state: *mut CallState,
    function_table: *const u8,
    switch_base: *const u8,
    constant_cell: *mut ValueCell,
) -> u64 {
    // Safety: the emitted code passes its call state, three words on its stack, which no one else uses during the call.
    let call_state = unsafe { &mut *call_state };
    call_state.function_number = enter_closure(call_state.function_number);
    // `name(...$values)`: a function of the script needs nothing else.
    if matches!(call_state.function_number, SPREAD_CALL | SPREAD_ARRAY_CALL) {
        // Safety: as this function's contract: the call's cells are the
        // number and the values.
        match unsafe { spread_call_values(call_state) } {
            0 if call_state.function_number >= 0 && call_state.function_number < EVAL_FUNCTION_BASE => return 0,
            0 => {}
            message_length => return message_length,
        }
    }
    // A function of code from `eval` checks its values itself.
    if call_state.function_number >= EVAL_FUNCTION_BASE {
        // Safety: as this function's contract.
        return unsafe { call_eval_function(call_state) };
    }
    // The usual calls of the handlers' functions and of some functions
    // for settings first; the others don't pay for a call.
    if !is_call_strict() && matches!(
        call_state.function_number,
        GET_HANDLER_FUNCTION
            | RESTORE_HANDLER_FUNCTION
            | SET_HANDLER_FUNCTION
            | TRIGGER_ERROR_FUNCTION
            | TIME_LIMIT_FUNCTION
            | INI_RESTORE_FUNCTION
            | PARSE_QUANTITY_FUNCTION
    )
        // Safety: as this function's contract.
        && let Some(message_length) = unsafe { resolve_named_call(call_state, function_table, switch_base) }
    {
        return message_length;
    }
    // Safety: as this function's contract.
    unsafe { resolve_long_call(call_state, function_table, switch_base, constant_cell) }
}

/// `name(...$values)`: the call's cells are the number of its function and
/// the array of its values; the call becomes that function's, with the
/// array's elements where they are. 0, or the length of the message of why
/// it fails.
///
/// # Safety
/// The call state is such a call's, whose cells nothing else uses.
#[inline(always)]
unsafe fn spread_call_values(call_state: &mut CallState) -> u64 {
    let is_array_call = call_state.function_number == SPREAD_ARRAY_CALL;
    // Safety: the caller's promise.
    unsafe {
        let number_cell = call_state.argument_cells as *mut ValueCell;
        let function_number = enter_closure((*number_cell).cell_payload as i64);
        match find_spread_cells(number_cell.add(1), is_array_call) {
            Ok((first_cell, value_count)) => {
                *call_state = CallState {
                    function_number,
                    argument_cells: first_cell as u64,
                    argument_count: value_count,
                };
                0
            }
            Err(message_length) => message_length,
        }
    }
}

/// `call_user_func_array(name, $values)` called by its name: as
/// [`spread_call_values`], its function found first.
///
/// # Safety
/// The call state is such a call's, with 2 cells nothing else uses; the
/// table and the switches are the program's.
#[inline(never)]
unsafe fn spread_named_call(
    call_state: &mut CallState,
    function_table: *const u8,
    switch_base: *const u8,
    notice_list: &NoticeList,
) -> u64 {
    // Safety: the caller's promise.
    unsafe {
        let name_cell = call_state.argument_cells as *mut ValueCell;
        let found_result = find_function(
            view_cell(name_cell),
            FindKind::ArrayCall,
            function_table,
            switch_base,
            notice_list,
        );
        let spread_result = match found_result {
            // Can't fail: find_named_function gives a call's kinds a number or an error, never none.
            Ok(found_number) => find_spread_cells(name_cell.add(1), true)
                .map(|spread_cells| (enter_closure(found_number.expect("a call finds a function")), spread_cells)),
            Err(message_length) => Err(message_length),
        };
        match spread_result {
            Ok((function_number, (first_cell, value_count))) => {
                *call_state = CallState {
                    function_number,
                    argument_cells: first_cell as u64,
                    argument_count: value_count,
                };
                0
            }
            Err(message_length) => append_own_frame(message_length, call_state),
        }
    }
}

/// The elements of the array in `array_cell`, one after the other, and how
/// many there are; or the length of the message of why a call can't have
/// them. An array that has them another way is made a list, in its cell.
///
/// # Safety
/// The cell has a value, and nothing else uses the cell.
#[inline(always)]
unsafe fn find_spread_cells(
    array_cell: *mut ValueCell,
    is_array_call: bool,
) -> Result<(*const ValueCell, u64), u64> {
    // Safety: the caller's promise.
    unsafe {
        if read_tag(array_cell) == ARRAY_TAG {
            let array_view = ArrayView::from_address((*array_cell).cell_payload);
            if let Some(first_item) = array_view.find_first_item() {
                return Ok((first_item as *const ValueCell, array_view.count_elements() as u64));
            }
        }
        list_spread_cells(array_cell, is_array_call)
    }
}

/// [`find_spread_cells`] of what is no list.
///
/// # Safety
/// As [`find_spread_cells`]'s.
#[cold]
#[inline(never)]
unsafe fn list_spread_cells(
    array_cell: *mut ValueCell,
    is_array_call: bool,
) -> Result<(*const ValueCell, u64), u64> {
    // Safety: the caller's promise; an item is a cell.
    unsafe {
        let array_item = &mut *(array_cell as *mut ItemValue);
        let Some(array_view) = array_item.view_array() else {
            return Err(write_failure(refuse_call_values(array_item.view_value(), is_array_call)));
        };
        if array_view.has_text_keys() {
            return Err(write_function_failure(NAMED_ARGUMENT_FAILURE));
        }
        let value_count = array_view.count_elements();
        let mut next_place = 0;
        let value_list = ArrayValue::create_list(value_count, |_| {
            // Can't fail: the array has `value_count` elements.
            let item_place = array_view.find_next_place(next_place).expect("one more element");
            next_place = item_place + 1;
            array_view.find_place_value(item_place).cloned().unwrap_or(ItemValue::NULL_VALUE)
        })
        .ok_or_else(|| write_failure(ArrayFailure::MemoryShortage.into()))?;
        // Can't fail: a list just made, with nothing taken out.
        let first_item = value_list.find_view().find_first_item().expect("a list has its values in a row");
        array_item.write_over(ItemValue::create_array(value_list));
        Ok((first_item as *const ValueCell, value_count as u64))
    }
}

/// [`resolve_quick_call`] of a function known only when it runs.
///
/// # Safety
/// As [`nphp_resolve_call`]'s.
#[inline(never)]
unsafe fn resolve_named_call(
    call_state: &mut CallState,
    function_table: *const u8,
    switch_base: *const u8,
) -> Option<u64> {
    // Safety: as this function's contract.
    unsafe { resolve_quick_call(call_state, function_table, switch_base) }
}

/// The long way of [`nphp_resolve_call`], for every function and every
/// value.
///
/// # Safety
/// As [`nphp_resolve_call`]'s.
#[inline(never)]
unsafe fn resolve_long_call(
    call_state: &mut CallState,
    function_table: *const u8,
    switch_base: *const u8,
    constant_cell: *mut ValueCell,
) -> u64 {
    let notice_list = NoticeList::default();
    let is_user_call =
        matches!(call_state.function_number, USER_CALL_FUNCTION | ARRAY_CALL_FUNCTION);
    let user_call = UserCall {
        function_number: call_state.function_number,
        first_cell: call_state.argument_cells as *const ItemValue,
        value_count: call_state.argument_count,
    };
    if is_user_call {
        // PHP makes the call that `call_user_func` asks for itself.
        // Safety: the field is in the program's memory.
        unsafe { *(CALL_RULE_ADDRESS as *mut u64) = CallRule::InternalCall as u64 };
    }
    loop {
        if let Err(function_failure) =
            check_own_count(call_state.function_number, call_state.argument_count as u32)
        {
            let message_length = write_function_failure(function_failure);
            // Safety: the call state still holds the call's own cells, `argument_count` of them.
            return unsafe { append_own_frame(message_length, call_state) };
        }
        if call_state.function_number == ARRAY_CALL_FUNCTION {
            // Safety: check_own_count let `call_user_func_array` through
            // only with 2 values, in cells of the call's own.
            match unsafe { spread_named_call(call_state, function_table, switch_base, &notice_list) } {
                0 => continue,
                message_length => return message_length,
            }
        }
        if call_state.function_number != USER_CALL_FUNCTION {
            break;
        }
        // `call_user_func(name, ...)`: the function its first value
        // names, with the others.
        // Safety: check_own_count let `call_user_func` through only with at least one value.
        let name_view = unsafe { view_cell(call_state.argument_cells as *const ValueCell) };
        // Safety: the table and switches are the program's, as the caller promises.
        let found_result = unsafe {
            find_function(name_view, FindKind::UserCall, function_table, switch_base, &notice_list)
        };
        match found_result {
            Ok(found_number) => {
                // Can't fail: find_named_function gives a call's kinds a number or an error, never none.
                call_state.function_number = enter_closure(found_number.expect("a call finds a function"));
            }
            Err(message_length) => return message_length,
        }
        call_state.argument_cells += core::mem::size_of::<ValueCell>() as u64;
        // check_own_count gave `call_user_func` at least one value.
        call_state.argument_count -= 1;
    }
    if is_user_call
        // Safety: the table is the program's, and the number was found in it.
        && unsafe { find_function_record(function_table, call_state.function_number) }
            .is_some_and(|function_record| function_record.is_extension())
    {
        // Its piece shows the call of `call_user_func` too.
        // Safety: the field is in the program's memory.
        unsafe { *(USER_CALL_ADDRESS as *mut UserCall) = user_call };
        call_state.argument_count |= crate::native_layout::USER_CALL_FLAG;
        keep_notices(&notice_list);
        return 0;
    }
    let argument_cells = call_state.argument_cells as *const ValueCell;
    let has_array = (0..call_state.argument_count as usize)
        // Safety: the call state still holds the call's own cells.
        .any(|argument_index| unsafe { read_tag(argument_cells.add(argument_index)) } == ARRAY_TAG);
    let is_strict = is_call_strict();
    if has_array || is_strict {
        let refuse_result = refuse_own_argument(
            call_state.function_number,
            call_state.argument_count as usize,
            // Safety: the call state still holds the call's own cells.
            &|argument_index| unsafe { view_cell(argument_cells.add(argument_index)) },
            is_strict,
            &notice_list,
        );
        if let Err(operation_failure) = refuse_result {
            keep_notices(&notice_list);
            let message_length = write_failure(operation_failure);
            // Safety: as above.
            return unsafe { append_own_frame(message_length, call_state) };
        }
    }
    // Safety: the call state holds a function and its cells with values, as the caller promises.
    let message_length = unsafe {
        resolve_own_call(call_state, function_table, switch_base, constant_cell, &notice_list)
    };
    // PHP's warnings come before the error that may follow.
    keep_notices(&notice_list);
    message_length
}

/// The call of one of nphp's own functions, named in the script: the
/// compiled code calls the function's own entry (`nphp_call_...`), so
/// nothing is looked for when it runs. Each entry is this function with
/// its number, a constant, so only that function's quick way is in it.
/// Gives the value's payload and its tag (a string counted once more),
/// or the length of a message and [`FAILED_CALL_TAG`].
///
/// # Safety
/// As [`nphp_resolve_call`]'s: `argument_count` cells with values, and
/// the program's table, switches and cell for constants.
#[inline(always)]
unsafe fn call_known_function(
    function_number: i64,
    (argument_cells, argument_count): (*const ValueCell, u64),
    function_table: *const u8,
    switch_base: *const u8,
    constant_cell: *mut ValueCell,
) -> NumberPair {
    let mut call_state = CallState {
        function_number,
        argument_cells: argument_cells as u64,
        argument_count,
    };
    // Safety: as this function's contract.
    let message_length = unsafe {
        let quick_result = if is_call_strict() {
            None
        } else {
            resolve_quick_call(&mut call_state, function_table, switch_base)
        };
        match quick_result {
            Some(message_length) => message_length,
            None => resolve_long_call(&mut call_state, function_table, switch_base, constant_cell),
        }
    };
    if message_length != 0 {
        return NumberPair {
            first_number: message_length,
            second_number: u64::from(FAILED_CALL_TAG),
        };
    }
    NumberPair {
        first_number: call_state.argument_cells,
        second_number: call_state.argument_count,
    }
}

/// The direct call of a function with no entry of its own: its number
/// comes last.
///
/// # Safety
/// As [`call_known_function`]'s; the function gives its value itself
/// (none of `rand`, `call_user_func` and the script's functions).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_known(
    argument_cells: *const ValueCell,
    argument_count: u64,
    function_table: *const u8,
    switch_base: *const u8,
    constant_cell: *mut ValueCell,
    function_number: i64,
) -> NumberPair {
    // Those with a quick way, each with its number a constant.
    macro_rules! call_quickly {
        ($($known_number:ident),*) => {
            match function_number {
                $($known_number => {
                    // Safety: as this function's contract.
                    return unsafe {
                        call_known_function(
                            $known_number,
                            (argument_cells, argument_count),
                            function_table,
                            switch_base,
                            constant_cell,
                        )
                    };
                })*
                _ => {}
            }
        };
    }
    call_quickly!(INI_ALTER_FUNCTION, MEMORY_USAGE_FUNCTION, PEAK_USAGE_FUNCTION);
    let mut call_state = CallState {
        function_number,
        argument_cells: argument_cells as u64,
        argument_count,
    };
    // Safety: as this function's contract.
    let message_length =
        unsafe { resolve_long_call(&mut call_state, function_table, switch_base, constant_cell) };
    if message_length != 0 {
        return NumberPair {
            first_number: message_length,
            second_number: u64::from(FAILED_CALL_TAG),
        };
    }
    NumberPair {
        first_number: call_state.argument_cells,
        second_number: call_state.argument_count,
    }
}

/// `get_included_files()` or `get_required_files()`, called directly:
/// with no value, the kept list at once.
///
/// # Safety
/// As [`nphp_call_known`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_list_files(
    argument_cells: *const ValueCell,
    argument_count: u64,
    function_table: *const u8,
    switch_base: *const u8,
    constant_cell: *mut ValueCell,
    function_number: i64,
) -> NumberPair {
    if argument_count == 0
        && let Ok(path_list) = crate::included_files::list_included_files()
    {
        return NumberPair {
            first_number: path_list.into_address(),
            second_number: u64::from(ARRAY_TAG),
        };
    }
    // Safety: as this function's contract.
    unsafe {
        nphp_call_known(
            argument_cells,
            argument_count,
            function_table,
            switch_base,
            constant_cell,
            function_number,
        )
    }
}

/// `get_error_handler(...)`, called directly.
///
/// # Safety
/// As [`call_known_function`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_get_handler(
    argument_cells: *const ValueCell,
    argument_count: u64,
    function_table: *const u8,
    switch_base: *const u8,
    constant_cell: *mut ValueCell,
) -> NumberPair {
    // Safety: as this function's contract.
    unsafe {
        call_known_function(
            GET_HANDLER_FUNCTION,
            (argument_cells, argument_count),
            function_table,
            switch_base,
            constant_cell,
        )
    }
}

/// `restore_error_handler(...)`, called directly.
///
/// # Safety
/// As [`call_known_function`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_restore_handler(
    argument_cells: *const ValueCell,
    argument_count: u64,
    function_table: *const u8,
    switch_base: *const u8,
    constant_cell: *mut ValueCell,
) -> NumberPair {
    // Safety: as this function's contract.
    unsafe {
        call_known_function(
            RESTORE_HANDLER_FUNCTION,
            (argument_cells, argument_count),
            function_table,
            switch_base,
            constant_cell,
        )
    }
}

/// `set_error_handler(...)`, called directly.
///
/// # Safety
/// As [`call_known_function`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_set_handler(
    argument_cells: *const ValueCell,
    argument_count: u64,
    function_table: *const u8,
    switch_base: *const u8,
    constant_cell: *mut ValueCell,
) -> NumberPair {
    // Safety: as this function's contract.
    unsafe {
        call_known_function(
            SET_HANDLER_FUNCTION,
            (argument_cells, argument_count),
            function_table,
            switch_base,
            constant_cell,
        )
    }
}

/// `error_reporting(...)`, called directly.
///
/// # Safety
/// As [`call_known_function`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_error_reporting(
    argument_cells: *const ValueCell,
    argument_count: u64,
    function_table: *const u8,
    switch_base: *const u8,
    constant_cell: *mut ValueCell,
) -> NumberPair {
    // The level read, as a handler does.
    if argument_count == 0 && !is_call_strict() {
        return NumberPair {
            first_number: read_error_level() as u64,
            second_number: u64::from(INTEGER_TAG),
        };
    }
    // Safety: as this function's contract.
    unsafe {
        change_error_level(argument_cells, argument_count, function_table, switch_base, constant_cell)
    }
}

/// [`nphp_call_error_reporting`] for the rest.
///
/// # Safety
/// As [`call_known_function`]'s.
#[inline(never)]
unsafe fn change_error_level(
    argument_cells: *const ValueCell,
    argument_count: u64,
    function_table: *const u8,
    switch_base: *const u8,
    constant_cell: *mut ValueCell,
) -> NumberPair {
    // Safety: as this function's contract.
    unsafe {
        call_known_function(
            ERROR_REPORTING_FUNCTION,
            (argument_cells, argument_count),
            function_table,
            switch_base,
            constant_cell,
        )
    }
}

/// `ini_get(...)`, called directly.
///
/// # Safety
/// As [`call_known_function`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_get_setting(
    argument_cells: *const ValueCell,
    argument_count: u64,
    function_table: *const u8,
    switch_base: *const u8,
    constant_cell: *mut ValueCell,
) -> NumberPair {
    // Safety: as this function's contract.
    unsafe {
        call_known_function(
            INI_GET_FUNCTION,
            (argument_cells, argument_count),
            function_table,
            switch_base,
            constant_cell,
        )
    }
}

/// `ini_set(...)`, called directly.
///
/// # Safety
/// As [`call_known_function`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_set_setting(
    argument_cells: *const ValueCell,
    argument_count: u64,
    function_table: *const u8,
    switch_base: *const u8,
    constant_cell: *mut ValueCell,
) -> NumberPair {
    // Safety: as this function's contract.
    unsafe {
        call_known_function(
            INI_SET_FUNCTION,
            (argument_cells, argument_count),
            function_table,
            switch_base,
            constant_cell,
        )
    }
}

/// `ini_restore(...)`, called directly.
///
/// # Safety
/// As [`call_known_function`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_restore_setting(
    argument_cells: *const ValueCell,
    argument_count: u64,
    function_table: *const u8,
    switch_base: *const u8,
    constant_cell: *mut ValueCell,
) -> NumberPair {
    // Safety: as this function's contract.
    unsafe {
        call_known_function(
            INI_RESTORE_FUNCTION,
            (argument_cells, argument_count),
            function_table,
            switch_base,
            constant_cell,
        )
    }
}

/// `ini_parse_quantity(...)`, called directly.
///
/// # Safety
/// As [`call_known_function`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_parse_quantity(
    argument_cells: *const ValueCell,
    argument_count: u64,
    function_table: *const u8,
    switch_base: *const u8,
    constant_cell: *mut ValueCell,
) -> NumberPair {
    // Safety: as this function's contract.
    unsafe {
        call_known_function(
            PARSE_QUANTITY_FUNCTION,
            (argument_cells, argument_count),
            function_table,
            switch_base,
            constant_cell,
        )
    }
}

/// `set_time_limit(...)`, called directly.
///
/// # Safety
/// As [`call_known_function`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_limit_time(
    argument_cells: *const ValueCell,
    argument_count: u64,
    function_table: *const u8,
    switch_base: *const u8,
    constant_cell: *mut ValueCell,
) -> NumberPair {
    // Safety: as this function's contract.
    unsafe {
        call_known_function(
            TIME_LIMIT_FUNCTION,
            (argument_cells, argument_count),
            function_table,
            switch_base,
            constant_cell,
        )
    }
}

/// `trigger_error(...)` and `user_error(...)` (`function_number`),
/// called directly at `place_record`, in the frame `frame_pointer`. A
/// message a handler takes goes to it at once, as the script's own
/// string: it waits in no block, and is not copied. When the handler
/// gives `false`, the message waits, marked as one the handler had
/// ([`DECLINED_LEVEL_FLAG`]), for the code to print it.
///
/// # Safety
/// `argument_count` cells with values; the record and the frame are the
/// program's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_trigger_error(
    argument_cells: *const ValueCell,
    argument_count: u64,
    place_record: *const u8,
    frame_pointer: u64,
    function_number: i64,
) -> NumberPair {
    if argument_count == 2
        && read_tag(argument_cells) == TEXT_TAG
        && read_tag(argument_cells.wrapping_add(1)) == INTEGER_TAG
        // Safety: a fixed field of the program's memory. A message that
        // waits comes first.
        && unsafe { *(PENDING_ADDRESS as *const u64) } == 0
    {
        // Safety: a whole number's cell.
        let error_level = unsafe { (*argument_cells.add(1)).cell_payload } as i64;
        if matches!(error_level, E_USER_WARNING | E_USER_NOTICE | E_USER_DEPRECATED)
            && find_level_handler(error_level).is_some()
        {
            // Safety: a string's cell holds a live block; the call has a
            // use of its own, and the cell keeps its own until the code
            // writes it again. The record and the frame are the caller's.
            let handler_answer = unsafe {
                let message_block = (*argument_cells).cell_payload as *mut TextBlock;
                text_heap::retain_text(message_block);
                call_level_handler(error_level, message_block, place_record, frame_pointer)
            };
            match handler_answer & HANDLER_ANSWER_MASK {
                HANDLER_TAKEN => {}
                HANDLER_FAILED => {
                    return NumberPair {
                        first_number: handler_answer >> 2,
                        second_number: u64::from(FAILED_CALL_TAG),
                    };
                }
                _ => {
                    if error_level & read_error_level() != 0
                        // Safety: a string's cell.
                        && let ValueView::TextBytes(message_bytes) = unsafe { view_cell(argument_cells) }
                    {
                        keep_message_bytes(error_level | DECLINED_LEVEL_FLAG, message_bytes);
                    }
                }
            }
            return NumberPair {
                first_number: 0,
                second_number: u64::from(TRUE_TAG),
            };
        }
    }
    // Safety: the cells are the caller's; neither function looks for a
    // function or a constant.
    unsafe {
        call_known_function(
            function_number,
            (argument_cells, argument_count),
            core::ptr::null(),
            core::ptr::null(),
            core::ptr::null_mut(),
        )
    }
}

/// Does the call of one of nphp's own functions, or of a function code
/// from `eval` declared ([`nphp_resolve_call`]).
///
/// # Safety
/// As [`nphp_resolve_call`]'s.
unsafe fn resolve_own_call(
    call_state: &mut CallState,
    function_table: *const u8,
    switch_base: *const u8,
    constant_cell: *mut ValueCell,
    notice_list: &NoticeList,
) -> u64 {
    let argument_cells = call_state.argument_cells as *const ValueCell;
    let is_array = is_array_function(call_state.function_number);
    let is_text = is_text_function(call_state.function_number);
    if is_array || is_text || is_number_function(call_state.function_number, call_state.argument_count as u32)
    {
        // PHP's warnings of finding the function come first.
        keep_notices(notice_list);
        // Safety: a program that can call a function by a name the script
        // works out carries the pieces for numbers, arrays and formats,
        // whose routines it put in these fields when it started; the cells
        // are the call's.
        let given_pair = unsafe {
            let call_routine: NumberCallRoutine =
                core::mem::transmute(*(match (is_array, is_text) {
                    (true, _) => ARRAY_CALL_ADDRESS,
                    (_, true) => TEXT_CALL_ADDRESS,
                    _ => NUMBER_CALL_ADDRESS,
                } as *const u64));
            call_routine(argument_cells, call_state.argument_count, call_state.function_number)
        };
        if given_pair.second_number as u8 == FAILED_CALL_TAG {
            return given_pair.first_number;
        }
        give_value(call_state, given_pair.first_number, given_pair.second_number as u8);
        return 0;
    }
    match call_state.function_number {
        RAND_FUNCTION => {
            let mut bound_items = [0; 2];
            for (bound_index, bound_item) in bound_items.iter_mut().enumerate() {
                // Safety: check_own_count let `rand` through only with exactly 2 values.
                let bound_view = unsafe { view_cell(argument_cells.add(bound_index)) };
                let argument_spot = ArgumentSpot {
                    function_name: "rand",
                    argument_number: bound_index as u8 + 1,
                    parameter_name: if bound_index == 0 { "min" } else { "max" },
                };
                match convert_to_integer_argument(argument_spot, bound_view, notice_list) {
                    Ok(bound_number) => *bound_item = bound_number,
                    Err(operation_failure) => {
                        let message_length = write_failure(operation_failure);
                        // Safety: the call state is unchanged, so it still holds the call's cells.
                        return unsafe { append_own_frame(message_length, call_state) };
                    }
                }
            }
            call_state.argument_cells = bound_items[0] as u64;
            call_state.argument_count = bound_items[1] as u64;
        }
        function_number if let Some(pointer_use) = PointerUse::find_use(function_number) => {
            // A call of the script's own is compiled another way: this one
            // is by `call_user_func`, which gives a copy.
            if pointer_use.is_moving() {
                crate::value_cells::keep_message(E_WARNING, |message_writer| {
                    pointer_use.write_value_warning(message_writer)
                });
            }
            // Safety: check_own_count gives it 1 value; the array stays
            // the cell's, and one use more is this function's.
            unsafe {
                if crate::value_cells::read_tag(argument_cells) != ARRAY_TAG {
                    return crate::pointer_uses::refuse_pointer_value(
                        pointer_use,
                        &*(argument_cells as *const crate::array_items::ItemValue),
                    );
                }
                let mut own_array =
                    crate::array_blocks::ArrayView::from_address((*argument_cells).cell_payload).share_array();
                if let Err(array_failure) = own_array.move_pointer(pointer_use) {
                    return crate::value_cells::write_failure(array_failure.into());
                }
                let pointed_cell =
                    crate::pointer_uses::read_pointed_item(own_array.find_view(), pointer_use).into_cell();
                give_value(call_state, pointed_cell.cell_payload, pointed_cell.cell_tag as u8);
            }
        }
        INCLUDED_FILES_FUNCTION | REQUIRED_FILES_FUNCTION => {
            return give_array(call_state, crate::included_files::list_included_files());
        }
        DEFINED_FUNCTIONS_FUNCTION | DEFINED_CONSTANTS_FUNCTION => {
            // Safety: check_own_count gives them 0 or 1 values.
            let flag_view =
                (call_state.argument_count > 0).then(|| unsafe { view_cell(argument_cells) });
            if call_state.function_number == DEFINED_CONSTANTS_FUNCTION {
                let is_grouped = crate::scope_rules::read_flag_argument(
                    "get_defined_constants",
                    "categorize",
                    flag_view,
                    notice_list,
                );
                return give_array(
                    call_state,
                    crate::scope_rules::list_constants(is_grouped, |own_array| {
                        // Safety: the program's cell for its constants.
                        unsafe { crate::constant_names::add_own_constants(own_array, constant_cell) }
                    }),
                );
            }
            crate::scope_rules::read_flag_argument(
                "get_defined_functions",
                "exclude_disabled",
                flag_view,
                notice_list,
            );
            keep_notices(notice_list);
            if flag_view.is_some() {
                keep_message(crate::php_messages::E_DEPRECATED, |message_writer| {
                    message_writer.write_str(crate::scope_rules::FUNCTION_FLAG_MESSAGE)
                });
            }
            let functions_result = crate::scope_rules::list_functions(|own_list| {
                let mut add_result = Ok(());
                // Safety: the table and switches are the program's.
                unsafe {
                    visit_table_functions(function_table, switch_base, &mut |lower_name| {
                        if add_result.is_ok() {
                            add_result = crate::scope_rules::add_listed_text(own_list, lower_name);
                        }
                    });
                }
                add_result?;
                crate::included_files::add_eval_texts(
                    own_list,
                    crate::included_files::FUNCTION_LIST_KIND,
                )
                .map(|_| ())
            });
            return give_array(call_state, functions_result);
        }
        COUNT_FUNCTION | SIZE_FUNCTION => {
            // Safety: check_own_count gives `count` 1 or 2 values.
            let (counted_view, mode_view) = unsafe {
                (
                    view_cell(argument_cells),
                    (call_state.argument_count > 1).then(|| view_cell(argument_cells.add(1))),
                )
            };
            match count_items(call_state.function_number, counted_view, mode_view, notice_list) {
                Ok(element_count) => give_value(call_state, element_count as u64, INTEGER_TAG),
                Err(function_failure) => {
                    keep_notices(notice_list);
                    let message_length = write_function_failure(function_failure);
                    // Safety: the call state is unchanged, so it still holds the call's cells.
                    return unsafe { append_own_frame(message_length, call_state) };
                }
            }
        }
        EXISTS_FUNCTION | CALLABLE_FUNCTION => {
            let find_kind = if call_state.function_number == EXISTS_FUNCTION {
                FindKind::ExistsCheck
            } else {
                FindKind::CallableCheck
            };
            // Safety: check_own_count let these through only with exactly 1 value.
            let checked_view = unsafe { view_cell(argument_cells) };
            // Safety: the table and switches are the program's, as the caller promises.
            let found_result = unsafe {
                find_function(checked_view, find_kind, function_table, switch_base, notice_list)
            };
            match found_result {
                Ok(found_number) => {
                    call_state.function_number = GIVEN_VALUE;
                    call_state.argument_cells = 0;
                    call_state.argument_count = u64::from(FALSE_TAG + u8::from(found_number.is_some()));
                }
                Err(message_length) => return message_length,
            }
        }
        DEFINE_FUNCTION | DEFINED_FUNCTION | CONSTANT_FUNCTION => {
            let mut found_cell = ValueCell {
                cell_payload: 0,
                cell_tag: u64::from(UNSET_TAG),
            };
            // Safety: check_own_count gives `define` 2 values and `defined` and `constant` 1; the constant cell is the program's.
            let message_length = unsafe {
                if call_state.function_number == DEFINE_FUNCTION {
                    define_constant(
                        &raw mut found_cell,
                        constant_cell,
                        argument_cells,
                        argument_cells.add(1),
                        notice_list,
                    )
                } else {
                    find_constant_value(
                        &raw mut found_cell,
                        constant_cell,
                        argument_cells,
                        call_state.function_number == CONSTANT_FUNCTION,
                        notice_list,
                    )
                }
            };
            if message_length != 0 {
                // Safety: the call state is unchanged, so it still holds the call's cells.
                return unsafe { append_own_frame(message_length, call_state) };
            }
            call_state.function_number = GIVEN_VALUE;
            call_state.argument_cells = found_cell.cell_payload;
            call_state.argument_count = found_cell.cell_tag;
        }
        EXIT_FUNCTION | DIE_FUNCTION => {
            let mut value_buffer = ValueBuffer::default();
            let exit_request = convert_exit_argument(
                find_own_name(call_state.function_number).unwrap_or("exit"),
                // Safety: guarded by `argument_count > 0`.
                (call_state.argument_count > 0).then(|| unsafe { view_cell(argument_cells) }),
                &mut value_buffer,
                notice_list,
            );
            return match exit_request {
                ExitRequest::GiveStatus(exit_status) => {
                    write_exit_call(Some(exit_status), &[])
                }
                ExitRequest::PrintText(text_bytes) => {
                    // A string's bytes stay, as nothing lets go of them
                    // any more; a number's text is copied.
                    let text_bytes =
                        if call_state.argument_count > 0 && read_tag(argument_cells) == TEXT_TAG {
                            text_bytes
                        } else {
                            let text_block = create_text_block(text_bytes);
                            if text_block.is_null() {
                                return write_failure(crate::script_memory::find_text_failure());
                            }
                            // Safety: the block was just made with these
                            // bytes.
                            unsafe {
                                core::slice::from_raw_parts(
                                    text_heap::find_text_bytes(text_block),
                                    text_bytes.len(),
                                )
                            }
                        };
                    write_exit_call(None, text_bytes)
                }
            };
        }
        ERROR_REPORTING_FUNCTION => {
            let old_level = read_error_level();
            if call_state.argument_count > 0 {
                // Safety: guarded by `argument_count > 0`.
                let level_view = unsafe { view_cell(argument_cells) };
                match convert_error_level(level_view, notice_list) {
                    Ok(Some(new_level)) if new_level != old_level => {
                        // The setting `error_reporting` takes the number.
                        if !write_level_value(new_level) {
                            write_error_level(i64::from(new_level as i32));
                        }
                    }
                    Ok(Some(_)) => {}
                    Ok(None) => {}
                    Err(function_failure) => {
                        let message_length = write_function_failure(function_failure);
                        // Safety: the call state is unchanged, so it still holds the call's cells.
                        return unsafe { append_own_frame(message_length, call_state) };
                    }
                }
            }
            give_value(call_state, old_level as u64, INTEGER_TAG);
        }
        MEMORY_USAGE_FUNCTION | PEAK_USAGE_FUNCTION => {
            let real_view =
                // Safety: guarded by `argument_count > 0`.
                (call_state.argument_count > 0).then(|| unsafe { view_cell(argument_cells) });
            let usage_value = find_usage_value(call_state.function_number, real_view, notice_list);
            keep_notices(notice_list);
            give_value(call_state, usage_value as u64, INTEGER_TAG);
        }
        RESET_PEAK_FUNCTION => {
            crate::script_memory::reset_peak_usage();
            give_value(call_state, 0, NULL_TAG);
        }
        TIME_LIMIT_FUNCTION => {
            // Safety: check_own_count let `set_time_limit` through only with exactly 1 value.
            let seconds_view = unsafe { view_cell(argument_cells) };
            match convert_time_limit(seconds_view, notice_list) {
                Ok(limit_seconds) => {
                    // The setting takes the number, and the count starts
                    // again (epic 16, story 6).
                    let mut integer_buffer = [0; 20];
                    let seconds_text = format_integer(limit_seconds, &mut integer_buffer);
                    if !ProgramPlace.write_own_value(OwnSetting::MaxExecutionTime, seconds_text) {
                        crate::script_clock::start_time_limit(limit_seconds);
                    }
                }
                Err(function_failure) => {
                    let message_length = write_function_failure(function_failure);
                    // Safety: the call state is unchanged, so it still holds the call's cells.
                    return unsafe { append_own_frame(message_length, call_state) };
                }
            }
            keep_notices(notice_list);
            give_value(call_state, 0, TRUE_TAG);
        }
        TRIGGER_ERROR_FUNCTION | USER_ERROR_FUNCTION => {
            let own_name = if call_state.function_number == TRIGGER_ERROR_FUNCTION {
                "trigger_error"
            } else {
                "user_error"
            };
            let message_spot = ArgumentSpot {
                function_name: own_name,
                argument_number: 1,
                parameter_name: "message",
            };
            let mut value_buffer = ValueBuffer::default();
            let message_bytes = convert_to_text_argument(
                message_spot,
                // Safety: check_own_count gives `trigger_error` 1 or 2 values.
                unsafe { view_cell(argument_cells) },
                &mut value_buffer,
                notice_list,
            );
            let level_view =
                // Safety: guarded by `argument_count > 1`.
                (call_state.argument_count > 1).then(|| unsafe { view_cell(argument_cells.add(1)) });
            let error_level = match find_user_level(own_name, level_view, notice_list) {
                Ok(error_level) => error_level,
                Err(function_failure) => {
                    let message_length = write_function_failure(function_failure);
                    // Safety: the call state is unchanged, so it still holds the call's cells.
                    return unsafe { append_own_frame(message_length, call_state) };
                }
            };
            // The notices of reading the values come first, as in PHP.
            keep_notices(notice_list);
            if error_level == E_USER_ERROR {
                keep_message(E_DEPRECATED, |message_writer| {
                    message_writer.write_str(
                        "Passing E_USER_ERROR to trigger_error() is deprecated since 8.4, throw an exception or call exit with a string message instead",
                    )
                });
                // With an error handler set, the error waits with the
                // warnings: the handler may take it, and the script goes
                // on (`runtime/stop_reports.rs`). The entry: the call's
                // frame, the message, the frame's length (4 bytes).
                if find_handler_state().is_some_and(|handler_state| {
                    handler_state.current_handler.is_handler()
                }) {
                    keep_message(E_USER_ERROR, |message_writer| {
                        let frame_start = message_writer.find_length();
                        // Safety: the call state is unchanged, so it still holds the call's cells.
                        unsafe { write_own_frame(call_state, message_writer) }?;
                        let frame_length = (message_writer.find_length() - frame_start) as u32;
                        message_writer.write_bytes(message_bytes)?;
                        message_writer.write_bytes(&frame_length.to_le_bytes())
                    });
                    give_value(call_state, 0, TRUE_TAG);
                    return 0;
                }
                let message_length = write_stop(FATAL_KIND, |message_writer| {
                    message_writer.write_bytes(message_bytes)
                });
                // Safety: the call state is unchanged, so it still holds the call's cells.
                return unsafe { append_own_frame(message_length, call_state) };
            }
            // A message no handler takes and the level doesn't report
            // shows nothing: none is kept.
            if error_level & read_error_level() != 0 || find_level_handler(error_level).is_some() {
                keep_message_bytes(error_level, message_bytes);
            }
            give_value(call_state, 0, TRUE_TAG);
        }
        SET_HANDLER_FUNCTION => {
            // Safety: check_own_count gives `set_error_handler` 1 or 2 values.
            let handler_view = unsafe { view_cell(argument_cells) };
            let function_number = match handler_view {
                ValueView::NullValue => 0,
                _ => {
                    // Safety: the table and switches are the program's, as the caller promises.
                    let found_result = unsafe {
                        find_function(
                            handler_view,
                            FindKind::HandlerCheck,
                            function_table,
                            switch_base,
                            notice_list,
                        )
                    };
                    match found_result {
                        // Can't fail: find_named_function gives a call's kinds a number or an error, never none.
                        Ok(found_number) => found_number.expect("a handler is found, or fails"),
                        Err(message_length) => {
                            // Safety: the call state is unchanged, so it still holds the call's cells.
                            return unsafe { append_own_frame(message_length, call_state) };
                        }
                    }
                }
            };
            match refuse_shared_callee(function_number) {
                0 => {}
                message_length => return message_length,
            }
            // PHP reads the levels even for no handler, which keeps them.
            let level_mask = if call_state.argument_count > 1 {
                let mask_spot = ArgumentSpot {
                    function_name: "set_error_handler",
                    argument_number: 2,
                    parameter_name: "error_levels",
                };
                // Safety: guarded by `argument_count > 1`.
                let mask_view = unsafe { view_cell(argument_cells.add(1)) };
                match convert_to_integer_argument(mask_spot, mask_view, notice_list) {
                    // PHP keeps it in a C `int`.
                    Ok(level_mask) => i64::from(level_mask as i32),
                    Err(operation_failure) => {
                        let message_length = write_failure(operation_failure);
                        // Safety: the call state is unchanged, so it still holds the call's cells.
                        return unsafe { append_own_frame(message_length, call_state) };
                    }
                }
            } else {
                E_ALL
            };
            let new_handler = match handler_view {
                // The script's string, shared.
                ValueView::TextBytes(_) if read_tag(argument_cells) == TEXT_TAG => {
                    // Safety: a cell tagged as a string holds a live string.
                    unsafe {
                        HandlerEntry::create_shared(
                            function_number,
                            level_mask,
                            (*argument_cells).cell_payload as *mut TextBlock,
                        )
                    }
                }
                ValueView::TextBytes(handler_name) => {
                    match HandlerEntry::create_entry(function_number, level_mask, handler_name) {
                        Some(new_handler) => new_handler,
                        None => {
                            let message_length = write_failure(crate::script_memory::find_text_failure());
                            // Safety: the call state is unchanged, so it still holds the call's cells.
                            return unsafe { append_own_frame(message_length, call_state) };
                        }
                    }
                }
                ValueView::NullValue => HandlerEntry::create_empty(),
                _ => HandlerEntry::create_closure(function_number, level_mask),
            };
            let Some(handler_state) = create_handler_state() else {
                new_handler.release_entry();
                return write_failure(crate::script_memory::find_text_failure());
            };
            // The old handler stays in the list, with its name, once the
            // new one is set; giving its name changes the call state, so
            // that is last.
            let old_handler = handler_state.current_handler;
            if !handler_state.push_handler(new_handler) {
                let message_length = write_failure(crate::script_memory::find_text_failure());
                // Safety: the call state is unchanged, so it still holds the call's cells.
                return unsafe { append_own_frame(message_length, call_state) };
            }
            return give_handler_name(call_state, &old_handler);
        }
        RESTORE_HANDLER_FUNCTION => {
            if let Some(handler_state) = find_handler_state() {
                handler_state.pop_handler();
            }
            give_value(call_state, 0, TRUE_TAG);
        }
        GET_HANDLER_FUNCTION => {
            let current_handler =
                find_handler_state().map_or(HandlerEntry::create_empty(), |handler_state| {
                    handler_state.current_handler
                });
            return give_handler_name(call_state, &current_handler);
        }
        REGISTER_SHUTDOWN_FUNCTION => {
            // Safety: check_own_count gives `register_shutdown_function` at least 1 value; the table and switches are the program's.
            let found_result = unsafe {
                find_function(
                    view_cell(argument_cells),
                    FindKind::ShutdownCheck,
                    function_table,
                    switch_base,
                    notice_list,
                )
            };
            let function_number = match found_result {
                // Can't fail: find_named_function gives a call's kinds a number or an error, never none.
                Ok(found_number) => found_number.expect("a function for the end is found, or fails"),
                Err(message_length) => {
                    // Safety: the call state is unchanged, so it still holds the call's cells.
                    return unsafe { append_own_frame(message_length, call_state) };
                }
            };
            match refuse_shared_callee(function_number) {
                0 => {}
                message_length => return message_length,
            }
            // Safety: at least 1 value, so the cells after the first are `argument_count - 1`, with no underflow.
            let is_added = create_handler_state().is_some_and(|handler_state| unsafe {
                handler_state.add_shutdown_call(
                    function_number,
                    argument_cells.add(1),
                    call_state.argument_count - 1,
                )
            });
            if !is_added {
                let message_length = write_failure(crate::script_memory::find_text_failure());
                // Safety: the call state is unchanged, so it still holds the call's cells.
                return unsafe { append_own_frame(message_length, call_state) };
            }
            give_value(call_state, 0, NULL_TAG);
        }
        ERROR_LOG_FUNCTION => {
            let message_spot = ArgumentSpot {
                function_name: "error_log",
                argument_number: 1,
                parameter_name: "message",
            };
            let mut message_buffer = ValueBuffer::default();
            let message_bytes = convert_to_text_argument(
                message_spot,
                // Safety: check_own_count gives `error_log` 1 to 4 values.
                unsafe { view_cell(argument_cells) },
                &mut message_buffer,
                notice_list,
            );
            let argument_view = |argument_index: u64| {
                (call_state.argument_count > argument_index)
                    // Safety: guarded by `argument_count > argument_index`.
                    .then(|| unsafe { view_cell(argument_cells.add(argument_index as usize)) })
            };
            let mut path_buffer = ValueBuffer::default();
            let log_target =
                match find_log_target(argument_view(1), argument_view(2), &mut path_buffer, notice_list)
                {
                    Ok(log_target) => log_target,
                    Err(function_failure) => {
                        let message_length = write_function_failure(function_failure);
                        // Safety: the call state is unchanged, so it still holds the call's cells.
                        return unsafe { append_own_frame(message_length, call_state) };
                    }
                };
            match write_log_message(log_target, message_bytes) {
                Ok(()) => give_value(call_state, 0, TRUE_TAG),
                Err(log_failure) => {
                    keep_notices(notice_list);
                    keep_message(log_failure.find_level(), |message_writer| {
                        log_failure.write_message(log_target, message_writer, |path_writer, path_bytes| {
                            path_writer.write_bytes(path_bytes)
                        })
                    });
                    give_value(call_state, 0, FALSE_TAG);
                }
            }
        }
        INI_GET_FUNCTION
        | INI_SET_FUNCTION
        | INI_ALTER_FUNCTION
        | INI_RESTORE_FUNCTION
        | CONFIG_VALUE_FUNCTION
        | LOADED_FILE_FUNCTION
        | SCANNED_FILES_FUNCTION
        | PARSE_QUANTITY_FUNCTION => {
            // Safety: the call state holds the call's cells, counted by check_own_count.
            return unsafe { call_setting_function(call_state, notice_list) };
        }
        // Safety: the call state holds the call's cells.
        EVAL_FUNCTION_BASE.. => return unsafe { call_eval_function(call_state) },
        _ => {}
    }
    0
}

/// Runs a function code from `eval` declared, which the piece for `eval`
/// does now, and gives its value. 0, or the length of a failure's message.
///
/// # Safety
/// The call state is of such a function, with its cells.
#[inline(always)]
unsafe fn call_eval_function(call_state: &mut CallState) -> u64 {
    let mut given_cell = ValueCell {
        cell_payload: 0,
        cell_tag: u64::from(UNSET_TAG),
    };
    // Safety: the function number came from the piece for `eval`, which wrote its routine's address in this field when it started; the cells are the call's.
    let message_length = unsafe {
        let call_routine: EvalCallRoutine =
            core::mem::transmute(*(EVAL_CALL_ADDRESS as *const u64));
        call_routine(
            (call_state.function_number - EVAL_FUNCTION_BASE) as u64,
            call_state.argument_cells as *const ValueCell,
            call_state.argument_count,
            &raw mut given_cell,
        )
    };
    if message_length == 0 {
        give_value(call_state, given_cell.cell_payload, given_cell.cell_tag as u8);
    }
    message_length
}

/// The functions of the settings (epic 16, story 4), as interpreter
/// mode's: `ini_get`, `ini_set`, `ini_alter`, `ini_restore`,
/// `get_cfg_var`, `php_ini_loaded_file`, `php_ini_scanned_files`,
/// `ini_parse_quantity`. Gives 0, or the length of a failure's message.
///
/// # Safety
/// The call's cells have values.
unsafe fn call_setting_function(call_state: &mut CallState, notice_list: &NoticeList) -> u64 {
    let argument_cells = call_state.argument_cells as *const ValueCell;
    let function_number = call_state.function_number;
    // Safety: the call's cells have values.
    if unsafe { give_shared_setting(call_state, argument_cells) } {
        return 0;
    }
    let mut name_buffer = ValueBuffer::default();
    let first_text: &[u8] = if call_state.argument_count > 0 {
        let first_spot = ArgumentSpot {
            function_name: find_own_name(function_number).unwrap_or("?"),
            argument_number: 1,
            parameter_name: if function_number == PARSE_QUANTITY_FUNCTION {
                "shorthand"
            } else {
                "option"
            },
        };
        // Safety: guarded by `argument_count > 0`.
        convert_to_text_argument(first_spot, unsafe { view_cell(argument_cells) }, &mut name_buffer, notice_list)
    } else {
        b""
    };
    match function_number {
        INI_GET_FUNCTION => give_found_text(
            call_state,
            find_setting_value(&ProgramPlace, first_text).map(Option::unwrap_or_default),
        ),
        INI_SET_FUNCTION | INI_ALTER_FUNCTION => {
            // `null` is "", with no deprecation: the parameter takes it.
            let mut value_buffer = ValueBuffer::default();
            let value_bytes =
                // Safety: check_own_count gives `ini_set` and `ini_alter` exactly 2 values.
                format_value(unsafe { view_cell(argument_cells.add(1)) }, &mut value_buffer, notice_list);
            let Some(old_value) = find_setting_value(&ProgramPlace, first_text) else {
                give_value(call_state, 0, FALSE_TAG);
                return 0;
            };
            // The old value is copied first: the new one lets go of it.
            let old_block = create_text_block(old_value.unwrap_or_default());
            if old_block.is_null() {
                return write_failure(crate::script_memory::find_text_failure());
            }
            match change_setting(&mut ProgramPlace, first_text, value_bytes) {
                SettingChange::Changed(quantity_warning) => {
                    if let Some(quantity_warning) = quantity_warning {
                        keep_notices(notice_list);
                        keep_message(E_WARNING, |message_writer| {
                            write_limit_warning(quantity_warning, value_bytes, message_writer)
                        });
                    }
                    give_value(call_state, old_block as u64, TEXT_TAG);
                    0
                }
                setting_change => {
                    // Safety: the block was made above and nothing else holds it.
                    unsafe { text_heap::release_text(find_heap_state(), old_block) };
                    match setting_change {
                        SettingChange::FixedSetting => {
                            let message_length =
                                write_function_failure(FunctionFailure::FixedSetting(first_text));
                            // Safety: the call state is unchanged, so it still holds the call's cells.
                            unsafe { append_own_frame(message_length, call_state) }
                        }
                        SettingChange::NoMemory => {
                            write_failure(crate::script_memory::find_text_failure())
                        }
                        SettingChange::LimitRefused(quantity_warning, limit_bytes, usage_bytes) => {
                            keep_notices(notice_list);
                            if let Some(quantity_warning) = quantity_warning {
                                keep_message(E_WARNING, |message_writer| {
                                    write_limit_warning(quantity_warning, value_bytes, message_writer)
                                });
                            }
                            keep_message(E_WARNING, |message_writer| {
                                write_failed_limit(limit_bytes, usage_bytes, message_writer)
                            });
                            give_value(call_state, 0, FALSE_TAG);
                            0
                        }
                        _ => {
                            give_value(call_state, 0, FALSE_TAG);
                            0
                        }
                    }
                }
            }
        }
        INI_RESTORE_FUNCTION => {
            restore_setting(&mut ProgramPlace, first_text);
            give_value(call_state, 0, NULL_TAG);
            0
        }
        CONFIG_VALUE_FUNCTION => give_found_text(call_state, read_config_entry(first_text)),
        LOADED_FILE_FUNCTION => give_found_text(call_state, read_loaded_file()),
        SCANNED_FILES_FUNCTION => give_found_text(call_state, read_scanned_files()),
        _ => {
            let (quantity_number, quantity_warning) = read_quantity(first_text, true);
            if let Some(quantity_warning) = quantity_warning {
                keep_notices(notice_list);
                keep_message(E_WARNING, |message_writer| {
                    quantity_warning.write_message(first_text, message_writer)
                });
            }
            give_value(call_state, quantity_number, INTEGER_TAG);
            0
        }
    }
}

/// `ini_get` of a string, and `ini_set` and `ini_alter` of a string to
/// a string (but of `memory_limit`): the value given is a string the
/// settings keep, one use more, and the value set is the script's
/// string, with no copy made. False, with nothing done, for any other
/// call, or when there is no memory: the long way does it.
///
/// # Safety
/// The call's cells have values.
unsafe fn give_shared_setting(call_state: &mut CallState, argument_cells: *const ValueCell) -> bool {
    if !matches!(call_state.function_number, INI_GET_FUNCTION | INI_SET_FUNCTION | INI_ALTER_FUNCTION)
        || call_state.argument_count == 0
        || read_tag(argument_cells) != TEXT_TAG
    {
        return false;
    }
    // Safety: a string cell holds a live block.
    let name_block = unsafe { (*argument_cells).cell_payload } as *mut TextBlock;
    // Safety: as above.
    let name_bytes = unsafe {
        core::slice::from_raw_parts(text_heap::find_text_bytes(name_block), (*name_block).text_length as usize)
    };
    let own_setting = OwnSetting::find_own_setting(name_bytes);
    match (call_state.function_number, own_setting) {
        (INI_GET_FUNCTION, Some(own_setting)) => {
            let value_block = read_own_block(own_setting);
            if value_block.is_null() {
                return false;
            }
            give_value(call_state, value_block as u64, TEXT_TAG);
        }
        (INI_GET_FUNCTION, None) => match find_fixed_value(name_block) {
            FixedValue::GivenText(value_block) => give_value(call_state, value_block as u64, TEXT_TAG),
            FixedValue::NoSetting => give_value(call_state, 0, FALSE_TAG),
            FixedValue::OtherSetting | FixedValue::NoMemory => return false,
        },
        (INI_SET_FUNCTION | INI_ALTER_FUNCTION, Some(own_setting))
            if own_setting != OwnSetting::MemoryLimit
                // Safety: check_own_count gives `ini_set` and `ini_alter` exactly 2 values.
                && read_tag(unsafe { argument_cells.add(1) }) == TEXT_TAG =>
        {
            // Safety: as above; a string cell holds a live block.
            let value_block = unsafe { (*argument_cells.add(1)).cell_payload } as *mut TextBlock;
            let old_block = read_own_block(own_setting);
            if old_block.is_null() {
                return false;
            }
            if !write_own_block(own_setting, value_block) {
                // Safety: the use read_own_block gave, given back.
                unsafe { text_heap::release_text(find_heap_state(), old_block) };
                return false;
            }
            give_value(call_state, old_block as u64, TEXT_TAG);
        }
        _ => return false,
    }
    true
}

/// A new string of these bytes; null when there is no memory for it.
fn create_text_block(text_bytes: &[u8]) -> *mut TextBlock {
    // Safety: the heap's state is the program's.
    let text_block = unsafe { text_heap::allocate_text(find_heap_state(), text_bytes.len() as u64) };
    if !text_block.is_null() {
        // Safety: the block was just made with room for the bytes.
        unsafe {
            core::ptr::copy_nonoverlapping(
                text_bytes.as_ptr(),
                text_heap::find_text_bytes(text_block),
                text_bytes.len(),
            );
        }
    }
    text_block
}

/// What a function gives for text it found: a new string, or `false`
/// for none. Gives 0, or the length of a message when there is no
/// memory for it.
fn give_found_text(call_state: &mut CallState, found_text: Option<&[u8]>) -> u64 {
    let Some(found_text) = found_text else {
        give_value(call_state, 0, FALSE_TAG);
        return 0;
    };
    let text_block = create_text_block(found_text);
    if text_block.is_null() {
        return write_failure(crate::script_memory::find_text_failure());
    }
    give_value(call_state, text_block as u64, TEXT_TAG);
    0
}

/// What `set_error_handler` and `get_error_handler` give: the name of
/// `error_handler`, the entry's string, or `null`. Gives 0.
fn give_handler_name(call_state: &mut CallState, error_handler: &HandlerEntry) -> u64 {
    if !error_handler.is_handler() {
        give_value(call_state, 0, NULL_TAG);
        return 0;
    }
    if let Some(closure_address) = error_handler.find_closure() {
        retain_closure(closure_address);
        give_value(call_state, closure_address, CLOSURE_TAG);
        return 0;
    }
    // The entry's string, one use more: no copy.
    // Safety: a handler's entry holds a live string.
    unsafe { text_heap::retain_text(error_handler.name_block) };
    give_value(call_state, error_handler.name_block as u64, TEXT_TAG);
    0
}

/// The value one of nphp's own functions gives: its payload and its tag.
fn give_array(
    call_state: &mut CallState,
    array_result: Result<ArrayValue, crate::array_blocks::ArrayFailure>,
) -> u64 {
    match array_result {
        Ok(given_array) => {
            give_value(call_state, given_array.into_address(), ARRAY_TAG);
            0
        }
        Err(array_failure) => write_failure(array_failure.into()),
    }
}

fn give_value(call_state: &mut CallState, cell_payload: u64, cell_tag: u8) {
    call_state.function_number = GIVEN_VALUE;
    call_state.argument_cells = cell_payload;
    call_state.argument_count = u64::from(cell_tag);
}

/// The level `error_reporting` gives (the program's field holds it xor
/// `E_ALL`, so a new program's 0 is `E_ALL`).
fn read_error_level() -> i64 {
    // Safety: the field is 8 bytes of the program's memory at a fixed place.
    unsafe { *(ERROR_LEVEL_ADDRESS as *const i64) ^ E_ALL }
}

fn write_error_level(error_level: i64) {
    // Safety: the field is 8 bytes of the program's memory at a fixed place.
    unsafe { *(ERROR_LEVEL_ADDRESS as *mut i64) = error_level ^ E_ALL };
}

/// Adds to a failure's message the frame of the call of nphp's own
/// function in `call_state`, which PHP's stack trace shows.
///
/// # Safety
/// `call_state` holds cells with values.
unsafe fn append_own_frame(message_length: u64, call_state: &CallState) -> u64 {
    // Safety: as this function's own contract.
    let Some((own_name, argument_views)) = (unsafe { view_own_call(call_state) }) else {
        return message_length;
    };
    crate::value_cells::append_frame_views(message_length, own_name, argument_views)
}

/// Writes the frame of the call of one of nphp's own functions, as a
/// stack trace shows it: `trigger_error('a', 256)`.
///
/// # Safety
/// As [`append_own_frame`].
unsafe fn write_own_frame(call_state: &CallState, frame_writer: &mut impl Write) -> core::fmt::Result {
    // Safety: as this function's own contract.
    match unsafe { view_own_call(call_state) } {
        Some((own_name, argument_views)) => {
            crate::php_messages::write_call_frame(own_name.as_bytes(), argument_views, frame_writer)
        }
        None => Ok(()),
    }
}

/// The name of nphp's own function `call_state` calls, and its values as
/// a stack trace shows them.
///
/// # Safety
/// The call's cells have values.
unsafe fn view_own_call(
    call_state: &CallState,
) -> Option<(&'static str, impl Iterator<Item = ValueView<'static>>)> {
    let (own_name, _) = OWN_FUNCTION_ITEMS
        .iter()
        .find(|(_, own_number)| *own_number == call_state.function_number)?;
    // A parameter of type `string` took `null` as "".
    let is_text_first = !is_call_strict() && matches!(
        *own_name,
        "constant" | "defined" | "define" | "trigger_error" | "user_error" | "error_log"
            | "function_exists"
    );
    let argument_cells = call_state.argument_cells as *const ValueCell;
    let argument_views = (0..call_state.argument_count as usize).map(move |argument_index| {
        // Safety: the index stays below `argument_count`, the call's number of cells.
        match unsafe { view_cell(argument_cells.add(argument_index)) } {
            ValueView::NullValue if argument_index == 0 && is_text_first => {
                ValueView::TextBytes(b"")
            }
            argument_view => argument_view,
        }
    });
    Some((own_name, argument_views))
}

/// Gives a function's new frame the values of a call by name: copies
/// in its parameters, and when it asks for its call's values
/// (`count_slot` is not `u32::MAX`), how many there are and those past
/// the parameters: in the frame's room for `extra_room` of them, after
/// the list's slot, when they fit, or all in the list. Gives 0, or the
/// length of a message when there is no memory for them.
///
/// # Safety
/// The frame's cells are unset; the call has `argument_count` cells
/// with values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_pass_arguments(
    frame_cells: *mut ValueCell,
    argument_cells: *const ValueCell,
    argument_count: u64,
    parameter_count: u64,
    count_slot: u64,
    extra_room: u64,
) -> u64 {
    let passed_count = argument_count.min(parameter_count) as usize;
    for argument_index in 0..passed_count {
        // Safety: the index stays below both the frame's parameters and the call's values.
        let (frame_cell, argument_cell) =
            unsafe { (frame_cells.add(argument_index), argument_cells.add(argument_index)) };
        let argument_tag = read_tag(argument_cell);
        // The frame's cell is unset: a string (one use more) or a value
        // that holds no memory takes its place at once.
        // Safety: as above; a cell tagged as a string holds a live one.
        unsafe {
            if argument_tag == TEXT_TAG {
                text_heap::retain_text((*argument_cell).cell_payload as *mut TextBlock);
                *frame_cell = read_cell_words(argument_cell);
            } else if argument_tag < TEXT_TAG {
                *frame_cell = read_cell_words(argument_cell);
            } else {
                // An array or a closure: this value and those after it.
                copy_arguments(frame_cell, argument_cell, passed_count - argument_index);
                break;
            }
        }
    }
    if count_slot == u64::from(u32::MAX) {
        return 0;
    }
    // Safety: the caller's promise.
    unsafe {
        pass_other_arguments(
            frame_cells,
            argument_cells,
            argument_count,
            parameter_count,
            count_slot,
            extra_room,
        )
    }
}

/// Copies so many of a call's values into the cells of its frame, which
/// are unset.
///
/// # Safety
/// So many cells follow both; the call's have values.
#[inline(never)]
unsafe fn copy_arguments(
    frame_cells: *mut ValueCell,
    argument_cells: *const ValueCell,
    copied_count: usize,
) {
    for argument_index in 0..copied_count {
        // Safety: the index stays below the count of cells.
        unsafe { copy_cell(frame_cells.add(argument_index), argument_cells.add(argument_index)) };
    }
}

/// [`nphp_pass_arguments`] for a function that asks for its call's
/// values: how many there are, and those past the parameters.
///
/// # Safety
/// As [`nphp_pass_arguments`]; `count_slot` is the function's.
#[inline(never)]
unsafe fn pass_other_arguments(
    frame_cells: *mut ValueCell,
    argument_cells: *const ValueCell,
    argument_count: u64,
    parameter_count: u64,
    count_slot: u64,
    extra_room: u64,
) -> u64 {
    // Safety: the frame has the count slot the compiler gave this function (it is not `u32::MAX` here).
    unsafe {
        *frame_cells.add(count_slot as usize) = ValueCell {
            cell_payload: argument_count,
            cell_tag: u64::from(INTEGER_TAG),
        };
    }
    if argument_count.saturating_sub(parameter_count) <= extra_room {
        for argument_index in parameter_count..argument_count {
            // Safety: the frame has room for `extra_room` values after the
            // list's cell, unset; the index stays below `argument_count`.
            unsafe {
                copy_cell(
                    frame_cells.add((count_slot + 2 + argument_index - parameter_count) as usize),
                    argument_cells.add(argument_index as usize),
                );
            }
        }
        return 0;
    }
    for argument_index in parameter_count..argument_count {
        // Safety: the list cell follows the count slot in the frame; the index stays below `argument_count`.
        let message_length = unsafe {
            nphp_keep_argument(
                frame_cells.add(count_slot as usize + 1),
                argument_cells.add(argument_index as usize),
            )
        };
        if message_length != 0 {
            return message_length;
        }
    }
    0
}

/// Keeps a value of a call past the parameters, for `func_get_arg`, at
/// the end of the list in `list_cell` (made with the first one). Gives
/// 0, or the length of a message when there is no memory for it.
///
/// # Safety
/// `list_cell` is unset or holds a list; `source_cell` has a value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_keep_argument(
    list_cell: *mut ValueCell,
    source_cell: *const ValueCell,
) -> u64 {
    let mut argument_list = if read_tag(list_cell) == STORE_TAG {
        // Safety: the tag says the cell holds a list this file made.
        unsafe { (*list_cell).cell_payload as *mut ArgumentList }
    } else {
        core::ptr::null_mut()
    };
    let list_length = if argument_list.is_null() {
        0
    } else {
        // Safety: not null, so a list this file made.
        unsafe { (*argument_list).list_length }
    };
    // Safety: the null case is taken first, so the list is one this file made.
    if argument_list.is_null() || list_length == unsafe { (*argument_list).list_capacity } {
        let grown_list =
            // Safety: the old list is null or one this file made.
            unsafe { create_list((list_length * 2).max(FIRST_LIST_CAPACITY), argument_list) };
        if grown_list.is_null() {
            return write_failure(crate::script_memory::find_text_failure());
        }
        argument_list = grown_list;
        // Safety: `list_cell` is the frame's list cell, as the caller promises.
        unsafe {
            *list_cell = ValueCell {
                cell_payload: argument_list as u64,
                cell_tag: u64::from(STORE_TAG),
            };
        }
    }
    // Safety: the list has room for one more value, grown above if it was full.
    unsafe {
        let target_cell = find_list_cell(argument_list, list_length);
        (*target_cell).cell_tag = u64::from(UNSET_TAG);
        copy_cell(target_cell, source_cell);
        (*argument_list).list_length = list_length + 1;
    }
    0
}

/// Lets go of the list of a call's extra values, at a function's end.
///
/// # Safety
/// `list_cell` is unset or holds a list.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_release_arguments(list_cell: *mut ValueCell) {
    if read_tag(list_cell) != STORE_TAG {
        return;
    }
    // Safety: the tag says the cell holds a list this file made, with `list_length` values; it is not used after it is let go of.
    unsafe {
        let argument_list = (*list_cell).cell_payload as *mut ArgumentList;
        for list_index in 0..(*argument_list).list_length {
            release_value(find_list_cell(argument_list, list_index));
        }
        release_uncounted((*argument_list).list_block as *mut TextBlock);
        (*list_cell).cell_tag = u64::from(UNSET_TAG);
    }
}

/// `target = func_get_arg(<position>)` in the frame at `frame_cells`, of
/// a function with `parameter_count` parameters, which keeps its call's
/// values from `count_slot`. Gives 0, or the length of the message of why it fails.
///
/// # Safety
/// The frame is such a function's; `position_cell` has a value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_read_argument_at(
    target_cell: *mut ValueCell,
    position_cell: *const ValueCell,
    frame_cells: *mut ValueCell,
    parameter_count: u64,
    count_slot: u64,
) -> u64 {
    // Safety: the compiler passes this function's count slot, which the call wrote.
    let argument_count = unsafe { (*frame_cells.add(count_slot as usize)).cell_payload };
    let notice_list = NoticeList::default();
    let argument_position = match check_argument_position(
        // Safety: the emitted code passes a cell with a value.
        unsafe { view_cell(position_cell) },
        argument_count,
        is_call_strict(),
        &notice_list,
    ) {
        Ok(argument_position) => argument_position,
        Err(function_failure) => {
            keep_notices(&notice_list);
            let message_length = write_function_failure(function_failure);
            // Safety: the position cell is one cell with a value.
            return unsafe { append_call_frame(message_length, "func_get_arg", position_cell, 1) };
        }
    };
    keep_notices(&notice_list);
    // A parameter gives its value now; a value past them is in the list.
    let source_cell = if argument_position < parameter_count {
        // Safety: check_argument_position gives a position below the call's count, and here below the parameters, so a cell of the frame.
        unsafe { find_held_cell(frame_cells.add(argument_position as usize)) }
    } else {
        // Safety: a position past the parameters and below the count means
        // the call kept its extra values in the list, `count - parameters`
        // of them, or in the frame's room after the list's cell when it
        // made no list.
        unsafe {
            let list_cell = frame_cells.add(count_slot as usize + 1);
            if read_tag(list_cell) == STORE_TAG {
                let argument_list = (*list_cell).cell_payload as *mut ArgumentList;
                find_list_cell(argument_list, argument_position - parameter_count)
            } else {
                list_cell.add(1 + (argument_position - parameter_count) as usize)
            }
        }
    };
    if source_cell as *const ValueCell != target_cell as *const ValueCell {
        // Safety: they are different cells; a parameter the function took
        // the value of away is `null`.
        unsafe {
            copy_cell(target_cell, source_cell);
            if crate::value_cells::read_tag(target_cell) == UNSET_TAG {
                (*target_cell).cell_tag = u64::from(crate::native_layout::NULL_TAG);
            }
        }
    }
    0
}

/// `target = func_get_args()`, or `...$target` of a function's parameters,
/// in a frame as [`nphp_read_argument_at`]'s: a list of the call's values
/// from `first_position` on. Gives 0, or the length of the message of why
/// it fails.
///
/// # Safety
/// As [`nphp_read_argument_at`]'s; the target is a cell of the frame.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_list_arguments(
    target_cell: *mut ValueCell,
    first_position: u64,
    frame_cells: *mut ValueCell,
    parameter_count: u64,
    count_slot: u64,
) -> u64 {
    // Safety: the compiler passes this function's count slot, which the
    // call wrote; the call kept its values past the parameters in the list,
    // or in the frame's room after the list's cell when it made none.
    unsafe {
        let keeps_references = parameter_count >> 32 != 0;
        let parameter_count = parameter_count & u64::from(u32::MAX);
        let count_cell = frame_cells.add(count_slot as usize);
        let argument_count = (*count_cell).cell_payload;
        let value_count = argument_count.saturating_sub(first_position);
        let list_cell = count_cell.add(1);
        let extra_cells = if read_tag(list_cell) == STORE_TAG {
            find_list_cell((*list_cell).cell_payload as *mut ArgumentList, 0)
        } else {
            list_cell.add(1)
        };
        let value_list = ArrayValue::create_list(value_count as usize, |place_index| {
            let argument_position = first_position + place_index as u64;
            let source_cell = if argument_position < parameter_count {
                frame_cells.add(argument_position as usize)
            } else {
                extra_cells.add((argument_position - parameter_count) as usize)
            };
            let source_cell = if keeps_references {
                source_cell as *const ValueCell
            } else {
                find_held_cell(source_cell) as *const ValueCell
            };
            // A parameter the function took the value of away is `null`.
            if read_tag(source_cell) == UNSET_TAG {
                ItemValue::NULL_VALUE
            } else {
                ItemValue::copy_from(source_cell)
            }
        });
        let Some(mut value_list) = value_list else {
            return write_failure(ArrayFailure::MemoryShortage.into());
        };
        if keeps_references {
            value_list.note_references();
        }
        (*(target_cell as *mut ItemValue)).write_over(ItemValue::create_array(value_list));
    }
    0
}

/// Writes the message of a call by name that can't be made
/// (`failure_number` a [`CallFailure`]); gives its length.
///
/// # Safety
/// `name_bytes` is the function's name, `name_length` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_write_call_failure(
    failure_number: u64,
    name_bytes: *const u8,
    name_length: u64,
    argument_count: u64,
    parameter_count: u64,
) -> u64 {
    // Can't fail: the emitted code passes the number of a `CallFailure`, a constant.
    let call_failure = CallFailure::find_failure(failure_number as u8).expect("nphp passes one");
    // Calls stopped by the memory limit, not by the stack's own end
    // (epic 16, story 5): PHP's fatal error.
    if let Some(operation_failure) = crate::script_memory::find_call_shortage(call_failure) {
        return write_failure(operation_failure);
    }
    // Safety: the emitted code passes a name of its constant data with its length.
    let function_name = unsafe { core::slice::from_raw_parts(name_bytes, name_length as usize) };
    let stop_kind = match call_failure.find_stop_kind() {
        Some(thrown_class) => find_stop_kind(thrown_class).min(crate::value_cells::FATAL_KIND),
        None => crate::value_cells::OWN_LIMIT_KIND,
    };
    write_stop(stop_kind, |message_writer| {
        call_failure.write_message(
            function_name,
            (argument_count as u32, parameter_count as u32),
            None,
            message_writer,
        )
    })
}

/// The longest name [`nphp_check_joined_name`] puts together on the
/// stack.
const JOINED_NAME_SIZE: usize = 64;

/// `function_exists('<text>' . $right)` or `is_callable(...)`, when the
/// joined name is read nowhere else: the name is put together on the
/// stack, with no string made, and looked for as [`find_function`] does.
/// 0 or 1, whether such a function can be called; 2, with nothing done,
/// when the right side is not a whole number or a string, the name doesn't
/// fit, starts with `\` or has a `:`: the join and the check then run as
/// written, with their messages.
///
/// # Safety
/// `right_cell` is a cell with a value; `left_bytes` is `left_length`
/// bytes of constant data; the table and switches are the program's;
/// `find_kind` is the number of a check's [`FindKind`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_check_joined_name(
    right_cell: *const ValueCell,
    left_bytes: *const u8,
    switch_base: *const u8,
    function_table: *const u8,
    left_length: u64,
    find_kind: u64,
) -> u64 {
    // Can't fail: the emitted code passes the number of a `FindKind`, a constant.
    let find_kind = FindKind::find_kind_of(find_kind as u8).expect("nphp passes a kind");
    let mut integer_buffer = [0u8; 20];
    // Safety: the right cell has a value of its type.
    let right_bytes = match unsafe { view_cell(right_cell) } {
        ValueView::TextBytes(text_bytes) => text_bytes,
        ValueView::IntegerNumber(integer_number) => format_integer(integer_number, &mut integer_buffer),
        _ => return 2,
    };
    let left_length = left_length as usize;
    let name_length = left_length + right_bytes.len();
    if name_length == 0 || name_length > JOINED_NAME_SIZE {
        return 2;
    }
    let mut name_buffer = [0u8; JOINED_NAME_SIZE];
    // Safety: the caller gives `left_length` bytes of constant data, and
    // both parts fit in the buffer.
    unsafe {
        crate::runtime_support::copy_text_part(name_buffer.as_mut_ptr(), left_bytes, left_length);
        crate::runtime_support::copy_text_part(
            name_buffer.as_mut_ptr().add(left_length),
            right_bytes.as_ptr(),
            right_bytes.len(),
        );
    }
    let name_bytes = &name_buffer[..name_length];
    if name_bytes[0] == b'\\'
        || crate::value_rules::has_matching_byte(name_bytes, crate::value_rules::match_colon_bytes)
    {
        return 2;
    }
    // Safety: the found names are just before the switches, in the
    // program's memory.
    let found_store = unsafe {
        switch_base.sub(crate::native_layout::FOUND_NAMES_SIZE as usize) as *mut u8
    };
    let is_kept = name_length <= crate::native_layout::MAX_FOUND_NAME_LENGTH;
    // Safety: as above.
    if is_kept && unsafe { find_kept_function(found_store, name_bytes, find_kind) }.is_some() {
        return 1;
    }
    // Safety: the table and switches are the program's, as the caller promises.
    match unsafe { find_switched_function(name_bytes, function_table, switch_base) } {
        None => 0,
        Some(function_number) => {
            if is_kept {
                // Safety: as above.
                unsafe { keep_found_function(found_store, name_bytes, find_kind, function_number) };
            }
            1
        }
    }
}

/// How many right sides a [`FunctionSiteCache`] keeps.
const FUNCTION_SITE_COUNT: usize = 4;

/// The functions one place that finds a function by `'<text>' . $number`
/// found for its last [`FUNCTION_SITE_COUNT`] numbers (since improvement
/// 15.2), in the program's memory, all zeros at the start (none): a
/// function can't go away, and the place's text with a number names the
/// same one each time, with no messages.
#[repr(C)]
pub struct FunctionSiteCache {
    number_key_items: [i64; FUNCTION_SITE_COUNT],
    function_number_items: [i64; FUNCTION_SITE_COUNT],
    used_mask: u64,
    next_index: u64,
}

const _: () = assert!(
    core::mem::size_of::<FunctionSiteCache>() <= crate::native_layout::NAME_SITE_SIZE as usize
);

/// `<target> = find('<text>' . $right)`, when the joined name is read
/// nowhere else: the function, found with no string made. Gives 0 and
/// the function's number when the right side is a whole number and the
/// function is found; 1, with nothing done, otherwise: the join and the
/// find then run as written, with PHP's messages.
///
/// # Safety
/// `right_cell` is a cell; `left_part` is the left text's length (8
/// bytes) then its bytes, in constant data; the table and switches are
/// the program's; `find_kind` is the number of a call's [`FindKind`];
/// `site_cache` is the place's cache.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_find_joined_function(
    right_cell: *const ValueCell,
    left_part: *const u64,
    function_table: *const u8,
    switch_base: *const u8,
    find_kind: u64,
    site_cache: *mut FunctionSiteCache,
) -> NumberPair {
    const FALL_BACK: NumberPair = NumberPair {
        first_number: 1,
        second_number: 0,
    };
    if read_tag(right_cell) != INTEGER_TAG {
        return FALL_BACK;
    }
    // Safety: a whole number's payload; the place's cache.
    let (right_number, site_cache) = unsafe { ((*right_cell).cell_payload as i64, &mut *site_cache) };
    for entry_index in 0..FUNCTION_SITE_COUNT {
        if site_cache.used_mask & (1 << entry_index) != 0
            && site_cache.number_key_items[entry_index] == right_number
        {
            return NumberPair {
                first_number: 0,
                second_number: site_cache.function_number_items[entry_index] as u64,
            };
        }
    }
    // Can't fail: the emitted code passes the number of a `FindKind`, a constant.
    let find_kind = FindKind::find_kind_of(find_kind as u8).expect("nphp passes a kind");
    let mut integer_buffer = [0u8; 20];
    let right_bytes = format_integer(right_number, &mut integer_buffer);
    // Safety: the left part is its length then its bytes, as the caller promises.
    let left_bytes = unsafe {
        core::slice::from_raw_parts(left_part.add(1) as *const u8, *left_part as usize)
    };
    let name_length = left_bytes.len() + right_bytes.len();
    if name_length > JOINED_NAME_SIZE {
        return FALL_BACK;
    }
    let mut name_buffer = [0u8; JOINED_NAME_SIZE];
    name_buffer[..left_bytes.len()].copy_from_slice(left_bytes);
    name_buffer[left_bytes.len()..name_length].copy_from_slice(right_bytes);
    let notice_list = NoticeList::default();
    // Safety: the table and switches are the program's, as the caller promises.
    let found_result = unsafe {
        find_function(
            ValueView::TextBytes(&name_buffer[..name_length]),
            find_kind,
            function_table,
            switch_base,
            &notice_list,
        )
    };
    // A name with no message finds a function or fails; only a found one
    // is kept, and a failure runs as written for its message.
    match found_result {
        Ok(Some(function_number)) if !notice_list.has_notices() => {
            let entry_index = site_cache.next_index as usize % FUNCTION_SITE_COUNT;
            site_cache.number_key_items[entry_index] = right_number;
            site_cache.function_number_items[entry_index] = function_number;
            site_cache.used_mask |= 1 << entry_index;
            site_cache.next_index = ((entry_index + 1) % FUNCTION_SITE_COUNT) as u64;
            NumberPair {
                first_number: 0,
                second_number: function_number as u64,
            }
        }
        _ => FALL_BACK,
    }
}

/// The function a call by name found by this name before, if it is kept.
///
/// # Safety
/// The switches are the program's.
#[inline(always)]
unsafe fn find_kept_name(name_bytes: &[u8], find_kind: FindKind, switch_base: *const u8) -> Option<i64> {
    if !(1..=crate::native_layout::MAX_FOUND_NAME_LENGTH).contains(&name_bytes.len()) {
        return None;
    }
    // Safety: the found names are just before the switches, in the
    // program's memory.
    unsafe {
        let found_store = switch_base.sub(crate::native_layout::FOUND_NAMES_SIZE as usize);
        search_kept_functions(found_store, name_bytes, find_kind)
    }
}

/// What a value names, as [`find_named_function`] gives it, or the
/// length of the message of why it fails.
///
/// # Safety
/// The table and switches are the program's.
pub(crate) unsafe fn find_function(
    name_view: crate::value_rules::ValueView<'_>,
    find_kind: FindKind,
    function_table: *const u8,
    switch_base: *const u8,
    notice_list: &NoticeList,
) -> Result<Option<i64>, u64> {
    // Safety: the found names are just before the switches, in the
    // program's memory.
    let found_store = unsafe {
        switch_base.sub(crate::native_layout::FOUND_NAMES_SIZE as usize) as *mut u8
    };
    let kept_name = match name_view {
        crate::value_rules::ValueView::TextBytes(name_bytes)
            if (1..=crate::native_layout::MAX_FOUND_NAME_LENGTH).contains(&name_bytes.len()) =>
        {
            // Safety: as above.
            if let Some(function_number) =
                unsafe { find_kept_function(found_store, name_bytes, find_kind) }
            {
                return Ok(Some(function_number));
            }
            Some(name_bytes)
        }
        _ => None,
    };
    // Safety: the table and switches are the program's, as the caller
    // promises.
    let found_result = unsafe {
        find_looked_function(name_view, find_kind, function_table, switch_base, notice_list)
    };
    if let (Some(name_bytes), Ok(Some(function_number))) = (kept_name, found_result) {
        // Safety: as above.
        unsafe { keep_found_function(found_store, name_bytes, find_kind, function_number) };
    }
    found_result
}

/// The function a call by name found by these bytes and this kind of
/// lookup before, if it is kept: a function can't go away, and a string
/// names the same one each time, with no messages.
///
/// # Safety
/// `found_store` is the program's found names.
unsafe fn find_kept_function(
    found_store: *const u8,
    name_bytes: &[u8],
    find_kind: FindKind,
) -> Option<i64> {
    // Safety: the caller's promise.
    unsafe { search_kept_functions(found_store, name_bytes, find_kind) }
}

/// [`find_kept_function`] in the caller's own code, for a call by name.
///
/// # Safety
/// As [`find_kept_function`].
#[inline(always)]
unsafe fn search_kept_functions(
    found_store: *const u8,
    name_bytes: &[u8],
    find_kind: FindKind,
) -> Option<i64> {
    use crate::native_layout::{FOUND_ENTRY_SIZE, FOUND_NAME_COUNT};
    // The length and the kind, as the first two bytes of an entry hold them.
    let entry_head = name_bytes.len() as u16 | (u16::from(find_kind as u8) << 8);
    // Names asked for together often differ only at their end (`part_1`,
    // `part_2`): their last bytes, read first, tell most entries apart.
    let last_piece = read_last_piece(name_bytes);
    for entry_index in 0..FOUND_NAME_COUNT {
        // Safety: the entries are in the store, as the caller promises.
        unsafe {
            let found_entry = found_store.add(8 + entry_index * FOUND_ENTRY_SIZE);
            if core::ptr::read_unaligned(found_entry as *const u16) == entry_head
                && read_last_piece(core::slice::from_raw_parts(found_entry.add(16), name_bytes.len()))
                    == last_piece
                && crate::value_rules::compare_name_bytes(
                    core::slice::from_raw_parts(found_entry.add(16), name_bytes.len()),
                    name_bytes,
                )
            {
                return Some(core::ptr::read_unaligned(found_entry.add(8) as *const i64));
            }
        }
    }
    None
}

/// The last 8 bytes of a name, or all of a shorter one, as a number.
fn read_last_piece(name_bytes: &[u8]) -> u64 {
    match name_bytes.len().checked_sub(8) {
        Some(piece_start) => u64::from_le_bytes(
            // Can't fail: the piece is 8 bytes.
            name_bytes[piece_start..].try_into().expect("8 bytes"),
        ),
        None => name_bytes
            .iter()
            .fold(0, |piece_value, &name_byte| (piece_value << 8) | u64::from(name_byte)),
    }
}

/// Keeps the function found by these bytes, in place of the oldest.
///
/// # Safety
/// `found_store` is the program's found names; the name is at most
/// [`crate::native_layout::MAX_FOUND_NAME_LENGTH`] bytes.
unsafe fn keep_found_function(
    found_store: *mut u8,
    name_bytes: &[u8],
    find_kind: FindKind,
    function_number: i64,
) {
    use crate::native_layout::{FOUND_ENTRY_SIZE, FOUND_NAME_COUNT};
    // Safety: the store's index and entries, as the caller promises.
    unsafe {
        let next_index = core::ptr::read_unaligned(found_store as *const u64) as usize
            % FOUND_NAME_COUNT;
        core::ptr::write_unaligned(found_store as *mut u64, ((next_index + 1) % FOUND_NAME_COUNT) as u64);
        let found_entry = found_store.add(8 + next_index * FOUND_ENTRY_SIZE);
        *found_entry = name_bytes.len() as u8;
        *found_entry.add(1) = find_kind as u8;
        core::ptr::write_unaligned(found_entry.add(8) as *mut i64, function_number);
        crate::runtime_support::copy_text_part(found_entry.add(16), name_bytes.as_ptr(), name_bytes.len());
    }
}

/// [`find_function`], with no kept names.
///
/// # Safety
/// The table and switches are the program's.
unsafe fn find_looked_function(
    name_view: crate::value_rules::ValueView<'_>,
    find_kind: FindKind,
    function_table: *const u8,
    switch_base: *const u8,
    notice_list: &NoticeList,
) -> Result<Option<i64>, u64> {
    // Safety: the scratch field has 64 bytes of the program's memory, more than a buffer's 32, and nothing else uses it while a name is looked up.
    let value_buffer = unsafe { &mut *(SCRATCH_ADDRESS as *mut ValueBuffer) };
    find_named_function(
        name_view,
        find_kind,
        value_buffer,
        // Safety: the table and switches are the program's, as the caller promises.
        |bare_name| unsafe { find_switched_function(bare_name, function_table, switch_base) },
        notice_list,
    )
    .and_then(|found_number| {
        match found_number.and_then(|found_number| find_dynamic_refusal(found_number, find_kind)) {
            Some(function_failure) => Err(function_failure),
            None => Ok(found_number),
        }
    })
    .map_err(|function_failure| {
        let message_length = write_function_failure(function_failure);
        match function_failure {
            // `$name()` of these is PHP's error inside their own frame.
            // Safety: no cells are passed, so none are read.
            FunctionFailure::DynamicCall(function_name) => unsafe {
                append_call_frame(message_length, function_name, core::ptr::null(), 0)
            },
            _ => message_length,
        }
    })
}

/// The number of the function a call names, or the length of the message
/// of why it can't be called.
///
/// # Safety
/// As [`find_function`]'s, for a call's `find_kind`.
pub(crate) unsafe fn find_function_number(
    name_view: ValueView<'_>,
    find_kind: FindKind,
    function_table: *const u8,
    switch_base: *const u8,
    notice_list: &NoticeList,
) -> Result<i64, u64> {
    // Safety: as this function's contract.
    let found_result =
        unsafe { find_function(name_view, find_kind, function_table, switch_base, notice_list) };
    // Can't fail: find_named_function gives a call's kinds a number or an error, never none.
    found_result.map(|found_number| found_number.expect("a call finds a function"))
}

/// The number of a function the script can call now, by its name as
/// written (any case): the script's own first, then those code from
/// `eval` declared, then nphp's, then PHP's that nphp doesn't have.
///
/// # Safety
/// The table and switches are the program's.
unsafe fn find_switched_function(
    bare_name: &[u8],
    function_table: *const u8,
    switch_base: *const u8,
) -> Option<i64> {
    // Safety: the table and switches are the program's, as the caller promises.
    let script_number = unsafe { find_script_function(bare_name, function_table, switch_base) };
    if script_number.is_some() {
        return script_number;
    }
    // No code of `eval` can declare a function of an extension.
    let name_bit = NameFilter::find_name_bit(bare_name);
    // Safety: as above.
    if let Some(function_index) =
        unsafe { find_extension_function(bare_name, name_bit, function_table, switch_base) }
    {
        return Some(function_index);
    }
    if OWN_NAME_FILTER.has_bit(name_bit) {
        for (own_name, own_number) in OWN_FUNCTION_ITEMS {
            if is_same_function_name(bare_name, own_name.as_bytes()) {
                return Some(own_number);
            }
        }
    }
    // Most names a script asks about are none of PHP's: the filter says so
    // without a search.
    static PHP_NAME_FILTER: NameFilter = NameFilter::create_filter(name_lists::FUNCTION_NAMES);
    if !PHP_NAME_FILTER.has_bit(name_bit) {
        return None;
    }
    // PHP's names are short: a longer one is none of them.
    let mut lower_bytes = [0u8; MAX_PHP_NAME_LENGTH];
    let lower_name = lower_bytes.get_mut(..bare_name.len())?;
    lower_name.copy_from_slice(bare_name);
    lower_name.make_ascii_lowercase();
    has_php_function(lower_name).then_some(MISSING_FUNCTION)
}

/// The number of a function the script itself declared and can call now,
/// by its name as written (any case): in its files, or in code from
/// `eval`.
///
/// # Safety
/// The table and switches are the program's.
unsafe fn find_script_function(
    bare_name: &[u8],
    function_table: *const u8,
    switch_base: *const u8,
) -> Option<i64> {
    let own_count = read_table_number(function_table, 4) as usize;
    if let Some(function_index) =
        // Safety: the table and switches are the program's, as the caller promises.
        unsafe { search_table(bare_name, function_table, switch_base, 0..own_count) }
    {
        return Some(function_index);
    }
    // No script finds what nphp calls by a name of its own.
    if bare_name.first() == Some(&0) {
        return None;
    }
    // Safety: the field is 8 bytes of the program's memory at a fixed place.
    let find_address = unsafe { *(EVAL_FIND_ADDRESS as *const u64) };
    if find_address != 0 {
        // Safety: only the piece for `eval` writes this field, with the address of a routine of this type.
        let find_routine: EvalFindRoutine = unsafe { core::mem::transmute(find_address) };
        // Safety: the routine reads the name's bytes, as many as given.
        let eval_number = unsafe { find_routine(bare_name.as_ptr(), bare_name.len() as u64) };
        if eval_number >= 0 {
            return Some(EVAL_FUNCTION_BASE + eval_number);
        }
    }
    None
}

/// The number of a function of the script that can be called now, by
/// its name as written (any case).
///
/// # Safety
/// The table and switches are the program's.
pub(crate) unsafe fn find_table_function(
    bare_name: &[u8],
    function_table: *const u8,
    switch_base: *const u8,
) -> Option<i64> {
    let own_count = read_table_number(function_table, 4) as usize;
    // Safety: as this function's contract.
    unsafe {
        search_table(bare_name, function_table, switch_base, 0..own_count).or_else(|| {
            let name_bit = NameFilter::find_name_bit(bare_name);
            find_extension_function(bare_name, name_bit, function_table, switch_base)
        })
    }
}

/// [`find_table_function`] among the functions of the extensions, whose
/// names the table has a filter of: a script may carry hundreds of them,
/// and most names it looks for are its own. `name_bit` is the name's
/// ([`NameFilter::find_name_bit`]).
///
/// # Safety
/// The table and switches are the program's.
#[inline(always)]
unsafe fn find_extension_function(
    bare_name: &[u8],
    name_bit: usize,
    function_table: *const u8,
    switch_base: *const u8,
) -> Option<i64> {
    let filter_bit = name_bit % (8 * FUNCTION_FILTER_SIZE);
    // Safety: the filter is in every table, and the bit in the filter.
    let filter_byte = unsafe { *function_table.add(FUNCTION_FILTER_START + filter_bit / 8) };
    if filter_byte >> (filter_bit % 8) & 1 == 0 {
        return None;
    }
    let [function_count, own_count] =
        [0, 4].map(|field_offset| read_table_number(function_table, field_offset) as usize);
    // Safety: as this function's contract.
    unsafe { search_table(bare_name, function_table, switch_base, own_count..function_count) }
}

/// [`find_table_function`] among the entries of `entry_range`.
///
/// # Safety
/// The table and switches are the program's, and the table has the entries.
#[inline(always)]
unsafe fn search_table(
    bare_name: &[u8],
    function_table: *const u8,
    switch_base: *const u8,
    entry_range: core::ops::Range<usize>,
) -> Option<i64> {
    for entry_index in entry_range {
        let entry_offset = FUNCTION_ENTRIES_START + entry_index * FUNCTION_ENTRY_SIZE;
        let name_length = read_table_number(function_table, entry_offset + 4) as usize;
        if name_length != bare_name.len() {
            continue;
        }
        let name_offset = read_table_number(function_table, entry_offset) as usize;
        let lower_name =
            // Safety: the table nphp wrote has the name's bytes at that offset.
            unsafe { core::slice::from_raw_parts(function_table.add(name_offset), name_length) };
        // Names that differ often differ in their last byte: one compare
        // says so ([`is_same_function_name`] reads them all).
        if bare_name.last().map(u8::to_ascii_lowercase) != lower_name.last().copied()
            || !is_same_function_name(bare_name, lower_name)
        {
            continue;
        }
        let function_index = read_table_number(function_table, entry_offset + 8);
        let function_flags = read_table_number(function_table, entry_offset + 12);
        let is_on = function_flags & ALWAYS_ON_FLAG != 0
            // Safety: the program has a switch for each function of its table.
            || unsafe { *switch_base.add(function_index as usize) } != 0;
        if is_on {
            return Some(i64::from(function_index));
        }
        // Another declaration of the name may be on.
    }
    None
}

/// Shows `visit_name` the name, in lower case, of each function of the
/// script that can be called now, in the order they are declared.
///
/// # Safety
/// The table and switches are the program's.
pub(crate) unsafe fn visit_table_functions(
    function_table: *const u8,
    switch_base: *const u8,
    visit_name: &mut dyn FnMut(&[u8]),
) {
    // The extensions' functions come after the script's.
    let function_count = read_table_number(function_table, 4) as usize;
    for listed_rank in 0..function_count {
        // Above the flag of the entry at a place: which entry is listed
        // at that place.
        let rank_offset = FUNCTION_ENTRIES_START + listed_rank * FUNCTION_ENTRY_SIZE;
        let entry_index = (read_table_number(function_table, rank_offset + 12) >> 1) as usize;
        if entry_index >= function_count {
            continue;
        }
        let entry_offset = FUNCTION_ENTRIES_START + entry_index * FUNCTION_ENTRY_SIZE;
        let name_offset = read_table_number(function_table, entry_offset) as usize;
        let name_length = read_table_number(function_table, entry_offset + 4);
        if name_length == HIDDEN_NAME_LENGTH {
            continue;
        }
        let name_length = name_length as usize;
        let function_index = read_table_number(function_table, entry_offset + 8);
        let function_flags = read_table_number(function_table, entry_offset + 12);
        // Safety: the table nphp wrote has the name's bytes at that offset,
        // and the program has a switch for each function of its table.
        unsafe {
            if function_flags & ALWAYS_ON_FLAG != 0 || *switch_base.add(function_index as usize) != 0
            {
                visit_name(core::slice::from_raw_parts(
                    function_table.add(name_offset),
                    name_length,
                ));
            }
        }
    }
}

/// Where the function of `function_number` is declared: its file's part
/// below the site's root, and the line.
///
/// # Safety
/// The table is one nphp wrote.
pub(crate) unsafe fn find_table_place(
    function_table: *const u8,
    function_number: i64,
) -> Option<(&'static [u8], u32)> {
    // Safety: as this function's contract.
    let function_record = unsafe { find_function_record(function_table, function_number)? };
    if function_record.is_extension() {
        return None;
    }
    Some((function_record.site_part, function_record.declared_line))
}

/// What a function table says of a function besides its name in lower
/// case.
pub(crate) struct FunctionRecord {
    pub(crate) declared_line: u32,
    /// Its file's part below the site's root.
    pub(crate) site_part: &'static [u8],
    pub(crate) function_name: &'static [u8],
    pub(crate) parameter_count: u32,
    /// How many of its parameters have no default value.
    pub(crate) required_count: u32,
    /// Whether it has `&...$rest`.
    pub(crate) shares_rest: bool,
    /// Whether it is a `function &name()`.
    pub(crate) gives_reference: bool,
    /// For each parameter, its line, its name's length and its name.
    parameter_bytes: *const u8,
}

impl FunctionRecord {
    /// Whether it is a function of an extension, whose piece looks at its
    /// values.
    pub(crate) fn is_extension(&self) -> bool {
        self.declared_line == EXTENSION_RECORD_LINE
    }

    /// Whether it is one that takes `...$values`.
    pub(crate) fn takes_rest(&self) -> bool {
        self.is_extension() && self.required_count != 0
    }

    /// The line and the name of each parameter.
    pub(crate) fn list_parameters(&self) -> impl Iterator<Item = (u32, &'static [u8])> {
        self.list_shared_parameters()
            .map(|(line_number, parameter_name, _)| (line_number, parameter_name))
    }

    /// The same, with whether it is `&$name`.
    pub(crate) fn list_shared_parameters(
        &self,
    ) -> impl ExactSizeIterator<Item = (u32, &'static [u8], bool)> {
        let mut parameter_offset = 0;
        let parameter_bytes = self.parameter_bytes;
        (0..self.parameter_count).map(move |_| {
            let line_number = read_table_number(parameter_bytes, parameter_offset);
            let flagged_length = read_table_number(parameter_bytes, parameter_offset + 4);
            let name_length = (flagged_length & (SHARED_PARAMETER_FLAG - 1)) as usize;
            // Safety: the table nphp wrote has the name's bytes after its
            // line and length.
            let name_bytes = unsafe {
                core::slice::from_raw_parts(parameter_bytes.add(parameter_offset + 8), name_length)
            };
            parameter_offset += 8 + name_length;
            (line_number, name_bytes, flagged_length & SHARED_PARAMETER_FLAG != 0)
        })
    }
}

/// The record of the function of `function_number`.
///
/// # Safety
/// The table is one nphp wrote.
pub(crate) unsafe fn find_function_record(
    function_table: *const u8,
    function_number: i64,
) -> Option<FunctionRecord> {
    // The entries are in the order of the functions' numbers: a search
    // that halves them.
    let (mut first_entry, mut end_entry) = (0, read_table_number(function_table, 0) as usize);
    while first_entry < end_entry {
        let entry_index = (first_entry + end_entry) / 2;
        let entry_offset = FUNCTION_ENTRIES_START + entry_index * FUNCTION_ENTRY_SIZE;
        let entry_number = i64::from(read_table_number(function_table, entry_offset + 8));
        if entry_number < function_number {
            first_entry = entry_index + 1;
            continue;
        }
        if entry_number > function_number {
            end_entry = entry_index;
            continue;
        }
        let record_offset = read_table_number(function_table, entry_offset + 16) as usize;
        let read_field = |field_index: usize| {
            read_table_number(function_table, record_offset + 4 * field_index)
        };
        let part_length = read_field(1) as usize;
        let name_length = read_field(2) as usize;
        // Safety: the table nphp wrote has the part's bytes, the name's
        // and the parameters' after the record's 5 numbers.
        return Some(unsafe {
            let part_start = function_table.add(record_offset + 20);
            FunctionRecord {
                declared_line: read_field(0),
                site_part: core::slice::from_raw_parts(part_start, part_length),
                function_name: core::slice::from_raw_parts(part_start.add(part_length), name_length),
                parameter_count: read_field(3),
                required_count: read_field(4) & (SHARED_REST_FLAG - 1),
                shares_rest: read_field(4) & SHARED_REST_FLAG != 0,
                gives_reference: read_field(4) & SHARED_RESULT_FLAG != 0,
                parameter_bytes: part_start.add(part_length + name_length),
            }
        });
    }
    None
}

/// A new list of `list_capacity` places, with the values of `old_list`
/// (which is given back) if there is one; null when there is no memory
/// for it (the old one stays).
///
/// # Safety
/// `old_list` is null or a list.
unsafe fn create_list(list_capacity: u64, old_list: *mut ArgumentList) -> *mut ArgumentList {
    let list_size = core::mem::size_of::<ArgumentList>() as u64
        + list_capacity * core::mem::size_of::<ValueCell>() as u64;
    let list_block = allocate_uncounted(list_size);
    if list_block.is_null() {
        return core::ptr::null_mut();
    }
    // Safety: the block was made with room for the list's header and `list_capacity` cells; the old list's values fit, as it is smaller.
    unsafe {
        let argument_list = text_heap::find_text_bytes(list_block) as *mut ArgumentList;
        *argument_list = ArgumentList {
            list_capacity,
            list_length: 0,
            list_block: list_block as u64,
            header_padding: 0,
        };
        if !old_list.is_null() {
            let old_length = (*old_list).list_length;
            core::ptr::copy_nonoverlapping(
                find_list_cell(old_list, 0),
                find_list_cell(argument_list, 0),
                old_length as usize,
            );
            (*argument_list).list_length = old_length;
            release_uncounted((*old_list).list_block as *mut TextBlock);
        }
        argument_list
    }
}

/// The cell `list_index` of a list.
///
/// # Safety
/// `argument_list` is a list with that place.
unsafe fn find_list_cell(argument_list: *mut ArgumentList, list_index: u64) -> *mut ValueCell {
    // Safety: the list's cells follow its header, and the caller asks for one it has.
    unsafe { (argument_list.add(1) as *mut ValueCell).add(list_index as usize) }
}

pub(crate) fn write_function_failure(function_failure: FunctionFailure<'_>) -> u64 {
    write_stop(find_stop_kind(function_failure.find_thrown_class()), |message_writer| {
        function_failure.write_message(message_writer)
    })
}

/// A number of a function table, at `byte_offset`.
fn read_table_number(function_table: *const u8, byte_offset: usize) -> u32 {
    // Safety: the table nphp wrote has a number at that offset.
    unsafe { core::ptr::read_unaligned(function_table.add(byte_offset) as *const u32) }
}

/// The handlers' functions, and some functions for settings, with the
/// values they usually take, done before anything else
/// [`nphp_resolve_call`] sets up: `get_error_handler()`,
/// `restore_error_handler()`, `set_error_handler(string)` or
/// `set_error_handler(string, int)`, `trigger_error(string, int)` of a
/// level that doesn't end the script, `set_time_limit(int)`,
/// `ini_restore(string)`, and `ini_parse_quantity(string)` of a
/// quantity with no warning. They give no warning; `None` for any other
/// call, which takes the long way.
///
/// # Safety
/// As [`nphp_resolve_call`]'s.
#[inline(always)]
unsafe fn resolve_quick_call(
    call_state: &mut CallState,
    function_table: *const u8,
    switch_base: *const u8,
) -> Option<u64> {
    let argument_cells = call_state.argument_cells as *const ValueCell;
    let argument_count = call_state.argument_count;
    match call_state.function_number {
        GET_HANDLER_FUNCTION if argument_count == 0 => {
            let current_handler =
                find_handler_state().map_or(HandlerEntry::create_empty(), |handler_state| {
                    handler_state.current_handler
                });
            Some(give_handler_name(call_state, &current_handler))
        }
        RESTORE_HANDLER_FUNCTION if argument_count == 0 => {
            if let Some(handler_state) = find_handler_state() {
                handler_state.pop_handler();
            }
            give_value(call_state, 0, TRUE_TAG);
            Some(0)
        }
        SET_HANDLER_FUNCTION
            if (argument_count == 1
                || argument_count == 2 && read_tag(argument_cells.wrapping_add(1)) == INTEGER_TAG)
                && read_tag(argument_cells) == TEXT_TAG =>
        {
            let notice_list = NoticeList::default();
            // Safety: a string's cell, and the table and switches are the program's.
            let found_result = unsafe {
                find_function(
                    view_cell(argument_cells),
                    FindKind::HandlerCheck,
                    function_table,
                    switch_base,
                    &notice_list,
                )
            };
            if notice_list.has_notices() {
                keep_notices(&notice_list);
            }
            let function_number = match found_result {
                // Can't fail: find_named_function gives a call's kinds a number or an error, never none.
                Ok(found_number) => found_number?,
                // A name that finds no function fails, with PHP's error.
                // Safety: the call state is unchanged, so it still holds the call's cells.
                Err(message_length) => return Some(unsafe { append_own_frame(message_length, call_state) }),
            };
            // The long way looks at what it takes by reference.
            if function_number >= EVAL_FUNCTION_BASE {
                return None;
            }
            let level_mask = if argument_count == 2 {
                // Safety: a whole number's cell; PHP keeps it in a C `int`.
                i64::from(unsafe { (*argument_cells.add(1)).cell_payload } as i64 as i32)
            } else {
                E_ALL
            };
            let handler_state = create_handler_state()?;
            // Safety: a cell tagged as a string holds a live string.
            let new_handler = unsafe {
                HandlerEntry::create_shared(
                    function_number,
                    level_mask,
                    (*argument_cells).cell_payload as *mut TextBlock,
                )
            };
            let old_handler = handler_state.current_handler;
            if !handler_state.push_handler(new_handler) {
                new_handler.release_entry();
                return None;
            }
            Some(give_handler_name(call_state, &old_handler))
        }
        TRIGGER_ERROR_FUNCTION
            if argument_count == 2
                && read_tag(argument_cells) == TEXT_TAG
                && read_tag(argument_cells.wrapping_add(1)) == INTEGER_TAG =>
        {
            // Safety: a whole number's cell.
            let error_level = unsafe { (*argument_cells.add(1)).cell_payload } as i64;
            if !matches!(error_level, E_USER_WARNING | E_USER_NOTICE | E_USER_DEPRECATED) {
                return None;
            }
            // A message no handler takes and the level doesn't report
            // shows nothing: none is kept.
            if error_level & read_error_level() != 0 || find_level_handler(error_level).is_some() {
                // Safety: a string's cell.
                if let ValueView::TextBytes(message_bytes) = unsafe { view_cell(argument_cells) } {
                    keep_message_bytes(error_level, message_bytes);
                }
            }
            give_value(call_state, 0, TRUE_TAG);
            Some(0)
        }
        TIME_LIMIT_FUNCTION if argument_count == 1 && read_tag(argument_cells) == INTEGER_TAG => {
            // Safety: a whole number's cell.
            let limit_seconds = unsafe { (*argument_cells).cell_payload } as i64;
            // The setting takes the number, and the count starts again.
            let mut integer_buffer = [0; 20];
            let seconds_text = format_integer(limit_seconds, &mut integer_buffer);
            if !ProgramPlace.write_own_value(OwnSetting::MaxExecutionTime, seconds_text) {
                crate::script_clock::start_time_limit(limit_seconds);
            }
            give_value(call_state, 0, TRUE_TAG);
            Some(0)
        }
        INI_RESTORE_FUNCTION if argument_count == 1 && read_tag(argument_cells) == TEXT_TAG => {
            // Safety: a string's cell.
            let ValueView::TextBytes(setting_name) = (unsafe { view_cell(argument_cells) }) else {
                return None;
            };
            restore_setting(&mut ProgramPlace, setting_name);
            give_value(call_state, 0, NULL_TAG);
            Some(0)
        }
        PARSE_QUANTITY_FUNCTION if argument_count == 1 && read_tag(argument_cells) == TEXT_TAG => {
            // Safety: a string's cell.
            let ValueView::TextBytes(quantity_text) = (unsafe { view_cell(argument_cells) }) else {
                return None;
            };
            // A quantity with a warning takes the long way, which gives it.
            let (quantity_number, None) = read_quantity(quantity_text, true) else {
                return None;
            };
            give_value(call_state, quantity_number, INTEGER_TAG);
            Some(0)
        }
        ERROR_REPORTING_FUNCTION if argument_count == 0 => {
            give_value(call_state, read_error_level() as u64, INTEGER_TAG);
            Some(0)
        }
        ERROR_REPORTING_FUNCTION if argument_count == 1 && read_tag(argument_cells) == INTEGER_TAG => {
            // Safety: a whole number's cell.
            let new_level = unsafe { (*argument_cells).cell_payload } as i64;
            let old_level = read_error_level();
            // The setting `error_reporting` takes the number.
            if new_level != old_level && !write_level_value(new_level) {
                return None;
            }
            give_value(call_state, old_level as u64, INTEGER_TAG);
            Some(0)
        }
        MEMORY_USAGE_FUNCTION | PEAK_USAGE_FUNCTION if argument_count == 0 => {
            let usage_value =
                find_usage_value(call_state.function_number, None, &NoticeList::default());
            give_value(call_state, usage_value as u64, INTEGER_TAG);
            Some(0)
        }
        INI_GET_FUNCTION if argument_count == 1 => {
            // Safety: the call's cells have values.
            unsafe { give_shared_setting(call_state, argument_cells) }.then_some(0)
        }
        INI_SET_FUNCTION | INI_ALTER_FUNCTION if argument_count == 2 => {
            // Safety: the call's cells have values.
            unsafe { give_shared_setting(call_state, argument_cells) }.then_some(0)
        }
        _ => None,
    }
}
