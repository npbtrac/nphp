//! The values of a call given by name (`$name(size: 1)`,
//! `call_user_func($name, size: 1)`), for a function known only while
//! the program runs, and the errors of a parameter with no value: part
//! of the runtime's piece for names (`names_runtime.rs`).
//!
//! nphp writes a list of the names of each such call in the constant
//! data ([`NameList`]). The values stay in the caller's cells: they are
//! copied in the order of the parameters, a parameter left out with no
//! value, on the call's stack, or in a block of their own when they are
//! many, which is let go of after the call.
//!
//! The rules and the messages are those of interpreter mode
//! (`call_named` in `script_interpreter.rs`).

use core::fmt::Write;

use crate::array_items::ItemValue;
use crate::closure_calls::{enter_closure, resolve_closure};
use crate::native_layout::{CALL_RULE_ADDRESS, PLACE_PATH_OFFSET};
use crate::value_types::CallRule;
use crate::function_names::{find_function_number, find_function_record};
use crate::native_layout::{
    EVAL_PARAMETER_ADDRESS, FALSE_TAG, INTEGER_TAG, MESSAGE_ADDRESS, NULL_TAG, UNSET_TAG,
};
use crate::php_messages::{ValueNotice, NoticeList, write_call_frame, write_lossy_path, write_named_frame};
use crate::text_heap::TextBlock;
use crate::named_calls::{LeftValues, PLACE_CELL_COUNT, NameList, NamedState, write_user_call};
use crate::value_cells::{
    BEGUN_REPORT_KIND, FEW_ARGUMENTS_KIND, OWN_LIMIT_KIND, STOP_PLACE_MARK, USER_CALL_MARK, split_marked_frames,
    ValueCell, allocate_uncounted, append_frame_text, find_stop_kind, keep_notices, read_tag,
    release_uncounted, view_cell, write_failure, write_message, write_stop,
};
use crate::value_rules::{
    ARRAY_CALL_FUNCTION, COMBINED_FRACTION_FUNCTION, COMBINED_FRACTION_NOTICE, CallFailure, EVAL_FUNCTION_BASE, FindKind, FunctionFailure, NAMED_ARGUMENT_FAILURE, ParameterPlace, USER_CALL_FUNCTION, ValueView, find_own_default, find_own_name, find_own_place, find_rest_failure, write_missing_argument,
};

/// What starts a frame whose place the compiled code gives, in a report
/// the piece for `eval` began.
const PLACE_FRAME_MARK: u8 = 3;

/// The routine of the piece for `eval` that finds a parameter of a
/// function code from `eval` declared (by the number it found), by its
/// name: its place in the list, or -1.
pub type EvalParameterRoutine = unsafe extern "C" fn(u64, *const u8, u64) -> i64;

/// The parameter named `argument_name` of the function
/// `function_number`, wherever it is declared.
///
/// # Safety
/// The table is the program's, and the number one it found.
unsafe fn find_parameter_place(
    function_table: *const u8,
    function_number: i64,
    argument_name: &[u8],
) -> Option<ParameterPlace> {
    let function_number = resolve_closure(function_number);
    if function_number < 0 {
        return find_own_place(function_number, argument_name);
    }
    if function_number >= EVAL_FUNCTION_BASE {
        // Safety: the number came from the piece for `eval`, which wrote
        // its routine's address in this field when it started.
        let parameter_index = unsafe {
            let find_routine: EvalParameterRoutine =
                core::mem::transmute(*(EVAL_PARAMETER_ADDRESS as *const u64));
            find_routine(
                (function_number - EVAL_FUNCTION_BASE) as u64,
                argument_name.as_ptr(),
                argument_name.len() as u64,
            )
        };
        return u32::try_from(parameter_index).ok().map(ParameterPlace::KnownParameter);
    }
    // Safety: as this function's contract.
    let function_record = unsafe { find_function_record(function_table, function_number)? };
    let parameter_index = function_record
        .list_parameters()
        .position(|(_, parameter_name)| parameter_name == argument_name);
    match parameter_index {
        Some(parameter_index) => Some(ParameterPlace::KnownParameter(parameter_index as u32)),
        None => function_record.takes_rest().then_some(ParameterPlace::RestValue),
    }
}

/// Where the first names of a call are in the list of the function's
/// parameters: each is searched once, and asked for several times.
struct FoundPlaces {
    function_table: *const u8,
    function_number: i64,
    name_list: NameList,
    first_places: [Option<ParameterPlace>; PLACE_CELL_COUNT],
}

impl FoundPlaces {
    /// Searches the names left to give.
    ///
    /// # Safety
    /// As [`find_parameter_place`]'s.
    unsafe fn search_names(
        function_table: *const u8,
        function_number: i64,
        left_values: &LeftValues,
    ) -> FoundPlaces {
        let mut found_places = FoundPlaces {
            function_table,
            function_number,
            name_list: left_values.name_list,
            first_places: [None; PLACE_CELL_COUNT],
        };
        for name_index in left_values.list_name_indexes().take_while(|&name_index| name_index < PLACE_CELL_COUNT) {
            // Safety: as this function's contract.
            found_places.first_places[name_index] = unsafe { found_places.search_name(name_index) };
        }
        found_places
    }

    /// # Safety
    /// As [`find_parameter_place`]'s.
    unsafe fn search_name(&self, name_index: usize) -> Option<ParameterPlace> {
        // Safety: as this function's contract.
        unsafe {
            find_parameter_place(self.function_table, self.function_number, self.name_list.find_name(name_index))
        }
    }

    /// The place of a name left to give.
    fn find_place(&self, name_index: usize) -> Option<ParameterPlace> {
        match self.first_places.get(name_index) {
            Some(&first_place) => first_place,
            // Safety: as when the first names were searched.
            None => unsafe { self.search_name(name_index) },
        }
    }
}

/// Checks the name `name_index` of a call of the function
/// `function_number`, once its value is worked out: gives 0, or the
/// length of the message when the function has no such parameter, or it
/// has a value already.
///
/// # Safety
/// The list and the table are the program's; the number is one it found.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_check_name(
    function_number: i64,
    list_start: *const u8,
    name_index: u64,
    function_table: *const u8,
) -> u64 {
    let name_list = NameList { list_start };
    let argument_name = name_list.find_name(name_index as usize);
    // Safety: as this function's contract.
    let parameter_place = unsafe { find_parameter_place(function_table, function_number, argument_name) };
    let is_repeated = match parameter_place {
        None => return write_name_failure(FunctionFailure::UnknownParameter(argument_name)),
        Some(ParameterPlace::KnownParameter(parameter_index))
            if (parameter_index as usize) < name_list.count_positional() =>
        {
            true
        }
        Some(_) => name_list
            .list_names()
            .take(name_index as usize)
            .any(|earlier_name| earlier_name == argument_name),
    };
    if is_repeated {
        return write_name_failure(FunctionFailure::RepeatedParameter(argument_name));
    }
    0
}

fn write_name_failure(function_failure: FunctionFailure<'_>) -> u64 {
    let stop_kind = match function_failure.find_thrown_class() {
        Some(thrown_class) => find_stop_kind(Some(thrown_class)),
        None => OWN_LIMIT_KIND,
    };
    write_stop(stop_kind, |message_writer| function_failure.write_message(message_writer))
}

/// Adds to the message of a failure of `call_user_func` its frame.
fn append_user_frame(left_values: &LeftValues, message_length: u64) -> u64 {
    append_frame_text(message_length, &mut |frame_writer| left_values.write_user_frame(frame_writer))
}

/// Puts the values of a call whose last ones have names in the order of
/// its function's parameters, in a block of its own, and finds the
/// function `call_user_func` calls. After it, `named_state` holds the call
/// as `nphp_resolve_call` takes one. Gives 0, or the length of the
/// message of why the call fails.
///
/// # Safety
/// `named_state` holds the call's function, a number the program found,
/// and its values' cells; the list, the table and the switches are the
/// program's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_place_arguments(
    named_state: *mut NamedState,
    list_start: *const u8,
    function_table: *const u8,
    switch_base: *const u8,
) -> u64 {
    // Safety: the compiled code passes the state's bytes of its stack, which no one
    // else uses during the call.
    let named_state = unsafe { &mut *named_state };
    let name_list = NameList { list_start };
    let first_cell = named_state.argument_cells as *const ValueCell;
    let mut function_number = enter_closure(named_state.function_number);
    named_state.place_block = 0;
    named_state.user_cells = 0;
    named_state.user_names = 0;
    named_state.fails_last = 0;
    let mut left_values = LeftValues {
        positional_cells: first_cell,
        positional_count: name_list.count_positional(),
        // Safety: the values with names follow the others.
        named_cells: unsafe { first_cell.add(name_list.count_positional()) },
        name_list,
        taken_name: None,
    };
    let is_user_call = function_number == USER_CALL_FUNCTION;
    let mut user_places = None;
    while function_number == USER_CALL_FUNCTION {
        // Safety: as this function's contract.
        match unsafe { find_user_function(&mut left_values, function_table, switch_base) } {
            Ok(found_places) => {
                function_number = enter_closure(found_places.function_number);
                user_places = Some(found_places);
            }
            Err(message_length) => return message_length,
        }
        if named_state.user_cells == 0 {
            named_state.user_cells = first_cell as u64;
            named_state.user_names = list_start as u64;
            // PHP makes the call that `call_user_func` asks for itself.
            // Safety: the field is in the program's memory.
            unsafe { *(CALL_RULE_ADDRESS as *mut u64) = CallRule::InternalCall as u64 };
        }
    }
    let found_places = match user_places {
        Some(found_places) => found_places,
        // Safety: as this function's contract.
        None => unsafe { FoundPlaces::search_names(function_table, function_number, &left_values) },
    };
    let mut argument_count = left_values.positional_count;
    let mut rest_count = 0;
    for name_index in left_values.list_name_indexes() {
        match found_places.find_place(name_index) {
            Some(ParameterPlace::KnownParameter(parameter_index)) => {
                argument_count = argument_count.max(parameter_index as usize + 1);
            }
            _ => rest_count += 1,
        }
    }
    let place_cells = if argument_count <= PLACE_CELL_COUNT {
        named_state.place_cells.as_mut_ptr()
    } else {
        let place_block = allocate_uncounted((argument_count * core::mem::size_of::<ValueCell>()) as u64);
        if place_block.is_null() {
            return write_failure(crate::script_memory::find_text_failure());
        }
        named_state.place_block = place_block as u64;
        // Safety: the block gives this many bytes after its head.
        unsafe { crate::text_heap::find_text_bytes(place_block) as *mut ValueCell }
    };
    // The values stay the caller's: their cells are read there, with no
    // use counted.
    // Safety: the block has a cell for each parameter up to the last one
    // given, and the call's cells have values.
    unsafe {
        for argument_index in 0..argument_count {
            let place_cell = place_cells.add(argument_index);
            if argument_index < left_values.positional_count {
                core::ptr::copy_nonoverlapping(
                    left_values.positional_cells.add(argument_index),
                    place_cell,
                    1,
                );
            } else {
                *place_cell = ValueCell {
                    cell_payload: 0,
                    cell_tag: u64::from(UNSET_TAG),
                };
            }
        }
        for name_index in left_values.list_name_indexes() {
            if let Some(ParameterPlace::KnownParameter(parameter_index)) = found_places.find_place(name_index) {
                core::ptr::copy_nonoverlapping(
                    left_values.named_cells.add(name_index),
                    place_cells.add(parameter_index as usize),
                    1,
                );
            }
        }
    }
    named_state.function_number = function_number;
    named_state.argument_cells = place_cells as u64;
    named_state.argument_count = argument_count as u64;
    let message_length = if function_number < 0 {
        // Safety: the cells are the block's.
        unsafe { fill_own_defaults(function_number, place_cells, argument_count, (&left_values, rest_count)) }
    } else if function_number < EVAL_FUNCTION_BASE {
        // Safety: as this function's contract; the cells are the block's.
        unsafe {
            check_table_call(function_table, function_number, (place_cells, argument_count), (&left_values, rest_count))
        }
    } else {
        0
    };
    named_state.fails_last = u64::from(message_length != 0 && !is_user_call && rest_count == 0);
    // Safety: the state holds the call.
    unsafe { nphp_mark_user_call(named_state, message_length) }
}

/// The function `call_user_func` calls with the values left, which its
/// first value names and is taken from them, with the places of the names;
/// or the length of a message.
///
/// # Safety
/// As [`nphp_place_arguments`]'s.
unsafe fn find_user_function(
    left_values: &mut LeftValues,
    function_table: *const u8,
    switch_base: *const u8,
) -> Result<FoundPlaces, u64> {
    let name_list = left_values.name_list;
    if left_values.positional_count == 0 {
        left_values.taken_name = left_values
            .list_name_indexes()
            .find(|&name_index| name_list.find_name(name_index) == b"callback");
    }
    let Some(callback_cell) = left_values.find_callback_cell() else {
        let message_length =
            write_name_failure(FunctionFailure::WrongCount("call_user_func", "at least 1 argument", 0));
        return Err(append_user_frame(left_values, message_length));
    };
    let notice_list = NoticeList::default();
    // Safety: the cell has a value; the table and the switches are the
    // program's.
    let found_result = unsafe {
        find_function_number(
            view_cell(callback_cell),
            FindKind::UserCall,
            function_table,
            switch_base,
            &notice_list,
        )
    };
    keep_notices(&notice_list);
    let function_number =
        found_result.map_err(|message_length| append_user_frame(left_values, message_length))?;
    // Each name is one of that function's parameters, before it is called.
    let first_named = left_values.positional_count.saturating_sub(1);
    // Safety: as this function's contract.
    let found_places = unsafe { FoundPlaces::search_names(function_table, function_number, left_values) };
    for name_index in left_values.list_name_indexes() {
        let argument_name = name_list.find_name(name_index);
        let name_failure =
            match found_places.find_place(name_index) {
                None => {
                    // PHP warns of it before it looks at the names.
                    if function_number == COMBINED_FRACTION_FUNCTION {
                        let use_notice = NoticeList::default();
                        use_notice.add_notice(ValueNotice::DeprecatedUse(COMBINED_FRACTION_NOTICE));
                        keep_notices(&use_notice);
                    }
                    FunctionFailure::UnknownParameter(argument_name)
                }
                Some(ParameterPlace::KnownParameter(parameter_index))
                    if (parameter_index as usize) < first_named =>
                {
                    FunctionFailure::RepeatedParameter(argument_name)
                }
                Some(_) => continue,
            };
        return Err(append_user_frame(left_values, write_name_failure(name_failure)));
    }
    if left_values.positional_count > 0 {
        // Safety: there is at least one more cell.
        left_values.positional_cells = unsafe { left_values.positional_cells.add(1) };
        left_values.positional_count -= 1;
    }
    Ok(found_places)
}

/// Gives nphp's own function PHP's values of the parameters left out
/// before one that is given: 0, or the length of the message when one has
/// none, or when names are left that the function doesn't take
/// (`rest_count`).
///
/// # Safety
/// The cells are the call's block, `argument_count` of them.
unsafe fn fill_own_defaults(
    function_number: i64,
    place_cells: *mut ValueCell,
    argument_count: usize,
    (left_values, rest_count): (&LeftValues, usize),
) -> u64 {
    let own_name = find_own_name(function_number).unwrap_or("?");
    // Safety: the caller gives that many cells; one left out is shown as
    // null.
    let list_views = || (0..argument_count).map(|cell_index| unsafe { view_cell(place_cells.add(cell_index)) });
    for argument_index in 0..argument_count {
        // Safety: as above.
        let place_cell = unsafe { place_cells.add(argument_index) };
        if read_tag(place_cell) != UNSET_TAG {
            continue;
        }
        let (cell_payload, cell_tag) = match find_own_default(function_number, argument_index as u32) {
            Ok(ValueView::IntegerNumber(default_number)) => (default_number as u64, INTEGER_TAG),
            Ok(ValueView::BooleanValue(false)) => (0, FALSE_TAG),
            Ok(ValueView::TextBytes(text_bytes)) => {
                // Safety: as above; nothing lets go of the call's cells,
                // and the string is never counted.
                unsafe { *place_cell = ItemValue::create_default_text(text_bytes).into_cell() };
                continue;
            }
            Ok(_) => (0, NULL_TAG),
            Err(function_failure) => {
                let message_length = write_name_failure(function_failure);
                return append_frame_text(message_length, &mut |frame_writer| {
                    write_call_frame(own_name.as_bytes(), list_views(), frame_writer)
                });
            }
        };
        // Safety: as above.
        unsafe {
            *place_cell = ValueCell {
                cell_payload,
                cell_tag: u64::from(cell_tag),
            };
        }
    }
    // Safety: as above, and the cells have values now.
    unsafe {
        refuse_extra_names(
            (own_name, place_cells, argument_count),
            (left_values, rest_count),
            find_rest_failure(function_number, argument_count as u32),
            &|argument_name| find_own_place(function_number, argument_name),
        )
    }
}

/// [`check_required_arguments`] of a function of the program's table, or
/// names left that a function of an extension doesn't take.
///
/// # Safety
/// As it; the call has a cell with a value for each name.
unsafe fn check_table_call(
    function_table: *const u8,
    function_number: i64,
    (place_cells, argument_count): (*mut ValueCell, usize),
    (left_values, rest_count): (&LeftValues, usize),
) -> u64 {
    // Safety: as this function's contract.
    unsafe {
        match find_function_record(function_table, function_number) {
            // Its piece says what else is wrong with the call.
            Some(function_record) if function_record.is_extension() => {
                let function_name = core::str::from_utf8_unchecked(function_record.function_name);
                refuse_extra_names(
                    (function_name, place_cells, argument_count),
                    (left_values, rest_count),
                    FunctionFailure::ExtraNames(function_name),
                    &|argument_name| find_parameter_place(function_table, function_number, argument_name),
                )
            }
            _ => check_required_arguments(function_table, function_number, place_cells, argument_count as u64),
        }
    }
}

/// PHP's error (`rest_failure`) when a call of a function that takes
/// `...$values` gives `rest_count` of them names: the length of its message, 0 for none.
///
/// # Safety
/// The function's values are in the `argument_count` cells at
/// `place_cells`; the call has a cell with a value for each name.
#[cold]
#[inline(never)]
unsafe fn refuse_extra_names(
    (function_name, place_cells, argument_count): (&'static str, *mut ValueCell, usize),
    (left_values, rest_count): (&LeftValues, usize),
    rest_failure: FunctionFailure<'static>,
    find_place: &dyn Fn(&[u8]) -> Option<ParameterPlace>,
) -> u64 {
    if rest_count == 0 {
        return 0;
    }
    // Safety: the caller gives that many cells; one left out is shown as
    // null.
    let list_views = || (0..argument_count).map(|cell_index| unsafe { view_cell(place_cells.add(cell_index)) });
    let list_rest_names = || {
        left_values.list_name_indexes().filter(|&name_index| {
            let argument_name = left_values.name_list.find_name(name_index);
            !matches!(
                find_place(argument_name),
                Some(ParameterPlace::KnownParameter(_))
            )
        })
    };
    let message_length = write_name_failure(rest_failure);
    append_frame_text(message_length, &mut |frame_writer| {
        write_named_frame(
            function_name.as_bytes(),
            // Safety: the call has a cell with a value for each name.
            list_views().chain(
                list_rest_names()
                    .map(|name_index| unsafe { view_cell(left_values.named_cells.add(name_index)) }),
            ),
            argument_count,
            |shown_index| {
                list_rest_names()
                    .nth(shown_index)
                    .map_or(b"", |name_index| left_values.name_list.find_name(name_index))
            },
            frame_writer,
        )
    })
}

/// PHP's error when a parameter of the script's function
/// `function_number` with no default value has no value in the
/// `argument_count` cells at `argument_cells`, and one after it has: the
/// length of its message;
/// 0 when each has one.
///
/// # Safety
/// The table is the program's; a cell with no value is a parameter left
/// out.
pub(crate) unsafe fn check_required_arguments(
    function_table: *const u8,
    function_number: i64,
    argument_cells: *const ValueCell,
    argument_count: u64,
) -> u64 {
    // Most calls leave nothing out.
    if (0..argument_count as usize)
        // Safety: the call has as many cells.
        .all(|argument_index| read_tag(unsafe { argument_cells.add(argument_index) }) != UNSET_TAG)
    {
        return 0;
    }
    // Safety: as this function's contract.
    let Some(function_record) = (unsafe { find_function_record(function_table, function_number) })
    else {
        return 0;
    };
    // A call that only has too few is made: the function stops it, after
    // the types of the values it has.
    let checked_count = u64::from(function_record.required_count).min(argument_count);
    let has_values = (0..checked_count as usize)
            // Safety: the call has as many cells.
            .all(|argument_index| read_tag(unsafe { argument_cells.add(argument_index) }) != UNSET_TAG);
    if has_values {
        return 0;
    }
    // Safety: as this function's contract.
    unsafe { nphp_write_few_arguments(function_table, function_number, argument_cells, argument_count) }
}

/// Writes the message of a call by name that gives no value to a
/// parameter with no default value, PHP's ArgumentCountError
/// ([`FEW_ARGUMENTS_KIND`]): the values are the `argument_count` cells
/// at `argument_cells`. Gives its length.
///
/// # Safety
/// The table is the program's and has the function; the cells have
/// values, or none for a parameter left out.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_write_few_arguments(
    function_table: *const u8,
    function_number: i64,
    argument_cells: *const ValueCell,
    argument_count: u64,
) -> u64 {
    // Safety: as this function's contract.
    let Some(function_record) = (unsafe { find_function_record(function_table, function_number) })
    else {
        return 0;
    };
    let missing_index = (0..argument_count as usize)
        // Safety: the call has that many cells.
        .find(|&argument_index| read_tag(unsafe { argument_cells.add(argument_index) }) == UNSET_TAG);
    let (declared_line, parameter_name) = function_record
        .list_parameters()
        .nth(missing_index.unwrap_or(argument_count as usize))
        .unwrap_or((function_record.declared_line, b""));
    let declared_record = create_place_record(function_record.site_part, declared_line);
    write_stop(FEW_ARGUMENTS_KIND, |message_writer| {
        if let Some(missing_index) = missing_index {
            write_missing_argument(
                function_record.function_name,
                missing_index as u32 + 1,
                parameter_name,
                message_writer,
            )?;
        } else {
            let count_words = CallFailure::find_few_failure(
                function_record.required_count,
                function_record.parameter_count,
            )
            .find_count_words();
            message_writer.write_str("Too few arguments to function ")?;
            write_lossy_path(function_record.function_name, message_writer)?;
            write!(message_writer, "(), {argument_count} passed in ")?;
            message_writer.write_bytes(&[STOP_PLACE_MARK])?;
            write!(message_writer, "{count_words}{} expected", function_record.required_count)?;
        }
        message_writer.write_bytes(&[0])?;
        let argument_views = (0..argument_count as usize)
            // Safety: the call has that many cells; one left out is shown
            // as null.
            .map(|argument_index| unsafe { view_cell(argument_cells.add(argument_index)) });
        write_call_frame(function_record.function_name, argument_views, message_writer)?;
        message_writer.write_bytes(&[0])?;
        message_writer.write_bytes(&(declared_record as u64).to_le_bytes())
    })
}

/// A record of a place, as nphp writes one in the constant data
/// (`runtime/stop_reports.rs`): the line, the length of the file's part
/// below the site's root, 8 bytes for no copied call, the part's address;
/// here the part follows. It stays: the script ends with it. Null when there is no memory for it, which
/// says the place the script stops at.
fn create_place_record(site_part: &[u8], line_number: u32) -> *const u8 {
    const PART_OFFSET: usize = PLACE_PATH_OFFSET + 8;
    let place_block = allocate_uncounted((PART_OFFSET + site_part.len()) as u64);
    if place_block.is_null() {
        return core::ptr::null();
    }
    // Safety: the block gives this many bytes after its head, which is on 8
    // bytes.
    unsafe {
        let record_start = crate::text_heap::find_text_bytes(place_block) as *mut u8;
        (record_start as *mut u32).write_unaligned(line_number);
        (record_start.add(4) as *mut u32).write_unaligned(site_part.len() as u32);
        (record_start.add(8) as *mut u64).write_unaligned(0);
        let part_start = record_start.add(PART_OFFSET);
        (record_start.add(PLACE_PATH_OFFSET) as *mut u64).write_unaligned(part_start as u64);
        core::ptr::copy_nonoverlapping(site_part.as_ptr(), part_start, site_part.len());
        record_start
    }
}

/// Adds to the message of a failed call the one of `call_user_func` that
/// made it, when it gives values by name: PHP shows both. The frame of the
/// failed call then starts and ends with [`USER_CALL_MARK`]. Gives the new
/// length.
///
/// # Safety
/// `named_state` holds the call, as [`nphp_place_arguments`] left it; the
/// message is the one at MESSAGE_ADDRESS, or its length is 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_mark_user_call(named_state: *const NamedState, message_length: u64) -> u64 {
    // Safety: as this function's contract.
    let named_state = unsafe { &*named_state };
    if message_length == 0 || named_state.user_cells == 0 {
        return message_length;
    }
    // Safety: a message has its address there, and its kind first.
    let message_bytes = unsafe {
        core::slice::from_raw_parts(*(MESSAGE_ADDRESS as *const u64) as *const u8, message_length as usize)
    };
    if message_bytes[0] == BEGUN_REPORT_KIND {
        // Safety: as this function's contract.
        return unsafe { mark_begun_report(named_state, message_bytes) };
    }
    // Of too few values, the place's address ends the message.
    let tail_length = if message_bytes[0] == FEW_ARGUMENTS_KIND { 9 } else { 0 };
    let Some(head_length) = message_bytes.len().checked_sub(tail_length) else {
        return message_length;
    };
    let (head_bytes, tail_bytes) = message_bytes.split_at(head_length);
    let Some(frame_offset) = head_bytes.iter().rposition(|&message_byte| message_byte == 0) else {
        return message_length;
    };
    let (text_bytes, frame_bytes) = (&head_bytes[1..=frame_offset], &head_bytes[frame_offset + 1..]);
    if frame_bytes.is_empty() || frame_bytes.starts_with(b"call_user_func(") {
        return message_length;
    }
    // The old message is copied first: the new one may be written over it.
    let copied_block = allocate_uncounted(message_length);
    if copied_block.is_null() {
        return message_length;
    }
    // Safety: the block gives as many bytes as the message has.
    unsafe {
        let copy_start = crate::text_heap::find_text_bytes(copied_block) as *mut u8;
        core::ptr::copy_nonoverlapping(message_bytes.as_ptr(), copy_start, message_bytes.len());
        let find_copy = |part_bytes: &[u8]| {
            let part_offset = part_bytes.as_ptr() as usize - message_bytes.as_ptr() as usize;
            core::slice::from_raw_parts(copy_start.add(part_offset) as *const u8, part_bytes.len())
        };
        let (text_bytes, frame_bytes, tail_bytes) =
            (find_copy(text_bytes), find_copy(frame_bytes), find_copy(tail_bytes));
        let (text_head, text_tail) = if *copy_start == FEW_ARGUMENTS_KIND {
            split_place_words(text_bytes)
        } else {
            (text_bytes, &[][..])
        };
        let marked_length = write_stop(*copy_start, |message_writer| {
            message_writer.write_bytes(text_head)?;
            message_writer.write_bytes(text_tail)?;
            let (marked_frames, frame_bytes) = split_marked_frames(frame_bytes);
            message_writer.write_bytes(marked_frames)?;
            message_writer.write_bytes(&[USER_CALL_MARK])?;
            message_writer.write_bytes(frame_bytes)?;
            message_writer.write_bytes(&[USER_CALL_MARK])?;
            write_user_call(named_state, message_writer)?;
            message_writer.write_bytes(tail_bytes)
        });
        release_uncounted(copied_block);
        marked_length
    }
}

/// The text of an error of too few values, without the place of the call:
/// PHP gives none for a call it makes itself.
fn split_place_words(text_bytes: &[u8]) -> (&[u8], &[u8]) {
    const PLACE_WORDS: [u8; 5] = [b' ', b'i', b'n', b' ', STOP_PLACE_MARK];
    match text_bytes
        .windows(PLACE_WORDS.len())
        .position(|text_window| text_window == PLACE_WORDS)
    {
        Some(place_offset) => (
            &text_bytes[..place_offset],
            &text_bytes[place_offset + PLACE_WORDS.len()..],
        ),
        None => (text_bytes, &[]),
    }
}

/// As [`nphp_mark_user_call`], for a report the piece for `eval` began
/// (`message_bytes`: its kind, its address and its length): the last
/// frame, the one whose place the compiled code would give, is of the
/// function `call_user_func` called.
///
/// # Safety
/// As [`nphp_mark_user_call`]'s.
unsafe fn mark_begun_report(named_state: &NamedState, message_bytes: &[u8]) -> u64 {
    let message_length = message_bytes.len() as u64;
    let Some((address_bytes, length_bytes)) = message_bytes[1..].split_first_chunk::<8>() else {
        return message_length;
    };
    let Some(length_bytes) = length_bytes.first_chunk::<8>() else {
        return message_length;
    };
    // Safety: the piece for `eval` leaked these bytes for the report.
    let report_bytes = unsafe {
        core::slice::from_raw_parts(
            u64::from_le_bytes(*address_bytes) as *const u8,
            u64::from_le_bytes(*length_bytes) as usize,
        )
    };
    let Some(frame_offset) = report_bytes.iter().rposition(|&report_byte| report_byte == 0) else {
        return message_length;
    };
    let Some(frame_bytes) = report_bytes[frame_offset + 1..].strip_prefix(&[PLACE_FRAME_MARK]) else {
        return message_length;
    };
    let (report_head, report_tail) = split_place_words(&report_bytes[..=frame_offset]);
    let marked_length = write_message(|message_writer| {
        message_writer.write_bytes(report_head)?;
        message_writer.write_bytes(report_tail)?;
        message_writer.write_str("[internal function]: ")?;
        message_writer.write_bytes(frame_bytes)?;
        message_writer.write_bytes(&[0, PLACE_FRAME_MARK])?;
        // Safety: the state keeps a call of `call_user_func`.
        unsafe { write_user_call(named_state, message_writer) }
    });
    // It stays: the script ends with it.
    let report_block = allocate_uncounted(marked_length);
    if report_block.is_null() {
        return message_length;
    }
    // Safety: the message is where its address says, and the block has as
    // many bytes.
    let report_start = unsafe {
        let report_start = crate::text_heap::find_text_bytes(report_block) as *mut u8;
        let marked_bytes = *(MESSAGE_ADDRESS as *const u64) as *const u8;
        core::ptr::copy_nonoverlapping(marked_bytes, report_start, marked_length as usize);
        report_start
    };
    write_stop(BEGUN_REPORT_KIND, |message_writer| {
        message_writer.write_bytes(&(report_start as u64).to_le_bytes())?;
        message_writer.write_bytes(&marked_length.to_le_bytes())
    })
}

/// Lets go of what a call whose last values have names took, once it is
/// over.
///
/// # Safety
/// `named_state` is one [`nphp_place_arguments`] left, not let go of yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_release_places(named_state: *const NamedState) {
    // Safety: the block is the state's own; its cells are the caller's
    // values, which the caller keeps.
    unsafe { release_uncounted((*named_state).place_block as *mut TextBlock) };
}
