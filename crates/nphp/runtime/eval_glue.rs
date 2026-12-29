//! `eval` in a compiled program: part of the runtime's piece for `eval`
//! (`eval_runtime.rs`), which carries nphp's reader and interpreter.
//!
//! The code `eval` runs is read and run by the interpreter, as in
//! interpreter mode, with the compiled program as its host:
//! - the variables of the scope that runs `eval` are copied in by their
//!   names (the scope's name table, and the variables it made by name),
//!   and get the values the code leaves;
//! - the constants are the program's own (its cell for constants);
//! - a function of the script is called through the compiled code's
//!   entrance for calls by name, and what the code prints goes through
//!   the program's output routine;
//! - a function code from `eval` declares can be called by the compiled
//!   code: the piece for names asks this piece for it
//!   ([`EVAL_FIND_ADDRESS`], [`EVAL_CALL_ADDRESS`]).
//!
//! An error that has its place already (in the code from `eval`) is
//! reported here; another one gives its message to the compiled code,
//! which adds the place of the `eval` or of the call.

use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::fmt::Write;

use crate::closure_blocks::ClosureView;
use crate::closure_calls::{FoundSharing, SHARING_QUESTION};
use crate::shared_arguments::write_sharing_bytes;
use crate::value_rules::{find_closure_address, number_closure};
use crate::array_blocks::{ArrayFailure, ArrayValue};
use crate::array_items::ItemValue;
use crate::reference_blocks::{ReferenceValue, SpreadSharing};
use crate::error_handlers::{HandlerEntry, create_handler_state, find_handler_state};
use crate::function_names::{
    find_function_record, find_table_function, find_table_place, visit_table_functions,
};
use crate::included_files::{
    EvalListRoutine, FILE_LIST_KIND, count_included_file, list_carried_files, visit_program_files,
};
use crate::named_arguments::check_required_arguments;
use crate::scope_rules::add_listed_text;
use crate::native_layout::{
    ARRAY_TAG, CLOSURE_TAG, DATA_ADDRESS, EVAL_CALL_ADDRESS, EVAL_CLOSURE_ADDRESS, EVAL_FIND_ADDRESS, EVAL_GUARD_ADDRESS, EVAL_LINKS_ADDRESS, EVAL_LIST_ADDRESS, EVAL_PARAMETER_ADDRESS, EVAL_PLACE_ADDRESS, EVAL_SPOT_ADDRESS, EVAL_STATE_ADDRESS, FALSE_TAG, FLOAT_TAG, GLOBAL_USE_ADDRESS, INTEGER_TAG, LINKS_GLOBALS_USE, MAKES_REFERENCES_USE, NULL_TAG, REACHES_GLOBALS_USE, REFERENCE_TAG, RETURN_CELL_ADDRESS, TEXT_TAG, UNSET_TAG,
};
use crate::number_cells::{NumberPair, call_number};
use crate::array_cells::call_with_cells;
use crate::array_functions::ArrayCall;
use crate::number_functions::NumberCall;
use crate::php_messages::{ReportHead, ThrownClass, shorten_first_frame, write_fatal_report, write_lossy_path};
use crate::random_source::{measure_range, pick_seeded};
use crate::scope_names::{ScopeNames, sort_by_order};
use crate::script_error::ScriptError;
use crate::script_program::IncludeKind;
use crate::script_interpreter::{
    CodeSource, ErrorHandler, HandlerValue, EvalHost, EvalPlace, FatalReport, InstructionFailure,
    MadePairs, NamedPairs, NamedValues, QuickValues, SlotPlace, copy_path_text,
    RunStop, ShutdownCall,
    FewArguments, SharedWorld, ThrownError, TraceFrame, call_eval_function, find_eval_parameter,
    describe_function_failure, find_quick_value, read_given_arguments, run_eval_in, run_quick_function, GivenArgument, QuickAnswer,
};
use crate::call_places::{EvalGuard, KEPT_REPORT_LENGTH, read_place};
use crate::native_layout::{CALL_RULE_ADDRESS, MESSAGE_ADDRESS};
use crate::value_types::CallRule;
use crate::script_value::{ScriptValue, TextValue};
use crate::text_heap::{self, TextBlock};
use crate::value_cells::{
    BEGUN_REPORT_KIND, FATAL_KIND, FEW_ARGUMENTS_KIND, OWN_LIMIT_KIND, PLACE_FRAME_MARK, STOP_PLACE_MARK, ValueCell, find_heap_state, read_begun_report, split_place_words,
    keep_message, take_pending_messages,
    read_tag, release_value, view_cell, write_exit_call, write_failure, write_message, find_held_cell,
};
use crate::value_rules::{
    check_special_name, EVAL_FUNCTION_BASE, FunctionFailure, MAX_CONSTANTS, OWN_FUNCTION_ITEMS, OperationFailure,
    ValueView,
};
use crate::variable_names::{
    StoreFailure, find_store_slot, find_stored_cell, find_table_slot, list_table_variables,
    find_global_scope, make_stored_cell, visit_ordered_cells, visit_scope_variables,
};

/// What the compiled code gives this piece (at [`EVAL_LINKS_ADDRESS`])
/// before each `eval`.
#[repr(C)]
struct ProgramLinks {
    /// The table of the script's functions, and their switches.
    function_table: *const u8,
    switch_base: *const u8,
    /// The program's cell for its constants.
    constant_cell: *mut ValueCell,
    /// Prints bytes.
    write_output: unsafe extern "C" fn(*const u8, u64),
    /// Reports a whole message (what was printed, the message, exit 255).
    report_failure: unsafe extern "C" fn(*const u8, u64) -> !,
    /// Calls the script's function of this number with these values;
    /// what it gives is in the program's return cell. Gives 0, or the
    /// length of the message (at MESSAGE_ADDRESS) of why the function
    /// could not start (too few values, calls too deep, no memory), or
    /// [`KEPT_REPORT_LENGTH`] when an error in it ends the script.
    call_function: unsafe extern "C" fn(i64, *const ValueCell, u64, *mut EvalGuard) -> u64,
    /// The paths of the files the program carries, below the site's root
    /// ([`crate::site_places`]): how many,
    /// 4 unused bytes, then for each where its bytes are from the table's
    /// start and their length; the bytes follow. Each file has a byte at
    /// `include_marks` (by its place in the table), 1 once it ran.
    include_table: *const u8,
    include_marks: *mut u8,
}

/// Where an `eval` is, as nphp writes it in the constant data: the line,
/// the lengths of the file's name and path, 4 unused bytes, then the
/// name's bytes and the path's.
#[repr(C)]
pub struct EvalSite {
    line_number: u32,
    name_length: u32,
    path_length: u32,
    site_padding: u32,
}

/// This piece's state, made by the first `eval` and kept in a block of
/// the program's heap (its address at [`EVAL_STATE_ADDRESS`]).
struct EvalState {
    shared_world: Rc<RefCell<SharedWorld>>,
    /// [`EvalState::find_sharing_address`] of each function code from
    /// `eval` declared that the compiled code asked about, by its number.
    sharing_addresses: RefCell<Vec<Option<usize>>>,
    /// The variables of a scope that has none, for calls.
    empty_slots: Rc<[u32]>,
    /// The error handlers taken away while they run, the latest last.
    taken_handler_items: RefCell<Vec<HandlerEntry>>,
    /// How many interpreters this piece started, for their seeds.
    seed_count: Cell<u64>,
    /// How many variables keep the values of `static` ones.
    static_count: Cell<u64>,
    /// The `eval` (or include with a worked-out path) the compiled code
    /// runs now, and its kind, for [`report_memory_failure`]; null when
    /// none.
    running_site: Cell<*const EvalSite>,
    running_kind: Cell<u64>,
    /// The names of each name table's variables, by the table's address:
    /// a table is a part of the program, which never changes.
    table_name_items: RefCell<Vec<(*const u8, Rc<ScopeNames>, Rc<[u32]>)>>,
    /// The file's name and path of each site, by its address.
    site_text_items: RefCell<Vec<(*const EvalSite, Rc<str>, Rc<str>)>>,
    /// The parts of the report of an error in a compiled function the code
    /// called ([`keep_report_part`]), until the call takes them.
    kept_report_items: RefCell<[Vec<u8>; 3]>,
    /// For [`EvalState::find_called_function`].
    last_called: RefCell<Option<CalledFunction>>,
}

/// The compiled program, as the code from `eval` sees it.
struct CompiledHost {
    /// The frame of the scope that runs `eval`, and its variables' slots
    /// by the slots the code sees them in; null and none for a call.
    frame_base: *mut ValueCell,
    slot_items: Rc<[u32]>,
    /// The table of the scope's names; null for a call.
    name_table: *const u8,
    /// The hidden cell of the variables the scope made by name; null for
    /// a call.
    store_cell: *mut ValueCell,
}

impl CompiledHost {
    /// Calls the program's function of this name with the values of these
    /// cells, which are let go of.
    fn call_with_values(
        &mut self,
        lower_name: &[u8],
        argument_cells: &mut [ValueCell],
        call_rule: CallRule,
    ) -> Result<ScriptValue, InstructionFailure> {
        // The interpreter calls only a function `find_host_function`
        // found, and a function of the script, once on, stays on.
        let (function_number, is_extension) = find_eval_state().find_called_function(lower_name);
        // Whose rules the function's types follow; the calls inside keep
        // theirs there.
        let rule_field = CALL_RULE_ADDRESS as *mut u64;
        // Safety: the field is in the program's memory, which this one
        // thread reads and writes.
        let saved_rule = unsafe { rule_field.replace(call_rule as u64) };
        let noted_place = find_eval_state().shared_world.borrow_mut().noted_call_place.take();
        let spot_record = noted_place.map(|(call_path, call_line)| create_spot_record(&call_path, call_line));
        let spot_field = EVAL_SPOT_ADDRESS as *mut u64;
        // Safety: as above; the record stays until the call is over.
        let saved_spot = unsafe {
            spot_field.replace(spot_record.as_ref().map_or(0, |record_words| record_words.as_ptr() as u64))
        };
        let mut eval_guard = EvalGuard {
            stack_pointer: 0,
            keep_routine: keep_report_part,
        };
        let guard_field = EVAL_GUARD_ADDRESS as *mut *mut EvalGuard;
        // Safety: as above; it stays until the call is over.
        let saved_guard = unsafe { guard_field.replace(&raw mut eval_guard) };
        // Safety: the compiled code gave its entrance for calls by name
        // in the links; the number is one of the script's functions, and
        // the cells live until after the call (no borrow of this piece's
        // state is held, so the function may run `eval` again).
        let message_length = unsafe {
            match check_required_arguments(
                find_links().function_table,
                function_number,
                argument_cells.as_ptr(),
                argument_cells.len() as u64,
            ) {
                0 => (find_links().call_function)(
                    function_number,
                    argument_cells.as_ptr(),
                    argument_cells.len() as u64,
                    &raw mut eval_guard,
                ),
                message_length => message_length,
            }
        };
        // Safety: as above.
        unsafe {
            *rule_field = saved_rule;
            *spot_field = saved_spot;
            *guard_field = saved_guard;
        }
        drop(spot_record);
        release_cells(argument_cells);
        if message_length != 0 {
            let call_failure = read_call_failure(message_length, (is_extension, call_rule));
            return Err(if is_extension && message_length != KEPT_REPORT_LENGTH {
                InstructionFailure::WarnedFirst(Box::new((self.take_host_messages(), call_failure)))
            } else {
                call_failure
            });
        }
        let return_cell = RETURN_CELL_ADDRESS as *mut ValueCell;
        // Safety: the return cell is the program's; an unset one reads as
        // null.
        let given_value = unsafe { read_variable_value(return_cell) };
        // Safety: as above; its value is let go of once, then it is unset.
        unsafe {
            release_value(return_cell);
            (*return_cell).cell_tag = u64::from(UNSET_TAG);
        }
        given_value
    }

    fn create_bare() -> CompiledHost {
        CompiledHost {
            frame_base: core::ptr::null_mut(),
            slot_items: Rc::clone(&find_eval_state().empty_slots),
            name_table: core::ptr::null(),
            store_cell: core::ptr::null_mut(),
        }
    }

    /// The program as a scope sees it: the one whose first slot is
    /// `frame_base` and whose names are in `name_table`.
    ///
    /// # Safety
    /// The frame is one that runs now, and the table is its own.
    unsafe fn create_scope(
        frame_base: *mut ValueCell,
        name_table: *const u8,
        slot_items: Rc<[u32]>,
    ) -> CompiledHost {
        CompiledHost {
            frame_base,
            slot_items,
            name_table,
            // Safety: the hidden cell's slot is one nphp wrote in the
            // scope's table, inside the frame at `frame_base`.
            store_cell: unsafe { frame_base.add(find_store_slot(name_table) as usize) },
        }
    }

    /// The cell of a variable of the scope, by the slot the code sees it
    /// in.
    fn find_slot_cell(&self, slot_index: u32) -> *mut ValueCell {
        // Safety: the slot is one of the scope's table, inside its frame.
        unsafe { self.frame_base.add(self.slot_items[slot_index as usize] as usize) }
    }

    /// The scope's variable of this name; null when it has none.
    fn find_variable(&self, variable_name: &[u8]) -> *mut ValueCell {
        // Safety: the slot is one of the scope's table, inside its frame;
        // the hidden cell is unset or points at the scope's hash table.
        unsafe {
            match find_table_slot(variable_name, self.name_table) {
                Some(variable_slot) => self.frame_base.add(variable_slot as usize),
                None => find_stored_cell(self.store_cell, variable_name)
                    .unwrap_or(core::ptr::null_mut()),
            }
        }
    }

    /// The scope's variable of this name gets a value, or loses the one it
    /// has ([`ScriptValue::NoValue`]); it is made when there is none.
    fn write_variable(
        &self,
        variable_name: &[u8],
        new_value: &ScriptValue,
    ) -> Result<(), InstructionFailure> {
        let variable_cell = match find_table_slot(variable_name, self.name_table) {
            // Safety: the slot is one of the scope's table, inside its
            // frame.
            Some(variable_slot) => unsafe { self.frame_base.add(variable_slot as usize) },
            None => {
                // Safety: the hidden cell is unset or points at the scope's
                // hash table.
                match unsafe {
                    make_stored_cell(
                        self.store_cell,
                        variable_name,
                        crate::value_rules::MAX_NAMED_VARIABLES,
                    )
                } {
                    Ok(stored_cell) => stored_cell,
                    Err(StoreFailure::TooManyNames) => {
                        let mut error_message = String::new();
                        let _ = crate::value_rules::NameFailure::TooManyNames
                            .write_message(&mut error_message);
                        return Err(InstructionFailure::DescribedFailure(error_message));
                    }
                    Err(StoreFailure::NoMemory) => {
                        return Err(InstructionFailure::OperationFailed(
                            crate::script_memory::find_text_failure(),
                        ));
                    }
                }
            }
        };
        // Safety: a cell of the frame or of its table, found just now:
        // nothing ran since that could move the table.
        unsafe { write_left_value(variable_cell, new_value) }
    }

    /// Those the code left in the variables it found by name, then those
    /// it made.
    fn write_left_names(
        &self,
        left_values: Option<&NamedValues>,
        made_values: &[(Rc<[u8]>, ScriptValue)],
    ) -> Result<(), InstructionFailure> {
        for (variable_name, left_value) in left_values.into_iter().flatten() {
            self.write_variable(variable_name, left_value)?;
        }
        for (variable_name, made_value) in made_values {
            self.write_variable(variable_name, made_value)?;
        }
        Ok(())
    }

    /// The cells of the scope's variables in `shared_slots`, or of all of
    /// them, each with the slot the code sees it in. A call's host has
    /// none.
    fn visit_scope_cells(
        &self,
        shared_slots: Option<&[u32]>,
        mut visit_cell: impl FnMut(usize, *mut ValueCell) -> Result<(), InstructionFailure>,
    ) -> Result<(), InstructionFailure> {
        let mut visit_slot = |slot_index: usize, variable_slot: u32| {
            // Safety: the slot is one nphp wrote in the scope's name table,
            // a cell of the frame at `frame_base`, which runs the code now.
            visit_cell(slot_index, unsafe { self.frame_base.add(variable_slot as usize) })
        };
        match shared_slots {
            None => {
                for (slot_index, &variable_slot) in self.slot_items.iter().enumerate() {
                    visit_slot(slot_index, variable_slot)?;
                }
            }
            Some(shared_slots) => {
                for &slot_index in shared_slots {
                    if let Some(&variable_slot) = self.slot_items.get(slot_index as usize) {
                        visit_slot(slot_index as usize, variable_slot)?;
                    }
                }
            }
        }
        Ok(())
    }
}

/// The files that were included: the program's marks for those it
/// carries, then the others' canonical paths.
#[derive(Default)]
pub(crate) struct IncludedStore {
    /// Each with the number of the file among those included.
    other_paths: crate::script_program::NameMap<String, u32>,
}

impl IncludedStore {
    /// Notes that a file is included; whether it was already.
    pub(crate) fn mark_included(&mut self, canonical_path: &str) -> bool {
        match find_include_mark(canonical_path) {
            Some(include_mark) => {
                // Safety: the mark is a byte of the program's memory.
                let was_included = unsafe { *include_mark } != 0;
                if !was_included {
                    // Safety: as above.
                    unsafe { *include_mark = u64::from(count_included_file()) };
                }
                was_included
            }
            None => {
                // Most are there already, with no memory to take for them.
                let was_included = self.other_paths.contains_key(canonical_path);
                if !was_included {
                    self.other_paths
                        .insert(canonical_path.into(), count_included_file());
                }
                was_included
            }
        }
    }

    pub(crate) fn is_included(&self, canonical_path: &str) -> bool {
        match find_include_mark(canonical_path) {
            // Safety: the mark is a byte of the program's memory.
            Some(include_mark) => (unsafe { *include_mark }) != 0,
            None => self.other_paths.contains_key(canonical_path),
        }
    }

    /// How many files were included.
    pub(crate) fn count_paths(&self) -> usize {
        // Safety: the field is in the program's memory, always mapped.
        (unsafe { *(crate::native_layout::INCLUDE_COUNT_ADDRESS as *const u64) }) as usize
    }

    /// The files, in the order they were first included, the script first.
    pub(crate) fn list_paths(&self) -> Vec<Box<[u8]>> {
        let mut path_items: Vec<(u32, Box<[u8]>)> = self
            .other_paths
            .iter()
            .map(|(other_path, &path_order)| (path_order, other_path.as_bytes().into()))
            .collect();
        visit_program_files(|path_order, path_part| {
            path_items.push((path_order, create_site_path(path_part).into_bytes().into()));
        });
        sort_by_order(&mut path_items, |(path_order, _)| u64::from(*path_order));
        path_items
            .into_iter()
            .map(|(_, canonical_path)| canonical_path)
            .collect()
    }
}

/// The program's mark for a file it carries; `None` for another file.
fn find_include_mark(canonical_path: &str) -> Option<*mut u64> {
    list_carried_files()
        .find(|&(path_part, _)| is_site_path(path_part, canonical_path))
        .map(|(_, include_mark)| include_mark)
}

/// The constants of a compiled program, in its cell for constants.
pub(crate) struct ConstantStore {
    constant_cell: *mut ValueCell,
}

impl ConstantStore {
    pub(crate) fn find_value(&self, name_bytes: &[u8]) -> Option<ScriptValue> {
        // Safety: the program's cell for constants is unset or points at
        // a hash table (only this piece and `constant_names.rs` write it).
        let stored_cell = unsafe { find_stored_cell(self.constant_cell, name_bytes) }?;
        // Safety: a stored cell is a cell of that table, kept until the
        // program ends; an unset one reads as null.
        unsafe { read_cell_value(stored_cell) }.ok()
    }

    /// A new constant: too many stop the script.
    pub(crate) fn add_value(
        &mut self,
        name_bytes: &[u8],
        constant_value: ScriptValue,
    ) -> Result<(), InstructionFailure> {
        // Safety: the program's cell for constants is unset or points at
        // a hash table.
        let stored_cell = match unsafe {
            make_stored_cell(self.constant_cell, name_bytes, MAX_CONSTANTS)
        } {
            Ok(stored_cell) => stored_cell,
            Err(StoreFailure::TooManyNames) => {
                return Err(describe_function_failure(FunctionFailure::TooManyConstants));
            }
            Err(StoreFailure::NoMemory) => {
                return Err(InstructionFailure::OperationFailed(crate::script_memory::find_text_failure()));
            }
        };
        // Safety: the stored cell was just found or made in the table.
        unsafe { write_cell_value(stored_cell, &constant_value) }
    }

    /// Shows `visit_constant` each constant, in the order they were made.
    pub(crate) fn visit_constants(
        &self,
        visit_constant: &mut dyn FnMut(&[u8], ScriptValue) -> Result<(), ArrayFailure>,
    ) -> Result<(), ArrayFailure> {
        let mut visit_result = Ok(());
        // Safety: the program's cell for constants is unset or points at a
        // hash table; every constant has a value.
        let is_listed = unsafe {
            visit_ordered_cells(self.constant_cell, |constant_name, constant_cell| {
                if visit_result.is_ok() {
                    visit_result = match read_cell_value(constant_cell) {
                        Ok(constant_value) => visit_constant(constant_name, constant_value),
                        Err(_) => Err(ArrayFailure::MemoryShortage),
                    };
                }
            })
        };
        if is_listed { visit_result } else { Err(ArrayFailure::MemoryShortage) }
    }
}

/// The program's host as the scope of the script itself; `None` in a
/// program that finds none of its variables by name.
fn find_global_host() -> Option<CompiledHost> {
    let (frame_base, name_table) = find_global_scope()?;
    let (_, slot_items) = find_table_names(find_eval_state(), name_table);
    // Safety: the script's own frame lives as long as the program.
    Some(unsafe { CompiledHost::create_scope(frame_base, name_table, slot_items) })
}

impl EvalHost for CompiledHost {
    fn take_scope_slots(
        &mut self,
        shared_slots: Option<&[u32]>,
        slot_cells: &mut [ScriptValue],
    ) -> Result<(), InstructionFailure> {
        self.visit_scope_cells(shared_slots, |slot_index, variable_cell| {
            slot_cells[slot_index] = if read_tag(variable_cell) == UNSET_TAG {
                ScriptValue::NoValue
            } else {
                // Safety: the cell has a value (its tag is not unset).
                unsafe { take_cell_value(variable_cell)? }
            };
            Ok(())
        })
    }

    fn give_scope_slots(
        &mut self,
        shared_slots: Option<&[u32]>,
        slot_cells: &mut [ScriptValue],
    ) -> Result<(), InstructionFailure> {
        self.visit_scope_cells(shared_slots, |slot_index, variable_cell| {
            // Safety: the cell is one of the frame, which lives while the
            // code runs.
            unsafe { write_left_value(variable_cell, &slot_cells[slot_index]) }
        })
    }

    fn find_scope_number(&mut self, slot_index: u32) -> SlotPlace {
        // Safety: a cell of the frame, which runs the code now.
        unsafe { find_cell_number(self.find_slot_cell(slot_index)) }
    }

    fn read_scope_value(
        &mut self,
        slot_index: u32,
        is_shared: bool,
    ) -> Result<ScriptValue, InstructionFailure> {
        let variable_cell = self.find_slot_cell(slot_index);
        if read_tag(variable_cell) == UNSET_TAG {
            return Ok(ScriptValue::NoValue);
        }
        // Safety: as above, and the variable has a value.
        unsafe {
            if is_shared {
                return share_cell_value(variable_cell);
            }
            read_cell_value(find_held_cell(variable_cell))
        }
    }

    fn write_scope_value(
        &mut self,
        slot_index: u32,
        new_value: ScriptValue,
    ) -> Result<(), InstructionFailure> {
        // Safety: as above.
        unsafe { write_cell_value(find_held_cell(self.find_slot_cell(slot_index)), &new_value) }
    }

    fn has_references(&mut self, _variable_count: usize) -> bool {
        // Safety: a cell of the frame, which runs the code now.
        let is_shared = |variable_slot: &u32| unsafe {
            read_tag(self.frame_base.add(*variable_slot as usize)) == REFERENCE_TAG
        };
        if self.slot_items.iter().any(is_shared) {
            return true;
        }
        let mut is_found = false;
        if !self.store_cell.is_null() {
            // Safety: the hidden cell is unset or points at the scope's
            // hash table.
            unsafe {
                visit_ordered_cells(self.store_cell, |_, variable_cell| {
                    is_found |= read_tag(variable_cell) == REFERENCE_TAG;
                });
            }
        }
        is_found
    }

    fn share_global_value(&mut self, variable_name: &[u8]) -> Result<ScriptValue, InstructionFailure> {
        let Some(global_host) = find_global_host() else {
            return Ok(ScriptValue::NullValue);
        };
        let mut variable_cell = global_host.find_variable(variable_name);
        if variable_cell.is_null() || read_tag(variable_cell) == UNSET_TAG {
            global_host.write_variable(variable_name, &ScriptValue::NullValue)?;
            variable_cell = global_host.find_variable(variable_name);
        }
        // Safety: the variable's cell, which has a value.
        unsafe { share_cell_value(variable_cell) }
    }

    fn take_named_values(&mut self) -> Result<NamedValues, InstructionFailure> {
        let mut named_values = NamedValues::default();
        if self.store_cell.is_null() {
            return Ok(named_values);
        }
        let mut read_result = Ok(());
        // Safety: the hidden cell is unset or points at the scope's hash
        // table; reading the values only allocates, which leaves the table
        // where it is, and each visited cell has its tag checked first.
        unsafe {
            let is_listed = visit_ordered_cells(self.store_cell, |variable_name, variable_cell| {
                if read_tag(variable_cell) == UNSET_TAG || read_result.is_err() {
                    return;
                }
                read_result = take_named_cell(variable_name, variable_cell).map(|variable_value| {
                    named_values.insert(variable_name.into(), variable_value);
                });
            });
            if !is_listed {
                return Err(InstructionFailure::OperationFailed(
                    crate::script_memory::find_text_failure(),
                ));
            }
        }
        read_result.map(|()| named_values)
    }

    fn take_named_value(
        &mut self,
        variable_name: &[u8],
    ) -> Result<Option<ScriptValue>, InstructionFailure> {
        if self.store_cell.is_null() {
            return Ok(None);
        }
        // Safety: as above; the cell found has its tag checked before it is
        // read.
        unsafe {
            match find_stored_cell(self.store_cell, variable_name) {
                Some(variable_cell) if read_tag(variable_cell) != UNSET_TAG => {
                    take_named_cell(variable_name, variable_cell).map(Some)
                }
                _ => Ok(None),
            }
        }
    }

    fn write_host_output(&mut self, output_bytes: &[u8]) -> Result<(), RunStop> {
        // Safety: the compiled code gave its output routine in the links,
        // and the bytes are a live slice; the routine stops the program
        // itself when writing fails.
        unsafe { (find_links().write_output)(output_bytes.as_ptr(), output_bytes.len() as u64) };
        Ok(())
    }

    fn is_script_running(&self) -> bool {
        find_global_scope().is_some_and(|(frame_base, _)| frame_base == self.frame_base)
    }

    fn give_script_names(
        &mut self,
        left_values: Option<NamedValues>,
        made_values: MadePairs,
    ) -> Result<(), InstructionFailure> {
        self.write_left_names(left_values.as_ref(), &made_values)
    }

    fn read_global_value(
        &mut self,
        variable_name: &[u8],
        is_taken: bool,
    ) -> Result<Option<ScriptValue>, InstructionFailure> {
        let variable_cell = match find_global_host() {
            Some(global_host) => global_host.find_variable(variable_name),
            None => return Ok(None),
        };
        if variable_cell.is_null() || read_tag(variable_cell) == UNSET_TAG {
            return Ok(None);
        }
        // Safety: a variable's cell, with a value; one whose array is taken
        // has `[]` left.
        unsafe {
            if is_taken && read_tag(variable_cell) == ARRAY_TAG {
                let taken_value = take_cell_value(variable_cell)?;
                write_cell_value(
                    variable_cell,
                    &ScriptValue::ArrayItems(ArrayValue::create_empty()),
                )?;
                return Ok(Some(taken_value));
            }
            read_cell_value(variable_cell).map(Some)
        }
    }

    fn write_global_value(
        &mut self,
        variable_name: &[u8],
        new_value: ScriptValue,
    ) -> Result<(), InstructionFailure> {
        let is_unset = matches!(new_value, ScriptValue::NoValue);
        check_special_name(variable_name, !is_unset)
            .map_err(crate::script_interpreter::describe_name_failure)?;
        let Some(global_host) = find_global_host() else {
            return Ok(());
        };
        let variable_cell = global_host.find_variable(variable_name);
        if variable_cell.is_null() && is_unset {
            return Ok(());
        }
        if !variable_cell.is_null()
            && read_tag(variable_cell) == REFERENCE_TAG
            && !is_unset
            && !new_value.is_reference()
        {
            // Safety: the variable's cell, whose reference has a value.
            return unsafe { write_cell_value(find_held_cell(variable_cell), &new_value) };
        }
        global_host.write_variable(variable_name, &new_value)
    }

    fn list_global_values(
        &mut self,
    ) -> Result<NamedPairs, InstructionFailure> {
        let mut global_items = Vec::new();
        let Some((frame_base, name_table)) = find_global_scope() else {
            return Ok(global_items);
        };
        let mut read_result = Ok(());
        // Safety: the script's own frame and its table; each cell shown has
        // a value.
        let is_listed = unsafe {
            visit_scope_variables(frame_base, name_table, |variable_name, variable_cell| {
                if read_result.is_ok() {
                    read_result = read_variable_value(variable_cell).map(|variable_value| {
                        global_items.push((variable_name.into(), variable_value));
                    });
                }
            })
        };
        read_result?;
        if !is_listed {
            return Err(InstructionFailure::OperationFailed(
                crate::script_memory::find_text_failure(),
            ));
        }
        Ok(global_items)
    }

    fn list_host_functions(&mut self, add_name: &mut dyn FnMut(&[u8])) {
        let program_links = find_links();
        // Safety: the table and the switches are the program's.
        unsafe {
            visit_table_functions(
                program_links.function_table,
                program_links.switch_base,
                add_name,
            );
        }
    }

    fn find_host_function(&mut self, lower_name: &[u8]) -> bool {
        find_script_function(lower_name).is_some()
    }

    fn find_host_parameter(&mut self, lower_name: &[u8], parameter_name: &[u8]) -> Option<usize> {
        let function_number = find_script_function(lower_name)?;
        // Safety: the table is the program's, and the number was found in
        // it.
        let function_record =
            unsafe { find_function_record(find_links().function_table, function_number)? };
        function_record
            .list_parameters()
            .position(|(_, declared_name)| declared_name == parameter_name)
    }

    fn find_rest_function(&mut self, lower_name: &[u8]) -> Option<&'static str> {
        let function_number = find_script_function(lower_name)?;
        // Safety: the table is the program's, the number was found in it,
        // and nphp wrote the name of a function of its own.
        unsafe {
            find_function_record(find_links().function_table, function_number)
                .filter(|function_record| function_record.takes_rest())
                .map(|function_record| core::str::from_utf8_unchecked(function_record.function_name))
        }
    }

    fn find_host_place(&mut self, lower_name: &[u8]) -> Option<(String, u32)> {
        let function_number = find_script_function(lower_name)?;
        // Safety: the table is the program's, and the number was found in
        // it.
        let (part_bytes, declared_line) =
            unsafe { find_table_place(find_links().function_table, function_number)? };
        Some((create_site_path(part_bytes), declared_line))
    }

    fn describe_host_function(&mut self, lower_name: &[u8]) -> Option<Box<[u8]>> {
        let function_number = find_script_function(lower_name)?;
        // Safety: the table is the program's, and the number was found in
        // it.
        let function_record =
            unsafe { find_function_record(find_links().function_table, function_number)? };
        let gives_reference = function_record.gives_reference;
        if function_record.is_extension()
            || !(gives_reference
                || function_record.shares_rest
                || function_record.list_shared_parameters().any(|(_, _, is_shared)| is_shared))
        {
            return None;
        }
        let mut parameter_items = function_record
            .list_shared_parameters()
            .map(|(_, parameter_name, is_shared)| (parameter_name, is_shared));
        let mut sharing_bytes = write_sharing_bytes(
            function_record.function_name,
            &mut parameter_items,
            (function_record.shares_rest, SpreadSharing::ELEMENT_WAY),
        )?;
        SpreadSharing::mark_result(&mut sharing_bytes, gives_reference);
        Some(sharing_bytes.into())
    }

    fn call_host_function(
        &mut self,
        lower_name: &[u8],
        argument_values: Vec<ScriptValue>,
        call_rule: CallRule,
    ) -> Result<ScriptValue, InstructionFailure> {
        // Most calls have few values, which need no list of their own.
        let mut few_cells: [ValueCell; FEW_ARGUMENTS] = core::array::from_fn(|_| create_unset_cell());
        let mut many_cells = Vec::new();
        let argument_cells = match few_cells.get_mut(..argument_values.len()) {
            Some(argument_cells) => argument_cells,
            None => {
                many_cells.resize_with(argument_values.len(), create_unset_cell);
                &mut many_cells[..]
            }
        };
        for (argument_cell, argument_value) in argument_cells.iter_mut().zip(&argument_values) {
            // A parameter left out before one given by name.
            if matches!(argument_value, ScriptValue::NoValue) {
                continue;
            }
            // Safety: a local cell with no value.
            if let Err(instruction_failure) = unsafe { write_left_value(argument_cell, argument_value) } {
                release_cells(argument_cells);
                return Err(instruction_failure);
            }
        }
        drop(argument_values);
        self.call_with_values(lower_name, argument_cells, call_rule)
    }

    fn call_host_values(
        &mut self,
        lower_name: &[u8],
        given_items: &[GivenArgument<'_>],
        call_rule: CallRule,
    ) -> Option<Result<ScriptValue, InstructionFailure>> {
        let mut few_cells: [ValueCell; FEW_ARGUMENTS] = core::array::from_fn(|_| create_unset_cell());
        let Some(argument_cells) = few_cells.get_mut(..given_items.len()) else {
            let argument_values = read_given_arguments(self, given_items)?;
            return Some(self.call_host_function(lower_name, argument_values, call_rule));
        };
        for (argument_cell, given_item) in argument_cells.iter_mut().zip(given_items) {
            // Safety: a local cell with no value, and a variable's.
            let is_written = unsafe {
                match *given_item {
                    GivenArgument::WholeNumber(whole_number) => {
                        *argument_cell = ValueCell {
                            cell_payload: whole_number as u64,
                            cell_tag: u64::from(INTEGER_TAG),
                        };
                        true
                    }
                    GivenArgument::WrittenValue(written_value) => {
                        write_cell_value(argument_cell, written_value).is_ok()
                    }
                    GivenArgument::ScopeVariable { slot_index, is_shared } => {
                        let variable_cell = self.find_slot_cell(slot_index);
                        if read_tag(variable_cell) == UNSET_TAG {
                            false
                        } else if is_shared {
                            // The variable is a reference from here on.
                            match read_tag(variable_cell) == REFERENCE_TAG || share_cell_value(variable_cell).is_ok() {
                                true => {
                                    crate::value_cells::copy_cell(argument_cell, variable_cell);
                                    true
                                }
                                false => false,
                            }
                        } else {
                            crate::value_cells::copy_cell(argument_cell, find_held_cell(variable_cell));
                            true
                        }
                    }
                }
            };
            if !is_written {
                release_cells(argument_cells);
                return None;
            }
        }
        Some(self.call_with_values(lower_name, argument_cells, call_rule))
    }

    fn take_host_messages(&mut self) -> Vec<(i64, String)> {
        let mut message_items = Vec::new();
        take_pending_messages(|error_level, message_bytes| {
            message_items.push((error_level, read_text(message_bytes)));
        });
        message_items
    }
}

/// Whether the program's function of this name (in lower case) is one of
/// an extension.
pub fn is_extension_function(lower_name: &[u8]) -> bool {
    // Safety: the table is the program's, and the number was found in it.
    find_script_function(lower_name)
        .and_then(|function_number| unsafe {
            find_function_record(find_links().function_table, function_number)
        })
        .is_some_and(|function_record| function_record.is_extension())
}

/// The record of a place in code from `eval`, as nphp writes one for the
/// program's own (`runtime/stop_reports.rs`): the line, the length of the
/// path, 8 bytes for no copied call, where the path is. The path comes
/// after them.
fn create_spot_record(call_path: &str, call_line: u32) -> Vec<u64> {
    const PATH_WORD: usize = crate::native_layout::PLACE_PATH_OFFSET / 8;
    let mut record_words = Vec::with_capacity(PATH_WORD + 1 + call_path.len().div_ceil(8));
    record_words.push(u64::from(call_line) | (call_path.len() as u64) << 32);
    record_words.push(0);
    record_words.push(0);
    for path_part in call_path.as_bytes().chunks(8) {
        let mut word_bytes = [0; 8];
        word_bytes[..path_part.len()].copy_from_slice(path_part);
        record_words.push(u64::from_le_bytes(word_bytes));
    }
    // The words stay where they are, whoever holds the list.
    record_words[PATH_WORD] = record_words[PATH_WORD + 1..].as_ptr() as u64;
    record_words
}

#[cold]
#[inline(never)]
fn read_text(text_bytes: &[u8]) -> String {
    String::from_utf8_lossy(text_bytes).into_owned()
}

/// Keeps the next bytes of a part of the report of an error in a compiled
/// function the code called ([`EvalGuard::keep_routine`]).
///
/// # Safety
/// `part_bytes` are `part_length` bytes.
unsafe extern "C" fn keep_report_part(report_part: u64, part_bytes: *const u8, part_length: u64) {
    // Safety: as this function's contract.
    let part_bytes = unsafe { core::slice::from_raw_parts(part_bytes, part_length as usize) };
    let mut kept_report_items = find_eval_state().kept_report_items.borrow_mut();
    if let Some(kept_bytes) = kept_report_items.get_mut(report_part as usize) {
        kept_bytes.extend_from_slice(part_bytes);
    }
}

/// The report compiled code wrote, in its parts ([`ReportPart`]), as it
/// travels out of the interpreters.
fn read_written_report(
    head_bytes: Vec<u8>,
    frame_bytes: &[u8],
    tail_bytes: Vec<u8>,
    has_place_mark: bool,
) -> InstructionFailure {
    let mut frame_items: Vec<TraceFrame> = Vec::new();
    // Each frame is after a 0 byte.
    for frame_text in frame_bytes.split(|&frame_byte| frame_byte == 0).skip(1) {
        let frame_text = frame_text.strip_suffix(b"\n").unwrap_or(frame_text);
        match (frame_text.strip_prefix(&[PLACE_FRAME_MARK]), frame_items.last_mut()) {
            (Some(call_text), _) => frame_items.push(TraceFrame {
                call_place: None,
                call_text: read_text(call_text),
            }),
            (None, Some(TraceFrame { call_place: Some(_), call_text })) => {
                call_text.push('\0');
                call_text.push_str(&String::from_utf8_lossy(frame_text));
            }
            (None, _) => frame_items.push(TraceFrame {
                call_place: Some((String::new(), PLACED_FRAMES_LINE)),
                call_text: read_text(frame_text),
            }),
        }
    }
    InstructionFailure::RunStopped(RunStop::PhpFatal(Box::new(FatalReport::create_written(
        (head_bytes, tail_bytes),
        frame_items,
        has_place_mark,
    ))))
}

/// With no path, the line that says that a [`TraceFrame`]'s text has frames
/// with their places.
const PLACED_FRAMES_LINE: u32 = 1;

/// The failure of a call of one of the program's functions, or of a
/// function of an extension (`is_extension`): the message it left at
/// [`MESSAGE_ADDRESS`] (`runtime/stop_reports.rs` reads one the same way),
/// or the report of the error that ended it, for the code from `eval` that
/// called it.
#[cold]
fn read_call_failure(
    message_length: u64,
    (is_extension, call_rule): (bool, CallRule),
) -> InstructionFailure {
    if message_length == KEPT_REPORT_LENGTH {
        let [head_bytes, frame_bytes, tail_bytes] = find_eval_state().kept_report_items.take();
        // Only the messages of these two errors name the call's place, and
        // none of the script's own texts is in them.
        let has_place_mark = head_bytes.contains(&STOP_PLACE_MARK)
            && [&b"Uncaught TypeError: "[..], b"Uncaught ArgumentCountError: "]
                .iter()
                .any(|error_start| head_bytes.starts_with(error_start));
        return read_written_report(head_bytes, &frame_bytes, tail_bytes, has_place_mark);
    }
    // Safety: the address of the message just written, that many bytes.
    let message_bytes = unsafe {
        core::slice::from_raw_parts(
            *(MESSAGE_ADDRESS as *const u64) as *const u8,
            message_length as usize,
        )
    };
    let (&stop_kind, mut message_rest) =
        message_bytes.split_first().unwrap_or((&OWN_LIMIT_KIND, &[]));
    if stop_kind == OWN_LIMIT_KIND {
        return InstructionFailure::DescribedFailure(read_text(message_rest));
    }
    // A function of code from `eval` that the extension's function called:
    // the report has that call's frame too.
    // Safety: the bytes of a report stay.
    if stop_kind == BEGUN_REPORT_KIND
        && let Some((report_bytes, head_number)) = unsafe { read_begun_report(message_rest) }
        && let Some((head_bytes, head_rest)) =
            report_bytes.split_at_checked((head_number >> 1) as usize)
    {
        let tail_rest = head_rest.get(1..).unwrap_or_default();
        let tail_length = tail_rest
            .iter()
            .position(|&tail_byte| tail_byte == 0)
            .unwrap_or(tail_rest.len());
        let (tail_bytes, frame_bytes) = tail_rest.split_at(tail_length);
        return read_written_report(
            head_bytes.to_vec(),
            frame_bytes,
            tail_bytes.to_vec(),
            head_number & 1 != 0,
        );
    }
    let mut error_place = None;
    if stop_kind == FEW_ARGUMENTS_KIND
        && let Some((head_bytes, &address_bytes)) = message_rest.split_last_chunk::<8>()
        && let Some(head_bytes) = head_bytes.strip_suffix(&[0])
    {
        message_rest = head_bytes;
        let place_record = u64::from_le_bytes(address_bytes) as *const u8;
        // Safety: the record of the function's declaration, or null.
        let (declared_line, site_part, _) = unsafe { read_place(place_record) };
        if !place_record.is_null() {
            error_place = Some((create_site_path(site_part), declared_line));
        }
    }
    let thrown_class = match stop_kind {
        FEW_ARGUMENTS_KIND => Some(ThrownClass::ArgumentCountError),
        FATAL_KIND => None,
        _ => Some(ThrownClass::find_class_of(stop_kind)),
    };
    let (text_bytes, frame_bytes) = match message_rest.iter().rposition(|&text_byte| text_byte == 0) {
        Some(frame_offset) => (&message_rest[..frame_offset], Some(&message_rest[frame_offset + 1..])),
        None => (message_rest, None),
    };
    if stop_kind == FEW_ARGUMENTS_KIND && !is_extension {
        let (head_words, tail_words) = split_place_words(text_bytes);
        let mut error_message = read_text(head_words);
        // A call PHP makes itself has no place.
        if call_rule != CallRule::InternalCall && head_words.len() != text_bytes.len() {
            error_message.push_str(" in ");
            error_message.push(char::from(STOP_PLACE_MARK));
        }
        error_message.push_str(&read_text(tail_words));
        return InstructionFailure::RunStopped(RunStop::PhpFatal(Box::new(
            FatalReport::create_refused(
                ThrownClass::ArgumentCountError,
                error_message,
                error_place.unwrap_or_default(),
                frame_bytes.map(read_text).unwrap_or_default(),
            ),
        )));
    }
    InstructionFailure::ThrownError(Box::new(ThrownError::create_placed(
        thrown_class,
        read_text(text_bytes),
        frame_bytes.map(read_text),
        error_place,
    )))
}

/// `target = eval(code)` (`include_kind` 0), or `target = include path`
/// with a worked-out path (`include_kind` an [`IncludeKind`]'s number,
/// `code_cell` the path), in the scope whose first slot is `frame_base`
/// and whose names are in `name_table`, at `eval_site`. Gives 0, or the
/// length of the message of why it failed (the compiled code adds the
/// place); an error inside the code is reported here.
///
/// # Safety
/// The cells are the scope's, `code_cell` has a value; the table and the
/// site are the program's; the compiled code gave its links.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_run_eval(
    target_cell: *mut ValueCell,
    code_cell: *const ValueCell,
    frame_base: *mut ValueCell,
    name_table: *const u8,
    eval_site: *const EvalSite,
    include_kind: u64,
) -> u64 {
    let eval_state = find_eval_state();
    let _running_site = RunningSite::enter_site(eval_state, eval_site, include_kind);
    let (file_name, file_path, line_number) = find_site_texts(eval_state, eval_site);
    // The scope's variables: by the table's slots (read as the code
    // needs them), then those it made, in the table of a hidden cell.
    let (variable_names, slot_items) = find_table_names(eval_state, name_table);
    let eval_place = EvalPlace {
        file_name: &file_name,
        file_path: &file_path,
        line_number,
        site_number: eval_site.addr(),
    };
    // Safety: the frame runs the `eval`, and the table is its own.
    let mut compiled_host =
        unsafe { CompiledHost::create_scope(frame_base, name_table, slot_items) };
    let include_kind = IncludeKind::find_kind_of(include_kind);
    let mut kept_code = None;
    // The text is read before any of it runs: what runs may change the
    // variable it is in.
    // Safety: the compiled code passes the operand's cell; any tag reads as
    // a value (an unset one as null).
    if include_kind.is_none()
        && let ValueView::TextBytes(code_bytes) = unsafe { view_cell(code_cell) }
    {
        let quick_answer = find_quick_value(
            &mut compiled_host,
            &eval_state.shared_world,
            eval_state.pick_seed(),
            code_bytes,
            &eval_place,
            &variable_names,
        );
        match quick_answer {
            Ok(QuickAnswer::GivenValue(given_value)) => {
                // Safety: the compiled code passes the target's cell of the
                // frame.
                return match unsafe { write_cell_value(target_cell, &given_value) } {
                    Ok(()) => 0,
                    Err(instruction_failure) => handle_failure(instruction_failure),
                };
            }
            Ok(QuickAnswer::KeptCode(kept_program)) => kept_code = Some(kept_program),
            Ok(QuickAnswer::NewCode) => {}
            Err(instruction_failure) => return handle_failure(instruction_failure),
        }
    }
    let path_value;
    let eval_result = run_eval_in(
        &mut compiled_host,
        &eval_state.shared_world,
        eval_state.pick_seed(),
        match (include_kind, kept_code) {
            (Some(include_kind), _) => {
                // Safety: as above.
                path_value = match unsafe { read_cell_value(code_cell) } {
                    Ok(path_value) => path_value,
                    Err(instruction_failure) => return handle_failure(instruction_failure),
                };
                CodeSource::IncludedFile(&path_value, include_kind)
            }
            (None, Some(kept_program)) => CodeSource::KeptCode(kept_program),
            // Safety: as above.
            (None, None) => CodeSource::EvalCode(unsafe { view_cell(code_cell) }),
        },
        &eval_place,
        &variable_names,
    );
    let mut eval_outcome = match eval_result {
        Ok(eval_outcome) => eval_outcome,
        Err(instruction_failure) => return handle_failure(instruction_failure),
    };
    keep_message_items(core::mem::take(&mut eval_outcome.message_items));
    let write_result = (|| {
        compiled_host
            .write_left_names(eval_outcome.left_values.as_ref(), &eval_outcome.made_values)?;
        // Safety: the compiled code passes the target's cell of the frame.
        unsafe { write_cell_value(target_cell, &eval_outcome.eval_value) }
    })();
    match write_result {
        Ok(()) => 0,
        Err(instruction_failure) => handle_failure(instruction_failure),
    }
}

/// As `nphp_call_number`, in a program with this piece whose script calls
/// functions on numbers only by names it works out: this piece has them
/// for the code it runs, so the program doesn't carry the piece for
/// numbers too.
///
/// # Safety
/// `argument_count` cells with values, of the program's memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_eval_number(
    argument_cells: *const ValueCell,
    argument_count: u64,
    function_number: i64,
) -> NumberPair {
    let number_call = NumberCall {
        function_number,
        argument_count: argument_count as u32,
        // `call_number` asks.
        is_strict: false,
    };
    // Safety: as this function's contract.
    unsafe { call_number(number_call, argument_cells) }
}

/// As `nphp_call_array_list` for the functions on arrays, in such a
/// program.
///
/// # Safety
/// `argument_count` cells with values, of the program's memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_eval_array(
    argument_cells: *const ValueCell,
    argument_count: u64,
    function_number: i64,
) -> NumberPair {
    let array_call = ArrayCall {
        function_number,
        argument_count: argument_count as u32,
        // Safety: the field is in the program's memory.
        is_strict: unsafe { *(CALL_RULE_ADDRESS as *const u64) } == CallRule::StrictCode as u64,
    };
    // Safety: a function reads only the values it got.
    unsafe {
        call_with_cells(array_call, &|argument_index| {
            view_cell(argument_cells.add(argument_index as usize))
        })
    }
}

/// As `nphp_pick_seeded`, in such a program: `rand(first_number,
/// second_number)` after code from `eval` gave a seed.
#[unsafe(no_mangle)]
pub extern "C" fn nphp_pick_eval_seeded(first_number: i64, second_number: i64) -> i64 {
    let low_value = first_number.min(second_number);
    let high_value = first_number.max(second_number);
    pick_seeded(low_value, measure_range(low_value, high_value))
}

/// The number of a function code from `eval` declared, by its name (any
/// case), for the compiled code; -1 when there is none.
///
/// # Safety
/// The name's bytes are readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_find_eval_function(name_start: *const u8, name_length: u64) -> i64 {
    let eval_state = find_eval_state();
    // Safety: the piece for names passes the bytes of a name it holds.
    let lower_name =
        unsafe { core::slice::from_raw_parts(name_start, name_length as usize) }.to_ascii_lowercase();
    // Only compiled code asks, which runs while no interpreter holds the
    // shared world (they let go of it before calling the program).
    // The number is the function's place among those `eval` declared.
    eval_state
        .shared_world
        .borrow()
        .find_eval_number(&lower_name)
        .map_or(-1, i64::from)
}

/// Where the function code from `eval` declared of this name (any case)
/// is declared, for the compiled code; nothing is written when there is
/// none.
///
/// # Safety
/// The name's bytes are readable, and `eval_place` is writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_find_eval_place(
    name_start: *const u8,
    name_length: u64,
    eval_place: *mut crate::function_names::EvalPlace,
) {
    // Safety: the piece for names passes the bytes of a name it holds.
    let lower_name =
        unsafe { core::slice::from_raw_parts(name_start, name_length as usize) }.to_ascii_lowercase();
    let declared_place = find_eval_state().shared_world.borrow().find_eval_place(&lower_name);
    if let Some((declared_path, declared_line)) = declared_place {
        // The script stops with it: it is never let go of.
        let path_bytes = declared_path.into_bytes().leak();
        // Safety: the caller's place is writable.
        unsafe {
            *eval_place = crate::function_names::EvalPlace {
                path_start: path_bytes.as_ptr(),
                path_length: path_bytes.len() as u64,
                declared_line: u64::from(declared_line),
            };
        }
    }
}

/// For a closure with a program's mark (`is_naming` 0): the number of its
/// function, as a call by name finds it. For the function code from
/// `eval` declared that has a number (`is_naming` 1): the mark closures
/// of it have; or ([`SHARING_QUESTION`]) the address of where the bytes are
/// that say what it takes and gives by reference, 0 when it does neither.
#[unsafe(no_mangle)]
pub extern "C" fn nphp_settle_eval_closure(given_number: u64, is_naming: u64) -> i64 {
    let eval_state = find_eval_state();
    if is_naming == SHARING_QUESTION {
        return eval_state.find_sharing_address(given_number as usize) as i64;
    }
    if is_naming != 0 {
        let mut shared_world = eval_state.shared_world.borrow_mut();
        let function_name = shared_world.find_eval_name(given_number as usize);
        return i64::from(shared_world.mark_closure_name(&function_name));
    }
    let (closure_name, eval_place) = {
        let shared_world = eval_state.shared_world.borrow();
        let closure_name = shared_world
            .find_closure_name(given_number as u32)
            .expect("a mark is one of the list")
            .to_vec();
        let eval_place = shared_world.find_eval_number(&closure_name);
        (closure_name, eval_place)
    };
    find_handler_number(&closure_name, eval_place).expect("a function that was found stays")
}

/// Calls the function code from `eval` declared that
/// [`nphp_find_eval_function`] gave `eval_number` for, with these
/// values; what it gives goes in `given_cell`, which has none. Gives 0,
/// or the length of a message.
///
/// # Safety
/// The cells have values; `given_cell` is unset.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_eval_function(
    eval_number: u64,
    argument_cells: *const ValueCell,
    argument_count: u64,
    given_cell: *mut ValueCell,
) -> u64 {
    let eval_state = find_eval_state();
    // The compiled code kept it just before its call.
    // Safety: the field is in the program's memory.
    let call_rule = CallRule::find_rule(unsafe { *(CALL_RULE_ADDRESS as *const u64) });
    if call_rule != CallRule::InternalCall
        && let Some(given_value) = run_quick_function(
            &eval_state.shared_world,
            eval_number as u32,
            argument_count as u32,
            &mut CallCells {
                argument_cells,
                argument_count: argument_count as u32,
            },
        )
    {
        // Safety: `given_cell` is the caller's unset cell.
        return match unsafe { write_left_value(given_cell, &given_value) } {
            Ok(()) => 0,
            Err(instruction_failure) => handle_failure(instruction_failure),
        };
    }
    let mut argument_values = Vec::with_capacity(argument_count as usize);
    for argument_index in 0..argument_count as usize {
        // Safety: the caller passes `argument_count` cells.
        let argument_cell = unsafe { argument_cells.add(argument_index) };
        // A parameter left out before one given by name.
        if read_tag(argument_cell) == UNSET_TAG {
            argument_values.push(ScriptValue::NoValue);
            continue;
        }
        // Safety: as above.
        match unsafe { read_variable_value(argument_cell.cast_mut()) } {
            Ok(argument_value) => argument_values.push(argument_value),
            Err(instruction_failure) => return handle_failure(instruction_failure),
        }
    }
    // Such a call gives values, and no step asked for them.
    if call_rule == CallRule::InternalCall && eval_state.find_sharing_address(eval_number as usize) != 0 {
        let refusal_text = String::from(crate::reference_blocks::find_unbuilt_text(true));
        return handle_failure(InstructionFailure::DescribedFailure(refusal_text));
    }
    let call_result = call_eval_function(
        &mut CompiledHost::create_bare(),
        &eval_state.shared_world,
        eval_state.pick_seed(),
        // The compiled code has only numbers [`nphp_find_eval_function`] gave, and
        // the list only grows.
        (eval_number as u32, argument_values),
        call_rule,
    );
    // Safety: `given_cell` is the caller's unset cell.
    match call_result.and_then(|given_value| unsafe { write_left_value(given_cell, &given_value) }) {
        Ok(()) => 0,
        Err(instruction_failure) => handle_failure(instruction_failure),
    }
}

/// The place of the parameter named by `name_length` bytes of the function
/// code from `eval` declared that [`nphp_find_eval_function`] gave
/// `eval_number` for; -1 when it has none.
///
/// # Safety
/// The name is `name_length` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_find_eval_parameter(
    eval_number: u64,
    name_bytes: *const u8,
    name_length: u64,
) -> i64 {
    let eval_state = find_eval_state();
    // Safety: as this function's contract.
    let parameter_name = unsafe { core::slice::from_raw_parts(name_bytes, name_length as usize) };
    let function_name = eval_state.shared_world.borrow().find_eval_name(eval_number as usize);
    find_eval_parameter(
        &eval_state.shared_world,
        &function_name,
        parameter_name,
    )
    .map_or(-1, |parameter_index| parameter_index as i64)
}

/// How many values a call of the program's functions may have to be made
/// with no list of them.
const FEW_ARGUMENTS: usize = 4;

/// The function of the program that code from `eval` called last.
struct CalledFunction {
    lower_name: Box<[u8]>,
    function_number: i64,
    is_extension: bool,
}

impl EvalState {
    /// The number of a function of the program that was found before, by
    /// its name in lower case, and whether it is an extension's. A loop
    /// calls the same one again.
    fn find_called_function(&self, lower_name: &[u8]) -> (i64, bool) {
        let mut last_called = self.last_called.borrow_mut();
        if let Some(called_function) = &*last_called
            && *called_function.lower_name == *lower_name
        {
            return (called_function.function_number, called_function.is_extension);
        }
        let function_number = find_script_function(lower_name).expect("the function was found");
        // Safety: the table is the program's, and the number was found in
        // it.
        let is_extension = unsafe { find_function_record(find_links().function_table, function_number) }
            .is_some_and(|function_record| function_record.is_extension());
        *last_called = Some(CalledFunction {
            lower_name: lower_name.into(),
            function_number,
            is_extension,
        });
        (function_number, is_extension)
    }

    /// For [`nphp_settle_eval_closure`]: worked out once for each function.
    fn find_sharing_address(&self, eval_number: usize) -> usize {
        let mut sharing_addresses = self.sharing_addresses.borrow_mut();
        if sharing_addresses.len() <= eval_number {
            sharing_addresses.resize(eval_number + 1, None);
        }
        *sharing_addresses[eval_number].get_or_insert_with(|| {
            let shared_world = self.shared_world.borrow();
            let sharing_bytes = shared_world.describe_eval_function(&shared_world.find_eval_name(eval_number));
            match sharing_bytes {
                Some(sharing_bytes) => {
                    let sharing_bytes = Box::leak(sharing_bytes);
                    let found_sharing = Box::new(FoundSharing {
                        sharing_length: sharing_bytes.len() as u64,
                        sharing_bytes: sharing_bytes.as_mut_ptr(),
                    });
                    Box::into_raw(found_sharing).addr()
                }
                None => 0,
            }
        })
    }

    /// A seed for a new interpreter's `rand()`: the program's state for
    /// it, mixed with how many came before.
    fn pick_seed(&self) -> u64 {
        let seed_count = self.seed_count.get() + 1;
        self.seed_count.set(seed_count);
        // Safety: the program's data starts with its 8 bytes of state for
        // `rand()`.
        let random_state = unsafe { *(DATA_ADDRESS as *const u64) };
        random_state ^ seed_count.wrapping_mul(0x9E37_79B9_7F4A_7C15)
    }
}

/// The level of errors reported (`error_reporting`), which the
/// program's memory keeps xor `E_ALL`.
pub(crate) fn read_error_level() -> i64 {
    // Safety: the program keeps the level in 8 bytes at this address.
    unsafe { *(crate::native_layout::ERROR_LEVEL_ADDRESS as *const i64) ^ crate::php_messages::E_ALL }
}

pub(crate) fn write_error_level(error_level: i64) {
    // Safety: as above.
    unsafe {
        *(crate::native_layout::ERROR_LEVEL_ADDRESS as *mut i64) = error_level ^ crate::php_messages::E_ALL;
    }
}

/// The handler the compiled program has set (`runtime/error_handlers.rs`),
/// as the interpreter sees it.
pub(crate) fn read_error_handler() -> Option<ErrorHandler> {
    let current_handler = find_handler_state()?.current_handler;
    if !current_handler.is_handler() {
        return None;
    }
    let handler_value = match find_closure_address(current_handler.function_number) {
        // Safety: the handler keeps its closure.
        Some(closure_address) => ScriptValue::ClosureItem(
            unsafe { ClosureView::from_address(closure_address) }.share_closure(),
        ),
        None => ScriptValue::TextString(crate::script_value::TextValue::create_joined(
            current_handler.view_name(),
            b"",
        )?),
    };
    Some(ErrorHandler {
        handler_value: HandlerValue::find_handler(&handler_value)?,
        level_mask: current_handler.level_mask,
        // Found again by its name: no program has this key.
        function_number: 0,
        program_key: 0,
    })
}

/// `set_error_handler` for the program ([`SharedWorld::push_error_handler`]);
/// `eval_place` when code from `eval` declared the handler. `None`
/// when there is no memory to set the old one aside.
pub(crate) fn push_error_handler(
    error_handler: Option<ErrorHandler>,
    eval_place: Option<u32>,
) -> Option<Option<ErrorHandler>> {
    let old_handler = read_error_handler();
    let new_entry = error_handler
        .and_then(|error_handler| {
            let level_mask = error_handler.level_mask;
            let handler_value = error_handler.handler_value.give_value();
            let handler_name = match &handler_value {
                ScriptValue::ClosureItem(closure_value) => {
                    let function_number = number_closure(closure_value.find_view());
                    return Some(HandlerEntry::create_closure(function_number, level_mask));
                }
                ScriptValue::TextString(handler_name) => handler_name.find_bytes(),
                _ => return None,
            };
            let function_number = find_handler_number(handler_name, eval_place)?;
            HandlerEntry::create_entry(function_number, level_mask, handler_name)
        })
        .unwrap_or(HandlerEntry::create_empty());
    let is_pushed = match create_handler_state() {
        Some(handler_state) => handler_state.push_handler(new_entry),
        None => {
            new_entry.release_entry();
            false
        }
    };
    is_pushed.then_some(old_handler)
}

/// Takes the program's handler away while it runs, kept here until
/// [`give_back_handler`].
pub(crate) fn take_error_handler() {
    let taken_handler = find_handler_state()
        .map_or(HandlerEntry::create_empty(), |handler_state| handler_state.take_handler());
    find_eval_state().taken_handler_items.borrow_mut().push(taken_handler);
}

/// After the handler ran: it is set again, unless it set another.
pub(crate) fn give_back_handler() {
    let Some(taken_handler) = find_eval_state().taken_handler_items.borrow_mut().pop() else {
        return;
    };
    match find_handler_state() {
        Some(handler_state) => handler_state.give_back_handler(taken_handler),
        None => taken_handler.release_entry(),
    }
}

/// `restore_error_handler()` for the program.
pub(crate) fn restore_error_handler() {
    if let Some(handler_state) = find_handler_state() {
        handler_state.pop_handler();
    }
}

/// `register_shutdown_function(...)` for the program: false when there
/// is no memory for it.
pub(crate) fn add_shutdown_call(shutdown_call: ShutdownCall, eval_place: Option<u32>) -> bool {
    let function_number = match &shutdown_call.function_value {
        ScriptValue::ClosureItem(closure_value) => {
            Some(number_closure(closure_value.find_view()))
        }
        ScriptValue::TextString(function_name) => {
            find_handler_number(function_name.find_bytes(), eval_place)
        }
        _ => None,
    };
    let Some(function_number) = function_number else {
        return true;
    };
    let mut argument_cells = Vec::with_capacity(shutdown_call.argument_values.len());
    for argument_value in &shutdown_call.argument_values {
        let mut argument_cell = create_unset_cell();
        // Safety: a local cell with no value.
        if unsafe { write_cell_value(&raw mut argument_cell, argument_value) }.is_err() {
            release_cells(&mut argument_cells);
            return false;
        }
        argument_cells.push(argument_cell);
    }
    // Safety: the cells live until after the call, which copies them.
    let is_added = create_handler_state().is_some_and(|handler_state| unsafe {
        handler_state.add_shutdown_call(
            function_number,
            argument_cells.as_ptr(),
            argument_cells.len() as u64,
        )
    });
    release_cells(&mut argument_cells);
    is_added
}

/// The number the program's code calls the function of this name by (as
/// a call by name finds it): the script's own first, then one code from
/// `eval` declared (`eval_place`, its place among them), then nphp's. It doesn't ask
/// [`nphp_find_eval_function`]: the interpreter that asks holds the
/// shared world.
fn find_handler_number(function_name: &[u8], eval_place: Option<u32>) -> Option<i64> {
    let bare_name = function_name.strip_prefix(b"\\").unwrap_or(function_name);
    let lower_name = bare_name.to_ascii_lowercase();
    if let Some(function_number) = find_script_function(&lower_name) {
        return Some(function_number);
    }
    if let Some(eval_place) = eval_place {
        return Some(EVAL_FUNCTION_BASE + i64::from(eval_place));
    }
    OWN_FUNCTION_ITEMS
        .iter()
        .find(|(own_name, _)| own_name.as_bytes() == lower_name.as_slice())
        .map(|&(_, own_number)| own_number)
}

/// The links the compiled code gave.
fn find_links() -> &'static ProgramLinks {
    // Safety: the compiled code writes its links (64 bytes, as
    // `ProgramLinks`) before each `eval`, which runs before anything here
    // asks for them, and they never change after.
    unsafe { &*(EVAL_LINKS_ADDRESS as *const ProgramLinks) }
}

/// Adds what code that arrived has to a list of strings: the names of the
/// functions it declared (`list_kind` 0), or the paths of all the files
/// included ([`FILE_LIST_KIND`]). False when there is no memory for it.
///
/// # Safety
/// `text_list` is a list no one else uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_list_eval_texts(text_list: *mut ArrayValue, list_kind: u64) -> bool {
    let shared_world = find_eval_state().shared_world.borrow();
    let text_items = if list_kind == FILE_LIST_KIND {
        shared_world.list_included_files()
    } else {
        shared_world.list_eval_functions()
    };
    // Safety: the caller's promise.
    let text_list = unsafe { &mut *text_list };
    text_items
        .iter()
        .all(|text_bytes| add_listed_text(text_list, text_bytes).is_ok())
}

/// This piece's state, made the first time; the piece for names can
/// find the functions code from `eval` declares from then on.
/// The number of the next variable that keeps a `static` one's value.
pub fn take_static_number() -> u64 {
    let static_count = &find_eval_state().static_count;
    static_count.replace(static_count.get() + 1)
}

#[inline(always)]
fn find_eval_state() -> &'static EvalState {
    // Safety: the program keeps 8 bytes at this address for the state,
    // null until it is made; the state is never freed.
    match unsafe { (*(EVAL_STATE_ADDRESS as *const *const EvalState)).as_ref() } {
        Some(eval_state) => eval_state,
        None => create_eval_state(),
    }
}

#[cold]
#[inline(never)]
fn create_eval_state() -> &'static EvalState {
    let state_field = EVAL_STATE_ADDRESS as *mut *const EvalState;
    // Safety: as above, and the two routine fields are the program's too.
    unsafe {
        if (*state_field).is_null() {
            let constant_store = ConstantStore {
                constant_cell: find_links().constant_cell,
            };
            let eval_state = Box::new(EvalState {
                shared_world: Rc::new(RefCell::new(SharedWorld::create_world(
                    constant_store,
                    IncludedStore::default(),
                    [REACHES_GLOBALS_USE, LINKS_GLOBALS_USE, MAKES_REFERENCES_USE]
                        .map(|use_bit| *(GLOBAL_USE_ADDRESS as *const u64) & use_bit != 0),
                ))),
                empty_slots: Rc::from([]),
                sharing_addresses: RefCell::new(Vec::new()),
                taken_handler_items: RefCell::new(Vec::new()),
                seed_count: Cell::new(0),
                static_count: Cell::new(0),
                running_site: Cell::new(core::ptr::null()),
                running_kind: Cell::new(0),
                table_name_items: RefCell::new(Vec::new()),
                site_text_items: RefCell::new(Vec::new()),
                kept_report_items: RefCell::new([const { Vec::new() }; 3]),
            last_called: RefCell::new(None),
            });
            *state_field = Box::into_raw(eval_state);
            *(EVAL_FIND_ADDRESS as *mut u64) = nphp_find_eval_function as crate::function_names::EvalFindRoutine as usize as u64;
            *(EVAL_PARAMETER_ADDRESS as *mut u64) = nphp_find_eval_parameter as crate::named_arguments::EvalParameterRoutine as usize as u64;
            *(EVAL_CALL_ADDRESS as *mut u64) = nphp_call_eval_function as crate::function_names::EvalCallRoutine as usize as u64;
            *(EVAL_LIST_ADDRESS as *mut u64) = nphp_list_eval_texts as EvalListRoutine as usize as u64;
            *(EVAL_CLOSURE_ADDRESS as *mut u64) = nphp_settle_eval_closure as crate::closure_calls::EvalClosureRoutine as usize as u64;
            *(EVAL_PLACE_ADDRESS as *mut u64) = nphp_find_eval_place as crate::function_names::EvalPlaceRoutine as usize as u64;
        }
        &**state_field
    }
}

/// The number of the script's function of this name, when it can be
/// called now.
fn find_script_function(lower_name: &[u8]) -> Option<i64> {
    // One a closure of the script calls.
    if let Some(function_number) = crate::script_interpreter::read_number_name(lower_name) {
        return Some(function_number);
    }
    let program_links = find_links();
    // Safety: the table and the switches are the program's.
    unsafe {
        find_table_function(lower_name, program_links.function_table, program_links.switch_base)
    }
}

/// The names of the variables of `name_table`, and their slots in the
/// frame; read once.
fn find_table_names(eval_state: &EvalState, name_table: *const u8) -> (Rc<ScopeNames>, Rc<[u32]>) {
    let mut table_name_items = eval_state.table_name_items.borrow_mut();
    if let Some((_, variable_names, slot_items)) = table_name_items
        .iter()
        .find(|(kept_table, _, _)| *kept_table == name_table)
    {
        return (Rc::clone(variable_names), Rc::clone(slot_items));
    }
    // In the order of the slots, the order the scope's code names them.
    let mut table_variables: Vec<(&[u8], u32)> = list_table_variables(name_table).collect();
    sort_by_order(&mut table_variables, |&(_, variable_slot)| u64::from(variable_slot));
    let mut variable_names = ScopeNames::default();
    for (variable_name, _) in &table_variables {
        variable_names.add_name(&String::from_utf8_lossy(variable_name));
    }
    let variable_names = Rc::new(variable_names);
    let slot_items: Rc<[u32]> = table_variables
        .iter()
        .map(|&(_, variable_slot)| variable_slot)
        .collect();
    table_name_items.push((name_table, Rc::clone(&variable_names), Rc::clone(&slot_items)));
    (variable_names, slot_items)
}

/// The file's name and path, and the line, of `eval_site`; the texts are
/// worked out once (the site's root doesn't change while it runs).
fn find_site_texts(eval_state: &EvalState, eval_site: *const EvalSite) -> (Rc<str>, Rc<str>, u32) {
    // Safety: the site is one nphp wrote in the constant data.
    let line_number = unsafe { (*eval_site).line_number };
    let mut site_text_items = eval_state.site_text_items.borrow_mut();
    if let Some((_, file_name, file_path)) = site_text_items
        .iter()
        .find(|(kept_site, _, _)| *kept_site == eval_site)
    {
        return (Rc::clone(file_name), Rc::clone(file_path), line_number);
    }
    // Safety: as above.
    let (file_name, file_path, _) = unsafe { read_eval_site(eval_site) };
    let (file_name, file_path): (Rc<str>, Rc<str>) = (file_name.into(), file_path.into());
    site_text_items.push((eval_site, Rc::clone(&file_name), Rc::clone(&file_path)));
    (file_name, file_path, line_number)
}

/// Whether `full_path` is what [`create_site_path`] gives for `path_part`.
fn is_site_path(path_part: &[u8], full_path: &str) -> bool {
    let mut left_bytes = Some(full_path.as_bytes());
    crate::site_places::visit_site_path(path_part, |path_piece| {
        left_bytes = left_bytes.and_then(|path_bytes| path_bytes.strip_prefix(path_piece));
    });
    left_bytes.is_some_and(<[u8]>::is_empty)
}

/// The full path of a compiled file's part below the site's root, in the
/// place the program runs in.
fn create_site_path(path_part: &[u8]) -> String {
    let mut path_bytes = Vec::new();
    crate::site_places::visit_site_path(path_part, |path_piece| {
        path_bytes.extend_from_slice(path_piece)
    });
    copy_path_text(&path_bytes)
}

/// The file's name and path, and the line, of an `eval`.
///
/// # Safety
/// `eval_site` is one nphp wrote.
unsafe fn read_eval_site(eval_site: *const EvalSite) -> (String, String, u32) {
    // Safety: nphp writes the name's and the path's bytes right after the
    // site, as long as the lengths it gives.
    unsafe {
        let name_start = eval_site.add(1) as *const u8;
        let name_length = (*eval_site).name_length as usize;
        let name_bytes = core::slice::from_raw_parts(name_start, name_length);
        let path_bytes =
            core::slice::from_raw_parts(name_start.add(name_length), (*eval_site).path_length as usize);
        (
            String::from_utf8_lossy(name_bytes).into_owned(),
            create_site_path(path_bytes),
            (*eval_site).line_number,
        )
    }
}

/// Notes, in this piece's state, the site [`nphp_run_eval`] runs, and
/// gives back the one before when it ends (code from `eval` can call a
/// compiled function that runs `eval` again).
struct RunningSite {
    eval_state: &'static EvalState,
    previous_site: *const EvalSite,
    previous_kind: u64,
}

impl RunningSite {
    fn enter_site(eval_state: &'static EvalState, eval_site: *const EvalSite, include_kind: u64) -> RunningSite {
        RunningSite {
            eval_state,
            previous_site: eval_state.running_site.replace(eval_site),
            previous_kind: eval_state.running_kind.replace(include_kind),
        }
    }
}

impl Drop for RunningSite {
    fn drop(&mut self) {
        self.eval_state.running_site.set(self.previous_site);
        self.eval_state.running_kind.set(self.previous_kind);
    }
}

/// A message of at most [`MESSAGE_CAPACITY`] bytes, written with no heap:
/// what does not fit is left out.
struct FixedMessage {
    message_bytes: [u8; MESSAGE_CAPACITY],
    message_length: usize,
}

const MESSAGE_CAPACITY: usize = 1024;

impl core::fmt::Write for FixedMessage {
    fn write_str(&mut self, added_text: &str) -> core::fmt::Result {
        let copied_length = added_text.len().min(MESSAGE_CAPACITY - self.message_length);
        self.message_bytes[self.message_length..self.message_length + copied_length]
            .copy_from_slice(&added_text.as_bytes()[..copied_length]);
        self.message_length += copied_length;
        Ok(())
    }
}

/// The heap can't give the reader or the interpreter the memory they
/// need (code of tens of MiB): stops the program as a script error does,
/// with what was printed, and a message that names where the `eval` or
/// the include is. Uses no heap.
pub fn report_memory_failure() -> ! {
    let mut fixed_message = FixedMessage {
        message_bytes: [0; MESSAGE_CAPACITY],
        message_length: 0,
    };
    // The state, if the first `eval` could make it; nothing is made here.
    // Safety: the program keeps 8 bytes for the state's address, null
    // until the first `eval` made it.
    let state_address = unsafe { *(EVAL_STATE_ADDRESS as *const *const EvalState) };
    // Safety: a state that was made is never freed; only its cells are
    // read.
    let (running_site, running_kind) = match unsafe { state_address.as_ref() } {
        Some(eval_state) => (eval_state.running_site.get(), eval_state.running_kind.get()),
        None => (core::ptr::null(), 0),
    };
    let code_words = match IncludeKind::find_kind_of(running_kind) {
        Some(_) => "the included file",
        None => "the code of eval()",
    };
    let _ = write!(fixed_message, "nphp: error: not enough memory to run {code_words}");
    if !running_site.is_null() {
        // Safety: the running site is one nphp wrote, its name's bytes
        // right after it.
        let (name_bytes, line_number) = unsafe {
            let name_start = running_site.add(1) as *const u8;
            (
                core::slice::from_raw_parts(name_start, (*running_site).name_length as usize),
                (*running_site).line_number,
            )
        };
        let _ = fixed_message.write_str(" in ");
        for name_piece in name_bytes.utf8_chunks() {
            let _ = fixed_message.write_str(name_piece.valid());
            if !name_piece.invalid().is_empty() {
                let _ = fixed_message.write_str("\u{fffd}");
            }
        }
        let _ = write!(fixed_message, " on line {line_number}");
    }
    let _ = fixed_message.write_str("\n");
    let message_length = fixed_message.message_length;
    // Safety: the compiled code gives its links before each `eval`, the
    // only way into this piece; the routine prints the bytes and ends the
    // program.
    unsafe { (find_links().report_failure)(fixed_message.message_bytes.as_ptr(), message_length as u64) }
}

/// A failure: reported here when it is one of nphp's own with its
/// place; otherwise its message is written for the compiled code, which
/// adds the place and the frames of the compiled calls
/// (`runtime/stop_reports.rs`).
fn handle_failure(instruction_failure: InstructionFailure) -> u64 {
    match instruction_failure {
        InstructionFailure::RunStopped(RunStop::ScriptFailure(script_error)) => {
            report_error(&script_error)
        }
        // Never reached: the interpreters here print to a buffer, then
        // through `write_host_output`, which never fails.
        InstructionFailure::RunStopped(RunStop::OutputFailure(_)) => {
            unreachable!("the program's output routine stops it when writing fails")
        }
        InstructionFailure::RunStopped(RunStop::PhpFatal(fatal_report)) => {
            write_begun_report(fatal_report)
        }
        // What it prints is printed already, or is a text no one lets go
        // of any more.
        InstructionFailure::RunStopped(RunStop::ScriptExited(exit_status)) => {
            write_exit_call(exit_status, &[])
        }
        InstructionFailure::ExitCalled(exit_call) => {
            let (exit_status, exit_text) = *exit_call;
            write_exit_call(exit_status, exit_text.leak())
        }
        InstructionFailure::RunStopped(RunStop::FatalShown) => write_message(|message_writer| {
            message_writer.write_char(char::from(FATAL_KIND))
        }),
        InstructionFailure::OperationFailed(operation_failure) => write_failure(operation_failure),
        InstructionFailure::ThrownError(thrown_error) => {
            let (thrown_class, error_message, call_frame) = thrown_error.split_parts();
            write_message(|message_writer| {
                message_writer.write_char(char::from(match thrown_class {
                    Some(thrown_class) => thrown_class as u8,
                    None => FATAL_KIND,
                }))?;
                message_writer.write_str(&error_message)?;
                if let Some(call_frame) = call_frame {
                    message_writer.write_char('\0')?;
                    message_writer.write_str(&call_frame)?;
                }
                Ok(())
            })
        }
        // A function code from `eval` declared, called by the compiled
        // code with too few values: the call is the compiled code's
        // place.
        InstructionFailure::TooFewArguments(few_arguments) => {
            // The place is the compiled code's: a mark stands for it.
            let error_message = few_arguments.create_marked_message(char::from(STOP_PLACE_MARK));
            let FewArguments {
                declared_place,
                call_frame,
                ..
            } = *few_arguments;
            let mut fatal_report = Box::new(FatalReport::create_static(
                error_message,
                declared_place.unwrap_or_default(),
            ));
            fatal_report.thrown_class = Some(ThrownClass::ArgumentCountError);
            fatal_report.has_place_mark = true;
            fatal_report.frame_items.push(TraceFrame {
                call_place: None,
                call_text: call_frame,
            });
            write_begun_report(fatal_report)
        }
        InstructionFailure::WarnedFirst(warned_failure) => {
            let (message_items, inner_failure) = *warned_failure;
            keep_message_items(message_items);
            handle_failure(inner_failure)
        }
        InstructionFailure::DescribedFailure(error_message) => write_message(|message_writer| {
            message_writer.write_char(char::from(OWN_LIMIT_KIND))?;
            message_writer.write_str(&error_message)
        }),
        // One the cases above leave out: none is known. Its name is not
        // printed, which would bring the code that prints every failure
        // and everything inside one into each program with `eval`.
        _ => write_message(|message_writer| {
            message_writer.write_char(char::from(OWN_LIMIT_KIND))?;
            message_writer.write_str("a failure of the code that arrived, of a kind with no message")
        }),
    }
}

/// PHP's warnings for the code's place in the compiled code, which
/// prints them with it.
fn keep_message_items(message_items: Vec<(i64, String)>) {
    for (error_level, error_message) in message_items {
        keep_message(error_level, |message_writer| message_writer.write_str(&error_message));
    }
}

/// The report the interpreter began, for the compiled code to end with
/// its frames: [`BEGUN_REPORT_KIND`], then the address and the length of
/// its bytes, which stay (the program ends), and twice the length of the
/// report's head, one more when the head has [`STOP_PLACE_MARK`]. The bytes
/// are the head (without what each output starts a fatal error with), a 0
/// byte, the tail, then each frame after a 0 byte, a frame whose place
/// the compiled code knows starting with [`PLACE_FRAME_MARK`].
fn write_begun_report(mut fatal_report: Box<FatalReport>) -> u64 {
    let (mut report_bytes, tail_bytes) = match fatal_report.written_texts.take() {
        Some(written_texts) => written_texts,
        None => create_report_texts(&fatal_report),
    };
    let head_number = (report_bytes.len() as u64) << 1 | u64::from(fatal_report.has_place_mark);
    report_bytes.push(0);
    report_bytes.extend_from_slice(&tail_bytes);
    // With no memory left, PHP shows only the call that ran.
    let frame_limit = if fatal_report.thrown_class.is_none()
        && crate::value_rules::check_exhausted_message(fatal_report.error_message.as_bytes())
    {
        1
    } else {
        usize::MAX
    };
    for (frame_index, trace_frame) in fatal_report.frame_items.iter().take(frame_limit).enumerate() {
        report_bytes.push(0);
        match &trace_frame.call_place {
            Some((call_file, PLACED_FRAMES_LINE)) if call_file.is_empty() => {}
            Some((call_file, _)) if call_file.is_empty() => {
                report_bytes.extend_from_slice(b"[internal function]: ");
            }
            Some((call_file, call_line)) => {
                let mut place_text = String::new();
                let _ = write_lossy_path(call_file.as_bytes(), &mut place_text);
                let _ = write!(place_text, "({call_line}): ");
                report_bytes.extend_from_slice(place_text.as_bytes());
            }
            None => report_bytes.push(PLACE_FRAME_MARK),
        }
        report_bytes.extend_from_slice(shorten_first_frame(frame_index, trace_frame.call_text.as_bytes()));
    }
    let report_bytes = report_bytes.leak();
    write_message(|message_writer| {
        message_writer.write_char(char::from(BEGUN_REPORT_KIND))?;
        message_writer.write_bytes(&(report_bytes.as_ptr() as u64).to_le_bytes())?;
        message_writer.write_bytes(&(report_bytes.len() as u64).to_le_bytes())?;
        message_writer.write_bytes(&head_number.to_le_bytes())
    })
}

/// The text of the report of an error in the code, before and after its
/// frames.
fn create_report_texts(fatal_report: &FatalReport) -> (Vec<u8>, Vec<u8>) {
    let mut head_text = String::new();
    let _ = write_fatal_report(
        fatal_report.thrown_class,
        fatal_report.error_message.as_bytes(),
        (
            fatal_report.error_place.0.as_bytes(),
            fatal_report.error_place.1,
        ),
        core::iter::empty(),
        ReportHead::Output,
        &mut head_text,
    );
    // The head ends with "Stack trace:\n#0 {main}\n"; the tail follows.
    // Looked for byte by byte: Rust's own search for a string would come to
    // this piece for it.
    let main_line = b"#0 {main}\n";
    let head_bytes = head_text.as_bytes();
    let head_bytes = head_bytes.strip_prefix(b"\nFatal error: ").unwrap_or(head_bytes);
    // The last one: the message may have the same words.
    let main_offset = head_bytes
        .windows(main_line.len())
        .rposition(|line_bytes| line_bytes == main_line);
    match main_offset {
        Some(main_offset) => (
            head_bytes[..main_offset].to_vec(),
            head_bytes[main_offset + main_line.len()..].to_vec(),
        ),
        None => (head_bytes.to_vec(), Vec::new()),
    }
}

/// Reports an error that has its place, as interpreter mode words it.
fn report_error(script_error: &ScriptError) -> ! {
    let error_text = format!("{script_error}\n");
    // Safety: the compiled code gave its links before the `eval`; the
    // routine prints the bytes and ends the program.
    unsafe { (find_links().report_failure)(error_text.as_ptr(), error_text.len() as u64) }
}

/// A cell's value, for the interpreter.
///
/// # Safety
/// The cell has a value.
#[inline(always)]
unsafe fn read_cell_value(value_cell: *const ValueCell) -> Result<ScriptValue, InstructionFailure> {
    // Safety: the caller passes a cell; a text cell's payload is its
    // block, and any other tag is read without its payload as a pointer.
    Ok(match unsafe { view_cell(value_cell) } {
        ValueView::NullValue => ScriptValue::NullValue,
        ValueView::BooleanValue(boolean_value) => ScriptValue::BooleanValue(boolean_value),
        ValueView::IntegerNumber(integer_value) => ScriptValue::IntegerNumber(integer_value),
        ValueView::FloatNumber(float_value) => ScriptValue::FloatNumber(float_value),
        ValueView::TextBytes(text_bytes) => ScriptValue::TextString(
            TextValue::create_joined(text_bytes, b"").ok_or_else(|| InstructionFailure::OperationFailed(
                crate::script_memory::find_text_failure(),
            ))?,
        ),
        // The program's own block in both.
        ValueView::ArrayItems(array_view) => ScriptValue::ArrayItems(array_view.share_array()),
        ValueView::ClosureItem(closure_view) => ScriptValue::ClosureItem(closure_view.share_closure()),
    })
}

/// The value of a variable, or its reference.
///
/// # Safety
/// As [`read_cell_value`].
unsafe fn read_variable_value(value_cell: *mut ValueCell) -> Result<ScriptValue, InstructionFailure> {
    // Safety: the caller's promise.
    unsafe {
        if read_tag(value_cell) == REFERENCE_TAG {
            return share_cell_value(value_cell);
        }
        read_cell_value(value_cell)
    }
}

/// Where the whole number of a variable is, or of its reference.
///
/// # Safety
/// The caller passes a cell.
#[inline(always)]
unsafe fn find_cell_number(value_cell: *mut ValueCell) -> SlotPlace {
    // Safety: the caller's promise.
    let held_cell = unsafe { find_held_cell(value_cell) };
    match read_tag(held_cell) {
        // A whole number is the cell's first 8 bytes.
        INTEGER_TAG => SlotPlace::NumberAt(held_cell.cast()),
        _ => SlotPlace::NotNumber,
    }
}

/// The values the compiled code calls a function of code from `eval` with.
struct CallCells {
    argument_cells: *const ValueCell,
    argument_count: u32,
}

impl CallCells {
    fn find_cell(&self, slot_index: u32) -> Option<*mut ValueCell> {
        // Safety: the place is one of the call's cells.
        (slot_index < self.argument_count)
            .then(|| unsafe { self.argument_cells.add(slot_index as usize) }.cast_mut())
    }
}

impl QuickValues for CallCells {
    fn find_place(&mut self, slot_index: u32) -> SlotPlace {
        match self.find_cell(slot_index) {
            None => SlotPlace::OwnSlot,
            // Safety: a cell with a value; a plain one is not to change.
            Some(argument_cell) => unsafe {
                match read_tag(argument_cell) {
                    INTEGER_TAG => SlotPlace::OwnNumber((*argument_cell).cell_payload as i64),
                    _ => find_cell_number(argument_cell),
                }
            },
        }
    }

    fn find_shared_item(&mut self, slot_index: u32) -> Option<*mut ItemValue> {
        let argument_cell = self.find_cell(slot_index)?;
        // Safety: a reference's own value is an array's kind of value.
        (read_tag(argument_cell) == REFERENCE_TAG)
            .then(|| unsafe { find_held_cell(argument_cell) }.cast())
    }

    fn view_plain_value(&self, slot_index: u32) -> Option<ValueView<'_>> {
        let argument_cell = self.find_cell(slot_index)?;
        match read_tag(argument_cell) {
            REFERENCE_TAG | UNSET_TAG => None,
            // Safety: a cell with a value.
            _ => Some(unsafe { view_cell(argument_cell) }),
        }
    }
}

/// The reference of a variable, which is made when it has none.
///
/// # Safety
/// As [`read_cell_value`].
unsafe fn share_cell_value(value_cell: *mut ValueCell) -> Result<ScriptValue, InstructionFailure> {
    // Safety: the caller's promise; the value goes to its reference, whose
    // use stays the cell's.
    unsafe {
        if read_tag(value_cell) != REFERENCE_TAG {
            let held_value = ItemValue::take_cell(crate::value_cells::read_cell_words(value_cell));
            *value_cell = create_unset_cell();
            let shared_value = ReferenceValue::create_reference(held_value).ok_or_else(|| {
                InstructionFailure::OperationFailed(crate::script_memory::find_text_failure())
            })?;
            *value_cell = ValueCell {
                cell_payload: shared_value.into_address(),
                cell_tag: u64::from(REFERENCE_TAG),
            };
        }
        let shared_value =
            core::mem::ManuallyDrop::new(ReferenceValue::from_address((*value_cell).cell_payload));
        Ok(ScriptValue::SharedValue(ReferenceValue::clone(&shared_value)))
    }
}

/// The value of a variable, for code that gives it back when it ends: an
/// array is moved, so that the code changes it where it is, with no copy.
///
/// # Safety
/// As [`read_cell_value`].
#[inline(always)]
unsafe fn take_cell_value(value_cell: *mut ValueCell) -> Result<ScriptValue, InstructionFailure> {
    // Safety: the caller's promise; the array's use goes with it, and a
    // reference's.
    unsafe {
        if read_tag(value_cell) == REFERENCE_TAG {
            let taken_reference = ReferenceValue::from_address((*value_cell).cell_payload);
            *value_cell = create_unset_cell();
            return Ok(ScriptValue::SharedValue(taken_reference));
        }
        if read_tag(value_cell) == ARRAY_TAG {
            let taken_array = ArrayValue::from_address((*value_cell).cell_payload);
            *value_cell = create_unset_cell();
            return Ok(ScriptValue::ArrayItems(taken_array));
        }
        read_cell_value(value_cell)
    }
}

/// [`take_cell_value`] of a variable made by name. One that no script can
/// name (of a `static` variable) is gone from the scope then: the code may
/// end without giving it back.
///
/// # Safety
/// As [`take_cell_value`]'s.
unsafe fn take_named_cell(
    variable_name: &[u8],
    variable_cell: *mut ValueCell,
) -> Result<ScriptValue, InstructionFailure> {
    // Safety: the caller's promise; the value is let go of once.
    unsafe {
        let taken_value = take_cell_value(variable_cell)?;
        if !crate::value_rules::is_listed_name(variable_name) {
            release_value(variable_cell);
            *variable_cell = create_unset_cell();
        }
        Ok(taken_value)
    }
}

/// `target = value`, for the compiled code: a string gets a block of
/// the program's heap. A value of no value leaves the cell as it is.
///
/// # Safety
/// `target_cell` is a cell (its old value is let go of).
unsafe fn write_cell_value(
    target_cell: *mut ValueCell,
    script_value: &ScriptValue,
) -> Result<(), InstructionFailure> {
    let (cell_payload, cell_tag) = match script_value {
        ScriptValue::NoValue => return Ok(()),
        ScriptValue::NullValue => (0, NULL_TAG),
        ScriptValue::BooleanValue(boolean_value) => (0, FALSE_TAG + u8::from(*boolean_value)),
        ScriptValue::IntegerNumber(integer_value) => (*integer_value as u64, INTEGER_TAG),
        ScriptValue::FloatNumber(float_value) => (float_value.to_bits(), FLOAT_TAG),
        ScriptValue::TextString(text_value) => {
            let text_bytes = text_value.find_bytes();
            // Safety: the heap's state is the program's.
            let text_block: *mut TextBlock =
                unsafe { text_heap::allocate_text(find_heap_state(), text_bytes.len() as u64) };
            if text_block.is_null() {
                return Err(InstructionFailure::OperationFailed(crate::script_memory::find_text_failure()));
            }
            // Safety: the block, not null, has room for the text's length.
            unsafe {
                core::ptr::copy_nonoverlapping(
                    text_bytes.as_ptr(),
                    text_heap::find_text_bytes(text_block),
                    text_bytes.len(),
                );
            }
            (text_block as u64, TEXT_TAG)
        }
        ScriptValue::ArrayItems(array_value) => (array_value.clone().into_address(), ARRAY_TAG),
        ScriptValue::ClosureItem(closure_value) => (closure_value.clone().into_address(), CLOSURE_TAG),
        ScriptValue::SharedValue(shared_value) => {
            // Safety: both are cells, and the reference's has a value.
            unsafe { crate::value_cells::copy_cell(target_cell, shared_value.find_value().find_cell()) };
            return Ok(());
        }
    };
    // Safety: the caller passes a cell; its old value is let go of once.
    unsafe {
        release_value(target_cell);
        *target_cell = ValueCell {
            cell_payload,
            cell_tag: u64::from(cell_tag),
        };
    }
    Ok(())
}

/// A variable of the scope as the code left it: with no value too, when
/// the code took its value away.
///
/// # Safety
/// As [`write_cell_value`]'s.
unsafe fn write_left_value(
    target_cell: *mut ValueCell,
    script_value: &ScriptValue,
) -> Result<(), InstructionFailure> {
    if matches!(script_value, ScriptValue::NoValue) {
        // Safety: the caller passes a cell; its value is let go of once.
        unsafe {
            release_value(target_cell);
            *target_cell = create_unset_cell();
        }
        return Ok(());
    }
    if let ScriptValue::SharedValue(shared_value) = script_value {
        let new_cell = ValueCell {
            cell_payload: shared_value.clone().into_address(),
            cell_tag: u64::from(REFERENCE_TAG),
        };
        // Safety: the caller passes a cell; its value is let go of once.
        unsafe {
            release_value(target_cell);
            *target_cell = new_cell;
        }
        return Ok(());
    }
    // A string the code didn't change is there already.
    if let ScriptValue::TextString(text_value) = script_value
        && read_tag(target_cell) == TEXT_TAG
        // Safety: the caller passes a cell.
        && let ValueView::TextBytes(text_bytes) = unsafe { view_cell(target_cell) }
        && text_bytes == text_value.find_bytes()
    {
        return Ok(());
    }
    // Safety: the caller's promise.
    unsafe { write_cell_value(target_cell, script_value) }
}

fn create_unset_cell() -> ValueCell {
    ValueCell {
        cell_payload: 0,
        cell_tag: u64::from(UNSET_TAG),
    }
}

/// Lets go of the values of cells this piece made.
fn release_cells(value_cells: &mut [ValueCell]) {
    for value_cell in value_cells {
        // Safety: each cell is one this piece wrote, let go of once: it has
        // no value after.
        unsafe { release_value(value_cell) };
        *value_cell = create_unset_cell();
    }
}
