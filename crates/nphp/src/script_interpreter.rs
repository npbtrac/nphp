//! Interpreter mode: runs a [`ScriptProgram`] as PHP 8.5 would, writing
//! what it prints to `output_sink`. The program is first turned into
//! instructions ([`crate::script_bytecode`]); each is then made into a
//! [`RunInstruction`] that knows its operands' kinds, so the loop that
//! runs them asks no more than it must (see [`create_run_block`]).
//!
//! Each value is a [`ScriptValue`]. The faster forms check for whole
//! numbers, the common case, and leave every other case to the rules of
//! [`crate::value_rules`], which compiled programs follow too.

use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::ops::Range;

use crate::array_blocks::{ArrayFailure, ArrayKey, ArrayValue, ArrayView};
#[cfg(nphp_runtime)]
use crate::array_items::ItemValue;
#[cfg(not(nphp_runtime))]
use crate::array_items::{ItemValue, create_item, create_key_text, read_item};
use crate::array_items::{KeyText, create_text_key, is_same_key_block, is_shared_key};
use crate::array_paths::{PathAction, add_arrays, add_to_array, cast_to_array, find_read_item};
use crate::eval_code_store::{EvalCodeStore, EvalSpot, KeptCode};
use crate::included_code::{IncludedCode, IncludedPlace};
#[cfg(nphp_runtime)]
use crate::item_crossing::{create_item, create_key_text, read_item};
use crate::path_store::PathStore;
use crate::php_messages::{
    E_DEPRECATED, E_ERROR, E_USER_ERROR, E_WARNING, FrameItem, NoticeList, ReportHead,
    SILENCE_MASK, ShowRule, ThrownClass, UNHANDLED_LEVELS, ValueNotice, write_call_frame,
    write_error_stream, write_fatal_report, write_log_message, write_message_line,
    write_named_frame, write_trace_value, write_unmatched_message,
};
use crate::php_settings::{
    OwnSetting, SettingChange, SettingPlace, change_setting, find_setting_value, read_quantity,
    restore_setting, write_failed_limit, write_limit_warning,
};
use crate::random_source::{RandomSource, measure_range};
use crate::scope_names::{ScopeNames, find_name_key};
use crate::scope_rules::{
    CompactNotice, FUNCTION_FLAG_MESSAGE, ScopeFailure, ScopeVariables, VariableState,
    add_listed_text, add_named_item, check_scope_name, collect_names, extract_checked,
    extract_named_places, extract_variables, list_constants, list_functions, read_flag_argument,
};
use crate::script_bytecode::{
    BytecodeProgram, CallFailure, CodeBlock, CodeInstruction, FRAME_MEMORY_SIZE, GLOBAL_FRAME,
    InlineSite, JOINED_PART_COUNT, MAX_CALL_DEPTH, NO_RESULT_SLOT, PartOperand, StoredOperand,
    ValueOperand, compile_bytecode, find_character_jump, find_jump_target, find_once_read_texts,
    find_whole_cast, find_written_slot, has_turned_sides, list_operands, list_shown_slots,
    read_direct_program, replace_operand, view_constant,
};
use crate::script_error::{ErrorKind, ScriptError};
use crate::script_program::{FunctionBody, IncludeKind, NameMap, ScriptConstant, ScriptProgram};
use crate::script_reader::{
    is_php_bit_function, is_php_constant, is_php_function, is_php_lower_function,
    name_include_file, read_eval_code, read_file_bytes, read_included_code, resolve_include_path,
};
use crate::script_value::{GatheredText, PackedText, ScriptValue, TextValue};
use crate::slot_paths::{
    SlotChange, SlotFailure, SlotSource, change_slot_path, describe_illegal_key,
    describe_missing_key, find_unset_slot, give_read_value, read_slot_path,
};
use crate::source_files::{FileCheck, OpenedFile, read_file_second};
use crate::value_rules::{
    ARRAY_CALL_FUNCTION, ArgumentSpot, ArithmeticOperator, CALLABLE_FUNCTION,
    CONFIG_VALUE_FUNCTION, CONSTANT_FUNCTION, COUNT_FUNCTION, CastKind, ComparisonOperator,
    ConstantKind, DEFINE_FUNCTION, DEFINED_CONSTANTS_FUNCTION, DEFINED_FUNCTION,
    DEFINED_FUNCTIONS_FUNCTION, DIE_FUNCTION, ERROR_LOG_FUNCTION, ERROR_REPORTING_FUNCTION,
    EXISTS_FUNCTION, EXIT_FUNCTION, ExitRequest, FindKind, FunctionFailure, GET_HANDLER_FUNCTION,
    INCLUDED_FILES_FUNCTION, INI_ALTER_FUNCTION, INI_GET_FUNCTION, INI_RESTORE_FUNCTION,
    INI_SET_FUNCTION, KeyUse, LOADED_FILE_FUNCTION, MAX_HANDLER_DEPTH, MAX_NAMED_VARIABLES,
    MEMORY_USAGE_FUNCTION, MISSING_FUNCTION, NAMED_ARGUMENT_FAILURE, NameFailure, NamedConstant,
    NumberValue, OWN_FUNCTION_ITEMS, OWN_NAME_FILTER, OffsetReadKind, OperationFailure,
    PARSE_QUANTITY_FUNCTION, PEAK_USAGE_FUNCTION, ParameterPlace, PointerUse, RAND_FUNCTION,
    REGISTER_SHUTDOWN_FUNCTION, REQUIRED_FILES_FUNCTION, RESET_PEAK_FUNCTION,
    RESTORE_HANDLER_FUNCTION, SCANNED_FILES_FUNCTION, SET_HANDLER_FUNCTION, SIZE_FUNCTION,
    SPREAD_ARRAY_CALL, SPREAD_CALL, STACK_LIMIT_MESSAGE, ScopeUse, StepDirection, StepOutcome,
    TIME_LIMIT_FUNCTION, TRIGGER_ERROR_FUNCTION, USER_CALL_FUNCTION, USER_ERROR_FUNCTION,
    ValueBuffer, ValueView, cast_value, check_argument_position, check_own_count,
    check_special_name, combine_text_bytes, compare_float_pair, compare_loosely,
    compare_number_text, compare_values, compute_arithmetic, compute_number_pair,
    compute_plain_numbers, convert_error_level, convert_exit_argument, convert_time_limit,
    convert_to_integer_argument, convert_to_text_argument, count_items, find_array_key,
    find_given_name, find_log_target, find_named_constant, find_named_function, find_own_default,
    find_own_name, find_own_place, find_rest_failure, find_text_offset, find_usage_value,
    find_user_level, format_float, format_integer, format_value, increment_text, is_text_operation,
    measure_text_operation, read_digit_text, read_plain_number, refuse_array_argument,
    refuse_call_values, step_value, test_condition, warn_other_container, warn_other_source,
    write_missing_argument, write_walk_warning,
};

#[path = "item_steps.rs"]
mod item_steps;
use item_steps::{
    ComparedWalk, KnownKey, QuickKey, add_known_keys, add_list_turns, add_path_number,
    append_number, append_number_turns, cast_to_list, change_path_at, change_path_quickly,
    check_number_item, count_slot_items, create_number_item, find_plain_key, find_slot_append,
    give_written_item, read_joined_item, read_known_item, read_nearby_keyed, read_nearby_known,
    read_path_at, read_path_quickly, read_pointed_value, read_slot_item, remove_quick_number,
    run_item_quickly, store_keyed_number, use_slot_pointer, walk_added_run, walk_to_compared,
    walk_to_next, walk_whole_run, write_keyed_item, write_known_item, write_nearby_keyed,
    write_nearby_known,
};
#[path = "number_steps.rs"]
mod number_steps;
use number_steps::{NumberProgramList, WholeCastPlace, mark_number_loops, run_number_steps};

/// Why a run stopped early.
#[derive(Debug)]
pub enum RunStop {
    /// The script stopped with an error; what it printed before stays
    /// printed.
    ScriptFailure(ScriptError),
    /// The output can't be written (a closed pipe, a full disk).
    OutputFailure(OutputError),
    /// PHP's error that ends the script (one thrown that nothing
    /// catches, or a fatal error), on its way out of the interpreters
    /// that run, each of which adds its frames to its stack trace.
    PhpFatal(Box<FatalReport>),
    /// `exit` ended the script, with this exit status when it gave one;
    /// what it prints is printed already.
    ScriptExited(Option<u8>),
    /// PHP's error that ended the script is printed already: the run
    /// ends with exit code 255, and nothing more is said.
    #[cfg(nphp_runtime)]
    FatalShown,
}

/// The exit status of a script that ends as it should, and of one an
/// error of PHP's ends.
#[cfg(not(nphp_runtime))]
const EXIT_SUCCESS: u8 = 0;
#[cfg(not(nphp_runtime))]
const FAILURE_EXIT_CODE: u8 = 255;

/// The [`FatalReport::added_level`] of an error that has none of its
/// frames yet, not even the code's that failed: the interpreter around
/// it adds its own.
const NO_FRAME_LEVEL: u32 = u32::MAX - 1;

/// PHP's error that ends the script, as it travels out.
#[derive(Debug)]
pub struct FatalReport {
    /// The error PHP throws; `None` for a fatal error.
    pub thrown_class: Option<ThrownClass>,
    pub error_message: String,
    /// Where the error is: a file's real path, and a line.
    pub error_place: (String, u32),
    /// The stack trace, innermost call first.
    pub frame_items: Vec<TraceFrame>,
    /// The level of nesting of the interpreter that added its frames
    /// last: the one around it adds its own.
    added_level: u32,
}

/// A frame of a stack trace: the call's place (`None` until the
/// interpreter that made the call fills it), and the call. One that PHP
/// makes itself (`[internal function]`) has an empty path.
#[derive(Debug)]
pub struct TraceFrame {
    pub call_place: Option<(String, u32)>,
    pub call_text: String,
}

impl TraceFrame {
    /// The frame of a call `call_user_func` makes.
    fn create_internal(call_text: String) -> TraceFrame {
        TraceFrame {
            call_place: Some((String::new(), 0)),
            call_text,
        }
    }
}

impl FatalReport {
    /// A fatal error PHP finds before the script runs (a function
    /// declared twice): no frame but `{main}`.
    pub fn create_static(error_message: String, error_place: (String, u32)) -> FatalReport {
        FatalReport {
            thrown_class: None,
            error_message,
            error_place,
            frame_items: Vec::new(),
            added_level: 0,
        }
    }

    /// What PHP prints for it, started as `report_head` says.
    pub fn write_report(&self, report_head: ReportHead, report_text: &mut String) {
        let frame_items = self.frame_items.iter().map(|trace_frame| -> FrameItem<'_> {
            (
                trace_frame
                    .call_place
                    .as_ref()
                    .filter(|(call_file, _)| !call_file.is_empty())
                    .map(|(call_file, call_line)| (call_file.as_bytes(), *call_line)),
                trace_frame.call_text.as_bytes(),
            )
        });
        let _ = write_fatal_report(
            self.thrown_class,
            self.error_message.as_bytes(),
            (self.error_place.0.as_bytes(), self.error_place.1),
            frame_items,
            report_head,
            report_text,
        );
    }
}

/// An error PHP throws, or a fatal error, as an instruction gives it.
#[derive(Debug)]
pub(crate) struct ThrownError {
    /// The error PHP throws; `None` for a fatal error.
    thrown_class: Option<ThrownClass>,
    error_message: String,
    /// The call of PHP's function that failed (`rand('x', 1)`), which
    /// is the stack trace's first frame, at the instruction's place.
    call_frame: Option<String>,
    /// Where the error is, when it is not the instruction's place (too
    /// few values: the function's declaration).
    error_place: Option<(String, u32)>,
}

impl ThrownError {
    /// The class, the message and the frame of PHP's function that
    /// failed, for the compiled code's report.
    #[allow(dead_code)]
    pub(crate) fn split_parts(self) -> (Option<ThrownClass>, String, Option<String>) {
        (self.thrown_class, self.error_message, self.call_frame)
    }
}

/// Why the output can't be written.
#[cfg(not(nphp_runtime))]
pub type OutputError = std::io::Error;
#[cfg(nphp_runtime)]
pub type OutputError = crate::eval_output::OutputError;

/// Where a script's output goes: in nphp, any writer
/// ([`std::io::Write`]); in a compiled program, its output buffer.
pub trait OutputWrite {
    fn write_all_bytes(&mut self, output_bytes: &[u8]) -> Result<(), OutputError>;
}

/// A writer of nphp's, as an [`OutputWrite`].
#[cfg(not(nphp_runtime))]
struct WriterOutput<'writer>(&'writer mut dyn std::io::Write);

#[cfg(not(nphp_runtime))]
impl OutputWrite for WriterOutput<'_> {
    fn write_all_bytes(&mut self, output_bytes: &[u8]) -> Result<(), OutputError> {
        self.0.write_all(output_bytes)
    }
}

/// Runs `script_program`, printing to `output_sink`.
#[cfg(not(nphp_runtime))]
pub fn run_script_program(
    script_program: &ScriptProgram,
    random_source: &mut RandomSource,
    output_sink: &mut dyn std::io::Write,
) -> Result<(), RunStop> {
    let mut output_sink = WriterOutput(output_sink);
    let output_sink: &mut dyn OutputWrite = &mut output_sink;
    let prepared_program = prepare_program(script_program.clone());
    let mut included_store = IncludedStore::default();
    included_store.mark_included(&script_program.file_items[0].canonical_path);
    let start_settings = crate::setting_files::find_start_settings();
    crate::script_memory::start_script_memory(crate::php_settings::find_limit_bytes(
        start_settings.own_values[OwnSetting::MemoryLimit as usize].as_deref(),
    ));
    let shared_world = Rc::new(RefCell::new(SharedWorld::create_world(
        ConstantStore::default(),
        included_store,
        prepared_program.bytecode_program.reaches_globals,
    )));
    let mut script_interpreter = create_interpreter(
        &prepared_program,
        random_source,
        OutputTarget::OutputSink(output_sink),
        None,
        Rc::clone(&shared_world),
        create_first_cells(&prepared_program),
        true,
    );
    // The script's frames count a batch ahead from the start, as PHP's
    // first block for frames: when the script ends with the memory limit
    // reached, it is given back, and the functions for the end make their
    // small calls in it, as PHP makes them in its block.
    script_interpreter.frame_reserved_bytes =
        crate::script_memory::reserve_memory_ahead(0, crate::script_memory::SPARE_MEMORY_SIZE, 0)
            .unwrap_or(0);
    // PHP's warnings about the settings, before the script.
    for warning_text in &start_settings.start_warning_items {
        script_interpreter.add_message(E_WARNING, warning_text.clone());
    }
    // The time limit counts from here (epic 16, story 6).
    crate::script_clock::start_time_limit(crate::script_clock::find_time_seconds(
        start_settings.own_values[OwnSetting::MaxExecutionTime as usize].as_deref(),
    ));
    let run_result = script_interpreter
        .print_messages_unplaced()
        .and_then(|()| script_interpreter.run_block(0));
    let left_scope = script_interpreter.leave_script_scope();
    let function_switch_items = core::mem::take(&mut script_interpreter.function_switch_items);
    drop(script_interpreter);
    let (mut exit_status, run_result) =
        settle_run_end(run_result, EXIT_SUCCESS, &shared_world, output_sink);
    // The functions for the end run after the script, and after `exit` or
    // an error of PHP's that ended it (epic 16, story 3).
    let run_result = run_result.and_then(|()| {
        let shutdown_result = run_shutdown_calls(
            &prepared_program,
            function_switch_items,
            random_source,
            output_sink,
            &shared_world,
            left_scope,
        );
        let settled_end = settle_run_end(shutdown_result, exit_status, &shared_world, output_sink);
        exit_status = settled_end.0;
        settled_end.1
    });
    crate::script_clock::end_time_limit();
    run_result?;
    match exit_status {
        EXIT_SUCCESS => Ok(()),
        exit_status => Err(RunStop::ScriptExited(Some(exit_status))),
    }
}

/// The exit status after the script, or the functions for its end, ran:
/// `exit_status` when nothing changed it. PHP's error that ended them is
/// printed. Anything else that stopped them is given back.
#[cfg(not(nphp_runtime))]
fn settle_run_end(
    run_result: Result<(), RunStop>,
    exit_status: u8,
    shared_world: &Rc<RefCell<SharedWorld>>,
    output_sink: &mut dyn OutputWrite,
) -> (u8, Result<(), RunStop>) {
    match run_result {
        Ok(()) | Err(RunStop::ScriptExited(None)) => (exit_status, Ok(())),
        Err(RunStop::ScriptExited(Some(given_status))) => (given_status, Ok(())),
        Err(RunStop::PhpFatal(fatal_report)) => {
            let error_level = shared_world.borrow().read_error_level();
            let show_rule = shared_world.borrow().read_show_rule();
            (
                FAILURE_EXIT_CODE,
                write_fatal_output(&fatal_report, (error_level, show_rule), output_sink),
            )
        }
        Err(run_stop) => (exit_status, Err(run_stop)),
    }
}

/// The script's own variables when it ended, for the functions that run
/// then: its slots, and those it made by name.
#[cfg(not(nphp_runtime))]
type LeftScope = (Vec<ScriptValue>, Option<NamedScope>);

/// Runs the functions `register_shutdown_function` set, in order, those
/// they set too; an error that ends one ends them all. The functions the
/// script declared (`function_switch_items`) exist in them.
#[cfg(not(nphp_runtime))]
fn run_shutdown_calls(
    prepared_program: &PreparedProgram,
    function_switch_items: Vec<bool>,
    random_source: &mut RandomSource,
    output_sink: &mut dyn OutputWrite,
    shared_world: &Rc<RefCell<SharedWorld>>,
    left_scope: Option<LeftScope>,
) -> Result<(), RunStop> {
    let (script_cells, named_scope) =
        left_scope.unwrap_or_else(|| (create_first_cells(prepared_program), None));
    // One interpreter runs them all: making one builds the table of
    // function names, which would cost each of thousands of calls.
    let mut script_interpreter = create_interpreter(
        prepared_program,
        random_source,
        OutputTarget::OutputSink(output_sink),
        None,
        Rc::clone(shared_world),
        script_cells,
        true,
    );
    script_interpreter.named_scope_items.extend(named_scope);
    script_interpreter.function_switch_items = function_switch_items;
    let mut call_index = 0;
    loop {
        let Some(shutdown_call) = shared_world.borrow_mut().take_shutdown_call(call_index) else {
            break Ok(());
        };
        call_index += 1;
        let call_result = script_interpreter.call_shutdown_function(shutdown_call);
        if call_result.is_err() {
            break call_result;
        }
    }
}

/// Prints PHP's error that ended the script, when `error_reporting`
/// reports fatal errors, as `display_errors` and `log_errors` say.
pub(crate) fn write_fatal_output(
    fatal_report: &FatalReport,
    (error_level, show_rule): (i64, ShowRule),
    output_sink: &mut dyn OutputWrite,
) -> Result<(), RunStop> {
    if error_level & E_ERROR == 0 {
        return Ok(());
    }
    for report_head in show_rule.find_report_heads() {
        let mut report_text = String::new();
        fatal_report.write_report(report_head, &mut report_text);
        if report_head.is_error_stream() {
            write_error_stream(report_text.as_bytes());
        } else {
            output_sink
                .write_all_bytes(report_text.as_bytes())
                .map_err(RunStop::OutputFailure)?;
        }
    }
    Ok(())
}

/// A program ready to run: the script's, or code `eval` ran, whose
/// functions can be called while the script runs.
struct PreparedProgram {
    /// Shared by the pieces of code an `eval` read at one place, when
    /// they are the same ([`EvalCodeStore`]).
    script_program: Rc<ScriptProgram>,
    bytecode_program: BytecodeProgram,
    /// The [`RunInstruction`]s of each block, by the block's index.
    run_block_items: Vec<Box<[RunInstruction]>>,
    /// The steps of its loops of whole numbers, made from those when they
    /// first turn.
    number_program_list: NumberProgramList,
    /// What a direct call needs of each function, by its index.
    direct_call_items: Vec<Option<DirectCall>>,
    /// The steps of the light functions ([`find_light_program`]), when it
    /// has any: most code from `eval` has none, and takes no room for them.
    light_program: Option<Box<LightProgram>>,
    /// The values written in the program, by constant index, then the
    /// texts of its place paths.
    constant_values: Vec<ScriptValue>,
    /// How many steps find a variable, find a function and read a
    /// constant by name ([`number_named_places`]), and how many calls
    /// have values with names.
    place_counts: [usize; 5],
}

impl PreparedProgram {
    /// Frees the room its lists have for more, when it is kept.
    fn free_spare_room(&mut self) {
        for code_block in &mut self.bytecode_program.block_items {
            code_block.instruction_items.shrink_to_fit();
            code_block.place_items.shrink_to_fit();
        }
        self.constant_values.shrink_to_fit();
    }

    /// Frees the steps of its files' own code, which ran and won't again:
    /// what is left is what its functions need. A file a function includes
    /// is that function's.
    fn free_file_steps(&mut self) {
        for (file_index, script_file) in self.script_program.file_items.iter().enumerate() {
            if script_file.frame_function.is_some() {
                continue;
            }
            if let Some(code_block) = self.bytecode_program.block_items.get_mut(file_index)
                && let Some(run_block) = self.run_block_items.get_mut(file_index)
            {
                code_block.instruction_items = Vec::new();
                code_block.place_items = Vec::new();
                *run_block = Box::default();
            }
        }
        self.number_program_list.clear_programs();
        self.free_spare_room();
    }

    /// About how many bytes it holds, kept: without what describes the
    /// program when `shares_program` (another holds it).
    fn count_kept_bytes(&self, shares_program: bool) -> usize {
        let bytecode_program = &self.bytecode_program;
        let block_bytes: usize = bytecode_program
            .block_items
            .iter()
            .map(|code_block| {
                size_of::<crate::script_bytecode::CodeBlock>()
                    + code_block.instruction_items.capacity() * size_of::<CodeInstruction>()
                    + code_block.place_items.capacity()
                        * size_of::<crate::script_bytecode::InstructionPlace>()
            })
            .sum();
        let run_bytes: usize = self
            .run_block_items
            .iter()
            .map(|run_block| {
                size_of::<Box<[RunInstruction]>>()
                    + size_of_val(&**run_block)
                    + NumberProgramList::measure_program(run_block)
            })
            .sum::<usize>()
            + self.light_program.as_ref().map_or(0, |light_program| {
                size_of::<LightProgram>() + light_program.count_bytes()
            });
        let program_bytes = match shares_program {
            true => 0,
            false => {
                let script_program = &*self.script_program;
                size_of::<ScriptProgram>()
                    + script_program
                        .file_items
                        .iter()
                        .map(|script_file| {
                            size_of_val(script_file)
                                + script_file.file_name.len()
                                + script_file.file_path.len()
                                + script_file.canonical_path.len()
                        })
                        .sum::<usize>()
                    + script_program.function_items.len()
                        * size_of::<crate::script_program::ScriptFunction>()
                    + script_program.variable_names.count_names() * 32
            }
        };
        size_of::<PreparedProgram>()
            + block_bytes
            + run_bytes
            + bytecode_program.frame_items.len() * size_of::<crate::script_bytecode::FrameLayout>()
            + bytecode_program
                .text_items
                .iter()
                .map(Vec::len)
                .sum::<usize>()
            + self.direct_call_items.len() * size_of::<Option<DirectCall>>()
            + self.constant_values.capacity() * size_of::<ScriptValue>()
            + self
                .constant_values
                .iter()
                .map(|constant_value| count_array_bytes(constant_value.view_value()))
                .sum::<usize>()
            + program_bytes
    }

    /// Its steps, when it is only code outside functions, as most code
    /// from `eval` is; none otherwise.
    fn find_only_steps(&self) -> (&[RunInstruction], &[CodeInstruction]) {
        match (
            &self.run_block_items[..],
            &self.bytecode_program.block_items[..],
        ) {
            ([run_block], [code_block]) => (run_block, &code_block.instruction_items),
            _ => (&[], &[]),
        }
    }
}

/// About how many bytes a constant's array and those in it hold: 0 for any
/// other value.
fn count_array_bytes(constant_view: ValueView<'_>) -> usize {
    let ValueView::ArrayItems(array_view) = constant_view else {
        return 0;
    };
    let mut waiting_views = vec![array_view];
    let mut kept_bytes = 0;
    while let Some(array_view) = waiting_views.pop() {
        kept_bytes += array_view.count_block_bytes();
        for place_index in 0..array_view.count_places() {
            let Some(item_value) = array_view.find_place_value(place_index) else {
                continue;
            };
            if let ArrayKey::TextKey(key_bytes) = array_view.find_place_key(place_index) {
                kept_bytes += key_bytes.len();
            }
            match item_value.view_value() {
                ValueView::TextBytes(text_bytes) => kept_bytes += text_bytes.len(),
                ValueView::ArrayItems(inner_view) => waiting_views.push(inner_view),
                _ => {}
            }
        }
    }
    kept_bytes
}

impl KeptCode for PreparedProgram {
    fn is_same_shape(&self, other_code: &PreparedProgram) -> bool {
        let (run_steps, code_steps) = self.find_only_steps();
        let (other_run_steps, other_code_steps) = other_code.find_only_steps();
        if run_steps.is_empty()
            || run_steps.len() != other_run_steps.len()
            || code_steps.len() != other_code_steps.len()
        {
            return false;
        }
        // `direct_call_items` and `light_program` come from what is
        // compared here.
        let mut other_run_items = other_run_steps.iter();
        let mut other_code_items = other_code_steps.iter();
        run_steps.iter().all(|run_step| {
            other_run_items.next().is_some_and(|other_step| {
                is_same_but_numbers(*run_step, *other_step, RunInstruction::visit_numbers)
            })
        }) && code_steps.iter().all(|code_step| {
            other_code_items.next().is_some_and(|other_step| {
                is_same_but_numbers(*code_step, *other_step, CodeInstruction::visit_numbers)
            })
        }) && self.place_counts == other_code.place_counts
            && self.constant_values.len() == other_code.constant_values.len()
            && self
                .constant_values
                .iter()
                .zip(&other_code.constant_values)
                .all(|(left_value, right_value)| is_same_constant(left_value, right_value))
            && self
                .bytecode_program
                .is_same_beside_steps(&other_code.bytecode_program)
            && self.script_program == other_code.script_program
    }

    fn list_step_numbers(&self) -> Box<[i64]> {
        let (run_steps, code_steps) = self.find_only_steps();
        let mut step_numbers = Vec::new();
        let mut add_number = |step_number: &mut i64| step_numbers.push(*step_number);
        for mut run_step in run_steps.iter().copied() {
            run_step.visit_numbers(&mut add_number);
        }
        for mut code_step in code_steps.iter().copied() {
            code_step.visit_numbers(&mut add_number);
        }
        step_numbers.into_boxed_slice()
    }

    fn put_step_numbers(&mut self, step_numbers: &[i64]) {
        self.number_program_list.clear_programs();
        let mut number_items = step_numbers.iter();
        let mut put_number = |step_number: &mut i64| {
            if let Some(&next_number) = number_items.next() {
                *step_number = next_number;
            }
        };
        for run_step in self.run_block_items.iter_mut().flatten() {
            run_step.visit_numbers(&mut put_number);
        }
        for code_block in &mut self.bytecode_program.block_items {
            for code_step in &mut code_block.instruction_items {
                code_step.visit_numbers(&mut put_number);
            }
        }
    }

    fn shrink_to_keep(&mut self, last_code: Option<&PreparedProgram>) -> usize {
        self.free_spare_room();
        // Code read at the same place again often has the same variables:
        // it shares what describes it.
        let shares_program = match last_code {
            Some(last_program) if last_program.script_program == self.script_program => {
                self.script_program = Rc::clone(&last_program.script_program);
                true
            }
            _ => false,
        };
        self.count_kept_bytes(shares_program)
    }
}

/// Whether two steps are the same but for the whole numbers
/// `visit_numbers` finds in them.
#[inline(always)]
fn is_same_but_numbers<StepKind: Copy + PartialEq>(
    mut left_step: StepKind,
    mut right_step: StepKind,
    visit_numbers: impl Fn(&mut StepKind, &mut dyn FnMut(&mut i64)),
) -> bool {
    left_step == right_step || {
        visit_numbers(&mut left_step, &mut |step_number| *step_number = 0);
        visit_numbers(&mut right_step, &mut |step_number| *step_number = 0);
        left_step == right_step
    }
}

/// Whether two values written in a script are the same, to the last bit
/// (`0.0` and `-0.0` are not).
fn is_same_constant(left_value: &ScriptValue, right_value: &ScriptValue) -> bool {
    match (left_value, right_value) {
        (ScriptValue::NoValue, ScriptValue::NoValue)
        | (ScriptValue::NullValue, ScriptValue::NullValue) => true,
        (ScriptValue::BooleanValue(left_boolean), ScriptValue::BooleanValue(right_boolean)) => {
            left_boolean == right_boolean
        }
        (ScriptValue::IntegerNumber(left_number), ScriptValue::IntegerNumber(right_number)) => {
            left_number == right_number
        }
        (ScriptValue::FloatNumber(left_float), ScriptValue::FloatNumber(right_float)) => {
            left_float.to_bits() == right_float.to_bits()
        }
        (ScriptValue::TextString(left_text), ScriptValue::TextString(right_text)) => {
            left_text.find_bytes() == right_text.find_bytes()
        }
        (ScriptValue::ArrayItems(left_array), ScriptValue::ArrayItems(right_array)) => {
            left_array == right_array
        }
        _ => false,
    }
}

/// Turns a program into instructions, ready to run.
fn prepare_program(mut script_program: ScriptProgram) -> PreparedProgram {
    let bytecode_program = compile_bytecode(&mut script_program);
    // Nothing reads the statements any more.
    for script_function in &mut script_program.function_items {
        if let Some(function_body) = &mut script_function.function_body {
            function_body.statement_list = Vec::new();
        }
    }
    prepare_bytecode(script_program, bytecode_program)
}

/// Gives each array written in the program the program's own string for
/// each of its keys that the program also has as a string
/// (`$pair['first']` next to `['first' => ...]`): the step that reads such
/// a key then knows it by where it is in memory, with no bytes compared
/// ([`KnownKey`]), and the key is in memory once.
#[cfg(not(nphp_runtime))]
fn share_constant_keys(mut constant_values: Vec<ScriptValue>) -> Vec<ScriptValue> {
    let has_tables = constant_values.iter().any(|constant_value| {
        matches!(constant_value, ScriptValue::ArrayItems(array_value) if !array_value.find_view().is_list())
    });
    if !has_tables {
        return constant_values;
    }
    // Where each string of the program is, by its hash: a small table,
    // half empty at least.
    const NO_CONSTANT: u32 = u32::MAX;
    let hash_seed = crate::array_items::find_hash_seed();
    let table_size = (constant_values.len() * 2).next_power_of_two();
    let mut constant_places = vec![NO_CONSTANT; table_size];
    for (constant_index, constant_value) in constant_values.iter().enumerate() {
        let ScriptValue::TextString(text_value) = constant_value else {
            continue;
        };
        let text_key = ArrayKey::TextKey(text_value.find_bytes());
        let mut table_place =
            crate::array_blocks::hash_array_key(hash_seed, text_key) as usize & (table_size - 1);
        while constant_places[table_place] != NO_CONSTANT {
            table_place = (table_place + 1) & (table_size - 1);
        }
        constant_places[table_place] = constant_index as u32;
    }
    for array_index in 0..constant_values.len() {
        let ScriptValue::ArrayItems(array_value) = &constant_values[array_index] else {
            continue;
        };
        let place_count = array_value.find_view().count_places();
        for place_index in 0..place_count {
            let ScriptValue::ArrayItems(array_value) = &constant_values[array_index] else {
                break;
            };
            let ArrayKey::TextKey(key_bytes) = array_value.find_view().find_place_key(place_index)
            else {
                continue;
            };
            let mut table_place =
                crate::array_blocks::hash_array_key(hash_seed, ArrayKey::TextKey(key_bytes))
                    as usize
                    & (table_size - 1);
            let shared_text = loop {
                let Some(ScriptValue::TextString(text_value)) =
                    constant_values.get(constant_places[table_place] as usize)
                else {
                    break None;
                };
                if text_value.find_bytes() == key_bytes {
                    break Some(text_value.clone());
                }
                table_place = (table_place + 1) & (table_size - 1);
            };
            if let (Some(shared_text), ScriptValue::ArrayItems(array_value)) =
                (shared_text, &mut constant_values[array_index])
            {
                array_value.share_place_key(place_index, shared_text);
            }
        }
    }
    constant_values
}

/// [`prepare_program`], once a program is turned into instructions.
fn prepare_bytecode(
    script_program: ScriptProgram,
    mut bytecode_program: BytecodeProgram,
) -> PreparedProgram {
    // The values written in the program, then the texts of its
    // `__FILE__` and `__DIR__` ([`CodeInstruction::LoadPlacePath`]).
    let constant_values = bytecode_program
        .constant_items
        .iter()
        .map(create_constant_value)
        .chain(bytecode_program.place_path_items.iter().map(|place_item| {
            create_constant_value(&ScriptConstant::TextBytes(
                [place_item.place_text.as_bytes(), &place_item.added_bytes].concat(),
            ))
        }))
        // The last is what a value that isn't there counts as.
        .chain([ScriptValue::NullValue])
        .collect::<Vec<_>>();
    #[cfg(not(nphp_runtime))]
    let constant_values = share_constant_keys(constant_values);
    let direct_call_items = find_direct_calls(&script_program, &bytecode_program);
    let mut whole_cast_places = Vec::new();
    let run_block_items = bytecode_program
        .block_items
        .iter()
        .enumerate()
        .map(|(block_index, code_block)| {
            let instruction_items = &code_block.instruction_items;
            // The first file's own code runs once, but for its loops: code
            // that arrives while the script runs is often only that, and
            // gets no time for more.
            let joined_range = match block_index {
                0 => find_loop_range(instruction_items),
                _ => 0..instruction_items.len(),
            };
            let has_joined_steps = !joined_range.is_empty();
            let variable_count =
                bytecode_program.frame_items[code_block.frame_index].variable_count;
            let mut run_instruction_items = create_run_block(
                code_block,
                &bytecode_program.inline_site_items,
                (
                    variable_count,
                    bytecode_program.frame_items[code_block.frame_index].function_index,
                ),
                &direct_call_items,
                joined_range.clone(),
            );
            add_number_constants(&mut run_instruction_items, &bytecode_program.constant_items);
            add_text_echoes(
                &mut run_instruction_items,
                &bytecode_program.constant_items,
                bytecode_program.text_items.len() as u32,
            );
            if has_joined_steps {
                join_float_pairs(
                    &mut run_instruction_items,
                    (code_block, &bytecode_program.inline_site_items),
                    variable_count,
                    &joined_range,
                );
                mark_moved_keys(
                    &mut run_instruction_items,
                    (code_block, &bytecode_program.inline_site_items),
                    variable_count,
                    &joined_range,
                );
                mark_joined_compares(
                    &mut run_instruction_items,
                    (code_block, &bytecode_program.inline_site_items),
                    variable_count,
                    &joined_range,
                );
                add_known_keys(&mut run_instruction_items, &bytecode_program.constant_items);
                add_character_jumps(
                    &mut run_instruction_items,
                    instruction_items,
                    &bytecode_program.constant_items,
                );
                add_known_compares(&mut run_instruction_items, &bytecode_program.constant_items);
                list_whole_casts(
                    &mut whole_cast_places,
                    block_index,
                    &bytecode_program,
                    variable_count,
                    &joined_range,
                );
                // Once each step is what it stays.
                mark_number_loops(&mut run_instruction_items, &joined_range);
            }
            run_instruction_items
        })
        .collect::<Vec<_>>();
    // The script's own code is never light: code with no function, as
    // most code from `eval` is, has nothing to look for.
    let (light_program, run_block_items) = if run_block_items.len() < 2 {
        (None, run_block_items)
    } else {
        add_light_program(
            &script_program,
            &bytecode_program,
            run_block_items,
            &constant_values,
            &direct_call_items,
        )
    };
    let (run_block_items, [named_places, found_places, constant_places, extract_places]) =
        number_named_places(run_block_items);
    let place_counts = [
        named_places,
        found_places,
        constant_places,
        bytecode_program.named_call_items.len(),
        extract_places,
    ];
    // `constant_values` has them.
    bytecode_program.constant_items = Vec::new();
    PreparedProgram {
        script_program: Rc::new(script_program),
        bytecode_program,
        number_program_list: NumberProgramList::create_list(
            run_block_items.len(),
            whole_cast_places.into_boxed_slice(),
        ),
        run_block_items,
        direct_call_items,
        light_program,
        constant_values,
        place_counts,
    }
}

/// Gives each step that finds a variable by name its own `place_index`,
/// for its [`NamedPlaceList`], each that finds a function by name its
/// own, for its [`FoundPlaceList`], each that reads a constant by name
/// its own, for its [`ConstantPlaceList`], and each that calls `extract`
/// the quick way its own, for its [`ExtractPlaceList`]; gives how many
/// there are of each.
fn number_named_places(
    mut run_block_items: Vec<Box<[RunInstruction]>>,
) -> (Vec<Box<[RunInstruction]>>, [usize; 4]) {
    let (mut named_place_count, mut found_place_count, mut constant_place_count) = (0, 0, 0);
    let mut extract_place_count = 0;
    for run_instruction in run_block_items
        .iter_mut()
        .flat_map(|run_items| run_items.iter_mut())
    {
        match run_instruction {
            RunInstruction::ReadByName { place_index, .. }
            | RunInstruction::WriteByName { place_index, .. }
            | RunInstruction::ReadByJoinedName { place_index, .. } => {
                *place_index = named_place_count as u32;
                named_place_count += 1;
            }
            RunInstruction::FindFunctionNamed { place_index, .. }
            | RunInstruction::FindFunctionJoined { place_index, .. } => {
                *place_index = found_place_count as u32;
                found_place_count += 1;
            }
            RunInstruction::ReadConstantNamed { place_index, .. } => {
                *place_index = constant_place_count as u32;
                constant_place_count += 1;
            }
            RunInstruction::ExtractSlot { place_index, .. } => {
                *place_index = extract_place_count as u32;
                extract_place_count += 1;
            }
            _ => {}
        }
    }
    (
        run_block_items,
        [
            named_place_count,
            found_place_count,
            constant_place_count,
            extract_place_count,
        ],
    )
}

/// The light functions of a program with functions ([`find_light_program`]),
/// and its blocks with their calls to them marked. Kept out of
/// [`prepare_bytecode`]: inlined there, it made the code every new `eval`
/// runs three times larger.
#[cold]
#[inline(never)]
fn add_light_program(
    script_program: &ScriptProgram,
    bytecode_program: &BytecodeProgram,
    run_block_items: Vec<Box<[RunInstruction]>>,
    constant_values: &[ScriptValue],
    direct_call_items: &[Option<DirectCall>],
) -> (Option<Box<LightProgram>>, Vec<Box<[RunInstruction]>>) {
    let mut light_program = find_light_program(
        script_program,
        bytecode_program,
        &run_block_items,
        constant_values,
    );
    if light_program.light_steps.is_empty() {
        return (None, run_block_items);
    }
    light_program.found_entry_items = (0..script_program.function_items.len())
        .map(|function_index| {
            let function_block = bytecode_program.function_block_items[function_index]?;
            let frame_layout = &bytecode_program.frame_items
                [bytecode_program.block_items[function_block].frame_index];
            let direct_call = direct_call_items[function_index]?;
            Some(FoundEntry {
                function_start: light_program.find_start(function_block)? as u32,
                frame_size: frame_layout.slot_count,
                parameter_count: direct_call.parameter_count,
                required_count: direct_call.required_count,
                count_slot: direct_call.kept_count_slot.unwrap_or(u32::MAX),
            })
        })
        .collect();
    let run_block_items = run_block_items
        .into_iter()
        .map(|mut run_instruction_items| {
            mark_light_calls(&mut run_instruction_items, &light_program, bytecode_program);
            run_instruction_items
        })
        .collect();
    (Some(Box::new(light_program)), run_block_items)
}

/// Empties a frame's cells. Most hold a number or nothing: only a string
/// or an array is given back, with no call for the others (code from
/// `eval` leaves some 25 cells each time it runs).
#[inline(always)]
fn release_values(value_items: &mut Vec<ScriptValue>) {
    while let Some(script_value) = value_items.pop() {
        match script_value {
            ScriptValue::TextString(_) | ScriptValue::ArrayItems(_) => drop(script_value),
            plain_value => core::mem::forget(plain_value),
        }
    }
}

/// The cells of the first file's own code. A temporary value is always
/// written before it is read.
#[inline(always)]
fn create_first_cells(prepared_program: &PreparedProgram) -> Vec<ScriptValue> {
    let frame_layout = &prepared_program.bytecode_program.frame_items[0];
    (0..frame_layout.slot_count)
        .map(|_| ScriptValue::NoValue)
        .collect()
}

/// An interpreter for `prepared_program`, at the start of its script, with
/// the cells of its own code. Built where it is used: moving its lists
/// there takes longer than making them.
#[inline(always)]
fn create_interpreter<'run>(
    prepared_program: &'run PreparedProgram,
    random_source: &'run mut RandomSource,
    output_target: OutputTarget<'run>,
    eval_host: Option<&'run mut dyn EvalHost>,
    shared_world: Rc<RefCell<SharedWorld>>,
    slot_cells: Vec<ScriptValue>,
    is_script_scope: bool,
) -> ScriptInterpreter<'run> {
    let bytecode_program = &prepared_program.bytecode_program;
    let constant_values = &prepared_program.constant_values[..];
    let null_operand = ValueOperand::ConstantItem(constant_values.len() as u32 - 1);
    let nesting_level = shared_world.borrow().nesting_depth;
    ScriptInterpreter {
        script_program: &prepared_program.script_program,
        arrived_program: None,
        notice_list: NoticeList::default(),
        pending_message_items: Vec::new(),
        user_message_text: None,
        running_block: 0,
        include_record_items: Vec::new(),
        trace_base: (0, 0),
        nesting_level,
        null_operand,
        bytecode_program,
        run_block_items: &prepared_program.run_block_items,
        number_program_list: &prepared_program.number_program_list,
        direct_call_items: &prepared_program.direct_call_items,
        light_program: prepared_program.light_program.as_deref(),
        handed_place: (0, 0),
        slot_cells,
        constant_values,
        random_source,
        output_target,
        pending_call_items: Vec::new(),
        spare_frame_items: Vec::new(),
        call_record_items: Vec::new(),
        call_depth: 0,
        frame_slot_count: 0,
        frame_memory_bytes: 0,
        frame_reserved_bytes: 0,
        time_wait_place: (usize::MAX, 0),
        is_time_reached: false,
        time_reached_place: (usize::MAX, 0),
        return_value: ScriptValue::NullValue,
        file_return_value: None,
        function_switch_items: bytecode_program.function_start_items.clone(),
        named_scope_items: Vec::new(),
        kept_places: match prepared_program.place_counts {
            [0, 0, 0, 0, 0] => None,
            place_counts => Some(create_kept_places(place_counts)),
        },
        named_shape: 0,
        function_name_map: None,
        found_name_items: Vec::new(),
        next_found_index: 0,
        shown_call_place: None,
        handler_path_value: None,
        handler_message_text: None,
        #[cfg(not(nphp_runtime))]
        interpreter_key: INTERPRETER_COUNT.fetch_add(1, core::sync::atomic::Ordering::Relaxed),
        #[cfg(nphp_runtime)]
        interpreter_key: 1,
        constant_cache_items: vec![None; bytecode_program.constant_site_count as usize],
        eval_host,
        shared_world,
        outside_function_map: NameMap::default(),
        outside_name_items: Vec::new(),
        is_script_scope,
        given_slot_items: Vec::new(),
    }
}

/// How many values a call of one of nphp's own functions may have to be
/// made with no list of them ([`ScriptInterpreter::call_found`]).
const MAX_MOVED_ARGUMENTS: usize = 4;

/// A name a call by name found ([`ScriptInterpreter::found_name_items`]):
/// its length and last 8 bytes, which tell most names apart at once.
struct FoundName {
    name_tail: u64,
    name_length: usize,
    find_kind: FindKind,
    function_number: i64,
    /// The name's value: a string's bytes are shared, not copied.
    name_value: ScriptValue,
}

/// The last 8 bytes of a name as a number, or all of a shorter one: the
/// names a loop puts together often differ only at their end.
#[inline(always)]
fn read_name_tail(name_bytes: &[u8]) -> u64 {
    match name_bytes.len().checked_sub(8) {
        Some(tail_start) => u64::from_le_bytes(
            name_bytes[tail_start..]
                .try_into()
                .expect("the last 8 bytes"),
        ),
        None => {
            let mut tail_store = [0; 8];
            tail_store[..name_bytes.len()].copy_from_slice(name_bytes);
            u64::from_le_bytes(tail_store)
        }
    }
}

/// How many names found by calls by name an interpreter keeps
/// ([`ScriptInterpreter::find_kept_function`]): a few, which a loop
/// calls by turns.
const FOUND_NAME_COUNT: usize = 8;
/// The longest name [`RunInstruction::ReadByJoinedName`] puts together on
/// the stack; a longer one is joined as written.
const JOINED_NAME_SIZE: usize = 64;

/// What every interpreter of a run shares: the script's, and those that
/// run code `eval` read.
pub(crate) struct SharedWorld {
    /// The constants `define` has made.
    constant_store: ConstantStore,
    /// The files that were included, for `include_once`.
    included_store: IncludedStore,
    /// The array `get_included_files` gave last, with how many files
    /// were included then: the next call is given it again, until one
    /// more file is included.
    kept_file_list: Option<(usize, ArrayValue)>,
    /// The real paths of those that code worked out.
    path_store: PathStore,
    /// The code of those that were included again.
    included_code: IncludedCode<PreparedProgram>,
    /// The code `eval` ran, by its text and place.
    eval_code: EvalCodeStore<PreparedProgram>,
    /// The functions code from `eval` declared, by name in lower case:
    /// their program, and their index in it.
    eval_function_map: NameMap<Box<[u8]>, EvalFunction>,
    /// Whether a function of the script, or of code that arrived, may
    /// reach the script's own variables through `$GLOBALS`.
    reaches_globals: bool,
    /// How many interpreters run inside each other, for `eval` or for
    /// a call between code from `eval` and the script.
    nesting_depth: u32,
    /// How many calls of error handlers run inside each other
    /// ([`MAX_HANDLER_DEPTH`]).
    handler_depth: u32,
    /// The level of errors reported (`error_reporting`).
    #[cfg(not(nphp_runtime))]
    error_level: i64,
    /// The script's functions for warnings and for the end (epic 16,
    /// story 3); a compiled program keeps them in its memory.
    #[cfg(not(nphp_runtime))]
    handler_store: HandlerStore,
    /// The values of nphp's own settings (epic 16, story 4); a compiled
    /// program keeps them in its memory.
    #[cfg(not(nphp_runtime))]
    setting_store: SettingStore,
}

/// The values of nphp's own settings now, and how PHP's messages are
/// shown with them.
#[cfg(not(nphp_runtime))]
#[derive(Debug)]
pub(crate) struct SettingStore {
    own_values: [Option<Vec<u8>>; crate::php_settings::OWN_SETTING_COUNT],
    show_rule: ShowRule,
    /// For each of nphp's own settings, the last strings `ini_get` and
    /// `ini_set` gave or took for it, most recent first: one whose bytes
    /// are the value now is given again, shared, with no copy.
    own_text_items:
        [[Option<TextValue>; KEPT_SETTING_TEXTS]; crate::php_settings::OWN_SETTING_COUNT],
    /// The last names `ini_get`, `ini_set` and `ini_restore` took as
    /// strings, and what each names: one of nphp's own settings, or the
    /// value of one of PHP's (which never changes) or `false`.
    found_setting_items: Vec<(TextValue, FoundSetting)>,
}

/// How many strings [`SettingStore`] keeps for each of nphp's own
/// settings.
#[cfg(not(nphp_runtime))]
const KEPT_SETTING_TEXTS: usize = 2;

/// How many names [`SettingStore`] keeps.
#[cfg(not(nphp_runtime))]
const KEPT_SETTING_NAMES: usize = 8;

/// What the name of a setting names, kept by [`SettingStore`].
#[cfg(not(nphp_runtime))]
#[derive(Debug, Clone)]
enum FoundSetting {
    /// One of nphp's own settings, whose value changes.
    OwnValue(OwnSetting),
    /// What `ini_get` gives for a setting of PHP's nphp doesn't have
    /// (its built-in value, which a script can't change), or for no
    /// setting (`false`).
    FixedValue(ScriptValue),
}

#[cfg(not(nphp_runtime))]
impl SettingStore {
    /// The settings the script starts with.
    fn create_store() -> SettingStore {
        let start_settings = crate::setting_files::find_start_settings();
        SettingStore {
            own_values: start_settings.own_values.clone(),
            show_rule: find_show_rule(&start_settings.own_values),
            own_text_items: Default::default(),
            found_setting_items: Vec::new(),
        }
    }
}

/// How PHP's messages are shown with these values of nphp's settings.
#[cfg(not(nphp_runtime))]
pub(crate) fn find_show_rule(
    own_values: &[Option<Vec<u8>>; crate::php_settings::OWN_SETTING_COUNT],
) -> ShowRule {
    ShowRule {
        display_mode: crate::php_settings::find_display_mode(
            own_values[OwnSetting::DisplayErrors as usize].as_deref(),
        ),
        is_logged: own_values[OwnSetting::LogErrors as usize]
            .as_deref()
            .is_some_and(crate::php_settings::check_setting_on),
    }
}

/// The function `set_error_handler` set: its name, as the script gave
/// it (the script's own string, shared: no copy is made), the levels it is called for, and its number, as a call by name
/// finds it in the interpreter numbered `program_key` (another numbers
/// the functions code from `eval` declares its own way, and finds it by
/// its name).
#[derive(Debug, Clone)]
pub(crate) struct ErrorHandler {
    pub(crate) handler_name: TextValue,
    pub(crate) level_mask: i64,
    pub(crate) function_number: i64,
    pub(crate) program_key: usize,
}

/// The interpreters made so far: the next one's number, from 1 (0 is
/// none's). A compiled program's code from `eval` finds a handler by its
/// name ([`crate::eval_glue::read_error_handler`]).
#[cfg(not(nphp_runtime))]
static INTERPRETER_COUNT: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(1);

/// A handler's name, number and program ([`ErrorHandler`]).
#[cfg(not(nphp_runtime))]
type HandlerName = (TextValue, i64, usize);

/// A function `register_shutdown_function` set, with its values.
#[derive(Debug, Clone)]
pub(crate) struct ShutdownCall {
    pub(crate) function_name: Box<[u8]>,
    pub(crate) argument_values: Vec<ScriptValue>,
}

/// The handler of the moment and the levels handlers take (which PHP
/// keeps apart: a handler's call takes the handler away, not the levels,
/// and they start as none), those `set_error_handler` set aside
/// (`restore_error_handler` takes the last back), and the functions for
/// the end, in order.
#[cfg(not(nphp_runtime))]
#[derive(Debug, Default)]
pub(crate) struct HandlerStore {
    current_handler: Option<HandlerName>,
    level_mask: i64,
    handler_stack: Vec<(Option<HandlerName>, i64)>,
    shutdown_items: Vec<ShutdownCall>,
}

impl SharedWorld {
    pub(crate) fn create_world(
        constant_store: ConstantStore,
        included_store: IncludedStore,
        reaches_globals: bool,
    ) -> SharedWorld {
        SharedWorld {
            reaches_globals,
            constant_store,
            included_store,
            kept_file_list: None,
            path_store: PathStore::default(),
            included_code: IncludedCode::default(),
            eval_code: EvalCodeStore::default(),
            eval_function_map: NameMap::default(),
            nesting_depth: 0,
            handler_depth: 0,
            #[cfg(not(nphp_runtime))]
            error_level: crate::php_settings::find_error_level(
                crate::setting_files::find_start_settings().own_values
                    [OwnSetting::ErrorReporting as usize]
                    .as_deref(),
            ),
            #[cfg(not(nphp_runtime))]
            handler_store: HandlerStore::default(),
            #[cfg(not(nphp_runtime))]
            setting_store: SettingStore::create_store(),
        }
    }

    /// How PHP's messages are shown now (`display_errors`,
    /// `log_errors`).
    #[cfg(not(nphp_runtime))]
    pub(crate) fn read_show_rule(&self) -> ShowRule {
        self.setting_store.show_rule
    }

    #[cfg(nphp_runtime)]
    pub(crate) fn read_show_rule(&self) -> ShowRule {
        crate::program_settings::read_show_rule()
    }

    /// The value of the configuration's entry `entry_name`
    /// (`get_cfg_var`).
    #[cfg(not(nphp_runtime))]
    pub(crate) fn read_config_entry(&self, entry_name: &[u8]) -> Option<Vec<u8>> {
        crate::setting_files::find_start_settings()
            .find_entry(entry_name)
            .map(<[u8]>::to_vec)
    }

    #[cfg(nphp_runtime)]
    pub(crate) fn read_config_entry(&self, entry_name: &[u8]) -> Option<Vec<u8>> {
        crate::program_settings::read_config_entry(entry_name).map(<[u8]>::to_vec)
    }

    /// The ini file read (`php_ini_loaded_file`), and the files of the
    /// scanned folders (`php_ini_scanned_files`).
    #[cfg(not(nphp_runtime))]
    pub(crate) fn read_setting_files(&self) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
        let start_settings = crate::setting_files::find_start_settings();
        (
            start_settings
                .loaded_file
                .as_ref()
                .map(|loaded_file| loaded_file.as_bytes().to_vec()),
            start_settings
                .scanned_files
                .as_ref()
                .map(|scanned_files| scanned_files.as_bytes().to_vec()),
        )
    }

    #[cfg(nphp_runtime)]
    pub(crate) fn read_setting_files(&self) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
        (
            crate::program_settings::read_loaded_file().map(<[u8]>::to_vec),
            crate::program_settings::read_scanned_files().map(<[u8]>::to_vec),
        )
    }

    /// The handler of the moment.
    #[cfg(not(nphp_runtime))]
    pub(crate) fn read_error_handler(&self) -> Option<ErrorHandler> {
        let handler_store = &self.handler_store;
        handler_store.current_handler.as_ref().map(
            |(handler_name, function_number, program_key)| ErrorHandler {
                handler_name: handler_name.clone(),
                level_mask: handler_store.level_mask,
                function_number: *function_number,
                program_key: *program_key,
            },
        )
    }

    /// The name of the handler of the moment, as the script gave it.
    #[cfg(not(nphp_runtime))]
    pub(crate) fn read_handler_name(&self) -> Option<TextValue> {
        self.handler_store
            .current_handler
            .as_ref()
            .map(|(handler_name, ..)| handler_name.clone())
    }

    /// The levels the handler of the moment takes; none for no handler.
    #[cfg(not(nphp_runtime))]
    pub(crate) fn read_handler_levels(&self) -> Option<i64> {
        let handler_store = &self.handler_store;
        handler_store
            .current_handler
            .is_some()
            .then_some(handler_store.level_mask)
    }

    /// `set_error_handler`: makes `error_handler` the handler of the
    /// moment, with its levels (`null` keeps them), and gives the one it
    /// replaces, which it sets aside with the levels, for
    /// `restore_error_handler`. Gives `None`, changing nothing, when the
    /// memory limit leaves no room to set one aside.
    #[cfg(not(nphp_runtime))]
    pub(crate) fn push_error_handler(
        &mut self,
        error_handler: Option<ErrorHandler>,
    ) -> Option<Option<ErrorHandler>> {
        if !crate::script_memory::reserve_memory(crate::script_memory::HANDLER_ENTRY_SIZE) {
            return None;
        }
        let old_handler = self.read_error_handler();
        let handler_store = &mut self.handler_store;
        handler_store.handler_stack.push((
            handler_store.current_handler.take(),
            handler_store.level_mask,
        ));
        if let Some(error_handler) = error_handler {
            handler_store.level_mask = error_handler.level_mask;
            handler_store.current_handler = Some((
                error_handler.handler_name,
                error_handler.function_number,
                error_handler.program_key,
            ));
        }
        Some(old_handler)
    }

    /// Takes the handler away while it runs (the levels stay).
    #[cfg(not(nphp_runtime))]
    pub(crate) fn take_error_handler(&mut self) -> Option<ErrorHandler> {
        let handler_store = &mut self.handler_store;
        handler_store
            .current_handler
            .take()
            .map(
                |(handler_name, function_number, program_key)| ErrorHandler {
                    handler_name,
                    level_mask: handler_store.level_mask,
                    function_number,
                    program_key,
                },
            )
    }

    /// After the handler ran: it is set again, unless it set another.
    #[cfg(not(nphp_runtime))]
    pub(crate) fn give_back_handler(&mut self, error_handler: ErrorHandler) {
        let handler_store = &mut self.handler_store;
        if handler_store.current_handler.is_none() {
            handler_store.current_handler = Some((
                error_handler.handler_name,
                error_handler.function_number,
                error_handler.program_key,
            ));
        }
    }

    /// `restore_error_handler()`: the handler set aside last comes back,
    /// with its levels.
    #[cfg(not(nphp_runtime))]
    pub(crate) fn restore_error_handler(&mut self) {
        let handler_store = &mut self.handler_store;
        match handler_store.handler_stack.pop() {
            Some((current_handler, level_mask)) => {
                handler_store.current_handler = current_handler;
                handler_store.level_mask = level_mask;
                crate::script_memory::release_memory(crate::script_memory::HANDLER_ENTRY_SIZE);
            }
            None => handler_store.current_handler = None,
        }
    }

    #[cfg(not(nphp_runtime))]
    /// Gives false, adding none, when the memory limit leaves no room
    /// for it.
    pub(crate) fn add_shutdown_call(&mut self, shutdown_call: ShutdownCall) -> bool {
        let entry_bytes = crate::script_memory::SHUTDOWN_ENTRY_SIZE
            + crate::script_memory::SHUTDOWN_VALUE_SIZE
                * shutdown_call.argument_values.len() as u64;
        if !crate::script_memory::reserve_memory(entry_bytes) {
            return false;
        }
        self.handler_store.shutdown_items.push(shutdown_call);
        true
    }

    /// The function for the end at `call_index`, once.
    #[cfg(not(nphp_runtime))]
    pub(crate) fn take_shutdown_call(&mut self, call_index: usize) -> Option<ShutdownCall> {
        self.handler_store
            .shutdown_items
            .get_mut(call_index)
            .map(|shutdown_call| ShutdownCall {
                function_name: core::mem::take(&mut shutdown_call.function_name),
                argument_values: core::mem::take(&mut shutdown_call.argument_values),
            })
    }

    /// In a compiled program, the handler and the functions for the end
    /// are in the program's memory, which its own code reads too.
    #[cfg(nphp_runtime)]
    pub(crate) fn read_error_handler(&self) -> Option<ErrorHandler> {
        crate::eval_glue::read_error_handler()
    }

    #[cfg(nphp_runtime)]
    pub(crate) fn push_error_handler(
        &mut self,
        error_handler: Option<ErrorHandler>,
    ) -> Option<Option<ErrorHandler>> {
        let is_eval_function = error_handler.as_ref().is_some_and(|error_handler| {
            self.is_eval_name(error_handler.handler_name.find_bytes())
        });
        crate::eval_glue::push_error_handler(error_handler, is_eval_function)
    }

    #[cfg(nphp_runtime)]
    pub(crate) fn read_handler_name(&self) -> Option<TextValue> {
        crate::eval_glue::read_error_handler().map(|error_handler| error_handler.handler_name)
    }

    #[cfg(nphp_runtime)]
    pub(crate) fn read_handler_levels(&self) -> Option<i64> {
        crate::eval_glue::read_error_handler().map(|error_handler| error_handler.level_mask)
    }

    #[cfg(nphp_runtime)]
    pub(crate) fn take_error_handler(&mut self) -> Option<ErrorHandler> {
        let error_handler = crate::eval_glue::read_error_handler();
        crate::eval_glue::take_error_handler();
        error_handler
    }

    #[cfg(nphp_runtime)]
    pub(crate) fn give_back_handler(&mut self, _error_handler: ErrorHandler) {
        crate::eval_glue::give_back_handler();
    }

    #[cfg(nphp_runtime)]
    pub(crate) fn restore_error_handler(&mut self) {
        crate::eval_glue::restore_error_handler();
    }

    #[cfg(nphp_runtime)]
    /// Gives false when there is no memory for it.
    pub(crate) fn add_shutdown_call(&mut self, shutdown_call: ShutdownCall) -> bool {
        let is_eval_function = self.is_eval_name(&shutdown_call.function_name);
        crate::eval_glue::add_shutdown_call(shutdown_call, is_eval_function)
    }

    /// Whether code from `eval` declared the function this name (as the
    /// script wrote it) calls.
    #[cfg(nphp_runtime)]
    fn is_eval_name(&self, function_name: &[u8]) -> bool {
        let bare_name = function_name.strip_prefix(b"\\").unwrap_or(function_name);
        self.has_eval_function(&bare_name.to_ascii_lowercase())
    }

    /// The level of errors reported (`error_reporting`).
    #[cfg(not(nphp_runtime))]
    pub(crate) fn read_error_level(&self) -> i64 {
        self.error_level
    }

    #[cfg(not(nphp_runtime))]
    pub(crate) fn write_error_level(&mut self, error_level: i64) {
        self.error_level = error_level;
    }

    /// In a compiled program, the level is in the program's memory,
    /// which its own code reads too.
    #[cfg(nphp_runtime)]
    pub(crate) fn read_error_level(&self) -> i64 {
        crate::eval_glue::read_error_level()
    }

    #[cfg(nphp_runtime)]
    pub(crate) fn write_error_level(&mut self, error_level: i64) {
        crate::eval_glue::write_error_level(error_level);
    }

    /// Whether code from `eval` declared a function of this name (in
    /// lower case).
    pub(crate) fn has_eval_function(&self, lower_name: &[u8]) -> bool {
        self.eval_function_map.contains_key(lower_name)
    }

    /// The paths of the files included, in order.
    #[cfg_attr(not(nphp_runtime), allow(dead_code))]
    pub(crate) fn list_included_files(&self) -> Vec<Box<[u8]>> {
        self.included_store.list_paths()
    }

    /// The list [`Self::list_file_array`] keeps, while no other file was
    /// included since it was made.
    #[inline(always)]
    pub(crate) fn find_kept_files(&self) -> Option<ArrayValue> {
        match &self.kept_file_list {
            Some((kept_count, kept_list)) if *kept_count == self.included_store.count_paths() => {
                Some(kept_list.clone())
            }
            _ => None,
        }
    }

    /// `get_included_files()`: the paths of the files included, in
    /// order. `None` when there is no memory for the list.
    ///
    /// What is kept of it: the array given last, with the paths in it,
    /// until one more file is included; a script that changes the array
    /// it is given copies it first.
    pub(crate) fn list_file_array(&mut self) -> Option<ArrayValue> {
        if let Some(kept_list) = self.find_kept_files() {
            return Some(kept_list);
        }
        let path_count = self.included_store.count_paths();
        let path_items = self.included_store.list_paths();
        let mut path_list = ArrayValue::create_with_room(false, path_items.len())?;
        for path_bytes in path_items {
            add_listed_text(&mut path_list, &path_bytes).ok()?;
        }
        self.kept_file_list = Some((path_count, path_list.clone()));
        Some(path_list)
    }

    /// The names of these functions, in lower case, in the order they were
    /// declared.
    pub(crate) fn list_eval_functions(&self) -> Vec<Box<[u8]>> {
        let mut function_items: Vec<_> = self.eval_function_map.iter().collect();
        function_items.sort_unstable_by_key(|(_, eval_function)| eval_function.declared_order);
        function_items
            .into_iter()
            .map(|(lower_name, _)| lower_name.clone())
            .collect()
    }

    /// Where code from `eval` declares the function of this name (in
    /// lower case), when it did: its path and the line.
    pub(crate) fn find_eval_place(&self, lower_name: &[u8]) -> Option<(String, u32)> {
        let eval_function = self.eval_function_map.get(lower_name)?;
        find_declared_place(
            &eval_function.prepared_program.script_program,
            eval_function.function_index as usize,
        )
    }

    /// Whether code from `eval` has declared any function.
    pub(crate) fn has_any_eval_function(&self) -> bool {
        !self.eval_function_map.is_empty()
    }
}

#[cfg(not(nphp_runtime))]
impl SettingPlace for SharedWorld {
    fn read_own_value(&self, own_setting: OwnSetting) -> Option<&[u8]> {
        self.setting_store.own_values[own_setting as usize].as_deref()
    }

    fn write_own_value(&mut self, own_setting: OwnSetting, value_bytes: &[u8]) -> bool {
        copy_setting_value(
            &mut self.setting_store.own_values[own_setting as usize],
            Some(value_bytes),
        );
        self.apply_setting(own_setting);
        true
    }

    fn restore_own_value(&mut self, own_setting: OwnSetting) {
        copy_setting_value(
            &mut self.setting_store.own_values[own_setting as usize],
            crate::setting_files::find_start_settings().own_values[own_setting as usize].as_deref(),
        );
        self.apply_setting(own_setting);
    }
}

/// Gives a setting a value, in the memory it has when there is enough
/// (a script that sets a setting in each turn of a loop makes nothing).
#[cfg(not(nphp_runtime))]
fn copy_setting_value(own_value: &mut Option<Vec<u8>>, value_bytes: Option<&[u8]>) {
    match (own_value.as_mut(), value_bytes) {
        (Some(kept_bytes), Some(value_bytes)) => {
            kept_bytes.clear();
            kept_bytes.extend_from_slice(value_bytes);
        }
        (_, value_bytes) => *own_value = value_bytes.map(<[u8]>::to_vec),
    }
}

#[cfg(not(nphp_runtime))]
impl SharedWorld {
    /// What a setting's name names, from the names kept, or found and
    /// kept; `None` when there is no memory for the value of one of
    /// PHP's settings.
    fn find_named_setting(&mut self, name_text: &TextValue) -> Option<FoundSetting> {
        let name_bytes = name_text.find_bytes();
        let found_items = &mut self.setting_store.found_setting_items;
        if let Some((_, found_setting)) = found_items
            .iter()
            .find(|(kept_name, _)| kept_name.find_bytes() == name_bytes)
        {
            return Some(found_setting.clone());
        }
        let found_setting = match OwnSetting::find_own_setting(name_bytes) {
            Some(own_setting) => FoundSetting::OwnValue(own_setting),
            None => {
                FoundSetting::FixedValue(match crate::php_settings::find_php_setting(name_bytes) {
                    Some(php_setting) => ScriptValue::TextString(TextValue::create_joined(
                        php_setting.built_in_value.unwrap_or_default(),
                        b"",
                    )?),
                    None => ScriptValue::BooleanValue(false),
                })
            }
        };
        if found_items.len() == KEPT_SETTING_NAMES {
            found_items.remove(0);
        }
        found_items.push((name_text.clone(), found_setting.clone()));
        Some(found_setting)
    }

    /// The value of one of nphp's own settings as a string (`""` for
    /// `null`): one kept when its bytes are the value, else a new one,
    /// kept. `None` when there is no memory for it.
    fn read_own_text(&mut self, own_setting: OwnSetting) -> Option<TextValue> {
        let value_bytes = self.setting_store.own_values[own_setting as usize]
            .as_deref()
            .unwrap_or_default();
        let kept_texts = &mut self.setting_store.own_text_items[own_setting as usize];
        let text_index = match kept_texts.iter().position(|kept_text| {
            kept_text
                .as_ref()
                .is_some_and(|kept_text| kept_text.find_bytes() == value_bytes)
        }) {
            Some(text_index) => text_index,
            None => {
                kept_texts[KEPT_SETTING_TEXTS - 1] =
                    Some(TextValue::create_joined(value_bytes, b"")?);
                KEPT_SETTING_TEXTS - 1
            }
        };
        kept_texts[..=text_index].rotate_right(1);
        kept_texts[0].clone()
    }

    /// `ini_set` of one of nphp's own settings to a string, which is
    /// kept to be given again.
    fn write_own_text(&mut self, own_setting: OwnSetting, value_text: &TextValue) {
        self.write_own_value(own_setting, value_text.find_bytes());
        let kept_texts = &mut self.setting_store.own_text_items[own_setting as usize];
        kept_texts.rotate_right(1);
        kept_texts[0] = Some(value_text.clone());
    }
}

#[cfg(not(nphp_runtime))]
impl SharedWorld {
    /// Does what a setting's new value changes: how messages are shown,
    /// or the level of errors reported.
    fn apply_setting(&mut self, own_setting: OwnSetting) {
        let own_values = &self.setting_store.own_values;
        match own_setting {
            OwnSetting::DisplayErrors | OwnSetting::LogErrors => {
                self.setting_store.show_rule = find_show_rule(own_values);
            }
            OwnSetting::ErrorReporting => {
                self.error_level = crate::php_settings::find_error_level(
                    own_values[OwnSetting::ErrorReporting as usize].as_deref(),
                );
            }
            OwnSetting::MemoryLimit => {
                crate::script_memory::change_memory_limit(crate::php_settings::find_limit_bytes(
                    own_values[OwnSetting::MemoryLimit as usize].as_deref(),
                ));
            }
            OwnSetting::MaxExecutionTime => {
                crate::script_clock::start_time_limit(crate::script_clock::find_time_seconds(
                    own_values[OwnSetting::MaxExecutionTime as usize].as_deref(),
                ));
            }
        }
    }
}

/// In a compiled program, the settings are in the program's memory.
#[cfg(nphp_runtime)]
impl SettingPlace for SharedWorld {
    fn read_own_value(&self, own_setting: OwnSetting) -> Option<&[u8]> {
        crate::program_settings::read_own_value(own_setting)
    }

    fn write_own_value(&mut self, own_setting: OwnSetting, value_bytes: &[u8]) -> bool {
        crate::program_settings::write_own_value(own_setting, value_bytes)
    }

    fn restore_own_value(&mut self, own_setting: OwnSetting) {
        crate::program_settings::restore_own_value(own_setting);
    }
}

/// The constants `define` has made, by name.
#[cfg(not(nphp_runtime))]
#[derive(Default)]
pub(crate) struct ConstantStore {
    /// Each with its place in the order they were made.
    constant_map: NameMap<Box<[u8]>, (ScriptValue, u32)>,
}

#[cfg(not(nphp_runtime))]
impl ConstantStore {
    fn find_value(&self, name_bytes: &[u8]) -> Option<ScriptValue> {
        self.constant_map
            .get(name_bytes)
            .map(|(constant_value, _)| constant_value.clone())
    }

    /// Shows `visit_constant` each constant, in the order they were made.
    pub(crate) fn visit_constants(
        &self,
        visit_constant: ConstantVisitor<'_>,
    ) -> Result<(), ArrayFailure> {
        let mut constant_items: Vec<_> = self.constant_map.iter().collect();
        constant_items.sort_unstable_by_key(|(_, (_, constant_order))| *constant_order);
        constant_items
            .into_iter()
            .try_for_each(|(name_bytes, (constant_value, _))| {
                visit_constant(name_bytes, constant_value.clone())
            })
    }

    /// A new constant: too many stop the script.
    fn add_value(
        &mut self,
        name_bytes: &[u8],
        constant_value: ScriptValue,
    ) -> Result<(), InstructionFailure> {
        if self.constant_map.len() >= crate::value_rules::MAX_CONSTANTS {
            return Err(describe_function_failure(FunctionFailure::TooManyConstants));
        }
        let constant_order = self.constant_map.len() as u32;
        self.constant_map
            .insert(name_bytes.into(), (constant_value, constant_order));
        Ok(())
    }
}

/// In a compiled program, the program's own table of constants.
#[cfg(nphp_runtime)]
pub(crate) use crate::eval_glue::ConstantStore;

/// The files that were included, by their canonical paths.
#[cfg(not(nphp_runtime))]
#[derive(Default)]
pub(crate) struct IncludedStore {
    /// Each with its place in the order they were first included.
    included_paths: NameMap<String, u32>,
}

#[cfg(not(nphp_runtime))]
impl IncludedStore {
    /// Notes that a file is included; whether it was already.
    pub(crate) fn mark_included(&mut self, canonical_path: &str) -> bool {
        if self.included_paths.contains_key(canonical_path) {
            return true;
        }
        let path_order = self.included_paths.len() as u32;
        self.included_paths
            .insert(canonical_path.to_string(), path_order);
        false
    }

    /// How many files were included.
    pub(crate) fn count_paths(&self) -> usize {
        self.included_paths.len()
    }

    /// The files, in the order they were first included, the script first.
    pub(crate) fn list_paths(&self) -> Vec<Box<[u8]>> {
        let mut path_items: Vec<_> = self.included_paths.iter().collect();
        path_items.sort_unstable_by_key(|(_, path_order)| **path_order);
        path_items
            .into_iter()
            .map(|(canonical_path, _)| canonical_path.as_bytes().into())
            .collect()
    }

    pub(crate) fn is_included(&self, canonical_path: &str) -> bool {
        self.included_paths.contains_key(canonical_path)
    }
}

/// In a compiled program, the program's own marks for the files it
/// carries, then the others.
#[cfg(nphp_runtime)]
pub(crate) use crate::eval_glue::IncludedStore;

/// How deep `eval`, and calls between code from `eval` and the script,
/// may nest.
const MAX_EVAL_DEPTH: u32 = 64;

/// The numbers from which a call by name reaches a function the
/// program doesn't have: one that code from `eval` declared, or one of
/// the program that runs the `eval` (by the index of its name in
/// `outside_name_items`).
const OUTSIDE_FUNCTION_BASE: i64 = 1 << 40;

/// Where an interpreter writes what the script prints.
enum OutputTarget<'run> {
    /// The script's own output.
    OutputSink(&'run mut dyn OutputWrite),
    /// What code from `eval` printed, until it goes to the interpreter
    /// that runs the `eval`: when that code ends, or calls back.
    OutputBuffer(Vec<u8>),
}

/// The interpreter that runs code from `eval` (or calls one of its
/// functions), as that code sees it.
pub(crate) trait EvalHost {
    /// Prints what the code printed.
    fn write_host_output(&mut self, output_bytes: &[u8]) -> Result<(), RunStop>;
    /// Whether a function of this name (in lower case) can be called.
    fn find_host_function(&mut self, lower_name: &[u8]) -> bool;
    /// The parameter of that function named `parameter_name`, by its place
    /// in the list.
    fn find_host_parameter(&mut self, lower_name: &[u8], parameter_name: &[u8]) -> Option<usize>;
    /// Where a function of the script is declared: a real path and a
    /// line; `None` for one of PHP's own.
    fn find_host_place(&mut self, lower_name: &[u8]) -> Option<(String, u32)>;
    /// Calls the function of this name (in lower case). A parameter left
    /// out before one given by name has [`ScriptValue::NoValue`].
    fn call_host_function(
        &mut self,
        lower_name: &[u8],
        argument_values: Vec<ScriptValue>,
    ) -> Result<ScriptValue, InstructionFailure>;
    /// Puts the variables of the scope that runs the code into
    /// `slot_cells`, by slot ([`ScriptValue::NoValue`] for none yet): those
    /// in `shared_slots`, or all of them. They come back when the code
    /// ends ([`EvalHost::give_scope_slots`]).
    fn take_scope_slots(
        &mut self,
        shared_slots: Option<&[u32]>,
        slot_cells: &mut [ScriptValue],
    ) -> Result<(), InstructionFailure>;
    /// Gives the scope the values the code left in those variables.
    fn give_scope_slots(
        &mut self,
        shared_slots: Option<&[u32]>,
        slot_cells: &mut [ScriptValue],
    ) -> Result<(), InstructionFailure>;
    /// The variables the scope made by name, for code that can reach any
    /// of them: it gives back those it leaves.
    fn take_named_values(&mut self) -> Result<NamedValues, InstructionFailure>;
    /// The one of them named `variable_name`, which the code gives back.
    fn take_named_value(
        &mut self,
        variable_name: &[u8],
    ) -> Result<Option<ScriptValue>, InstructionFailure>;
    /// Whether the scope that runs the code is the script's own.
    fn is_script_running(&self) -> bool;
    /// Gives the script's own scope, which runs the code, what the code
    /// left in the variables made by name, and those it made, while a
    /// function of the script runs: it may look at them through
    /// `$GLOBALS`.
    fn give_script_names(
        &mut self,
        left_values: Option<NamedValues>,
        made_values: NamedPairs,
    ) -> Result<(), InstructionFailure>;
    /// `$GLOBALS[<name>]`: a copy of the value of the script's own variable
    /// of this name, or with `is_taken` the array it had, with `[]` left
    /// there; `None` when it has none.
    fn read_global_value(
        &mut self,
        variable_name: &[u8],
        is_taken: bool,
    ) -> Result<Option<ScriptValue>, InstructionFailure>;
    /// `$GLOBALS[<name>] = <value>`; [`ScriptValue::NoValue`] for `unset`.
    fn write_global_value(
        &mut self,
        variable_name: &[u8],
        new_value: ScriptValue,
    ) -> Result<(), InstructionFailure>;
    /// `$GLOBALS`: the script's own variables that have a value.
    fn list_global_values(&mut self) -> Result<NamedPairs, InstructionFailure>;
    /// Shows `add_name` the names of the script's functions that are
    /// declared, in lower case, in order.
    fn list_host_functions(&mut self, add_name: &mut dyn FnMut(&[u8]));
}

/// A function code from `eval` declared: its program, its index in it,
/// and its place in the order they were declared.
struct EvalFunction {
    prepared_program: Rc<PreparedProgram>,
    function_index: u32,
    declared_order: u32,
}

/// Where one of the script's own variables is, for an interpreter that
/// runs its code or a function's.
enum GlobalPlace<'cell> {
    /// Here, with a value or [`ScriptValue::NoValue`].
    FoundCell(&'cell mut ScriptValue),
    /// The scope is here, and has none of that name.
    MissingName,
    /// Where the interpreter's host says.
    HostScope,
}

/// The value of a variable, or with `is_taken` the array it has, `[]` left
/// in its place; `None` when it has none.
fn copy_or_take(variable_cell: &mut ScriptValue, is_taken: bool) -> Option<ScriptValue> {
    match variable_cell {
        ScriptValue::NoValue => None,
        ScriptValue::ArrayItems(array_value) if is_taken => {
            Some(ScriptValue::ArrayItems(core::mem::take(array_value)))
        }
        _ => Some(variable_cell.clone()),
    }
}

/// The variables of the frame that runs, for `compact` and `extract`.
struct FrameScope<'scope, 'run> {
    script_interpreter: &'scope mut ScriptInterpreter<'run>,
    frame_index: u32,
    /// The names of the frame's variables, found once.
    frame_names: &'run Rc<ScopeNames>,
}

impl<'scope, 'run> FrameScope<'scope, 'run> {
    /// The variables of the frame `frame_index` of the code that runs.
    fn find_scope(
        script_interpreter: &'scope mut ScriptInterpreter<'run>,
        frame_index: u32,
    ) -> FrameScope<'scope, 'run> {
        let frame_names = script_interpreter.find_frame_names(frame_index);
        FrameScope {
            script_interpreter,
            frame_index,
            frame_names,
        }
    }
}

impl ScopeVariables for FrameScope<'_, '_> {
    type JoinedName = Vec<u8>;

    fn find_state(&mut self, name_bytes: &[u8]) -> Result<VariableState, ScopeFailure> {
        check_scope_name(name_bytes, false)?;
        let interpreter = &*self.script_interpreter;
        if let Some(variable_slot) = interpreter
            .find_frame_names(self.frame_index)
            .find_slot_by_bytes(name_bytes)
        {
            return Ok(match interpreter.slot_cells[variable_slot as usize] {
                ScriptValue::NoValue => VariableState::NoValue,
                _ => VariableState::HasValue,
            });
        }
        // `unset` leaves nothing of one made by name.
        Ok(match self.copy_script_value(name_bytes) {
            Some(_) => VariableState::HasValue,
            None => VariableState::MissingName,
        })
    }

    fn copy_value(&mut self, name_bytes: &[u8]) -> Result<Option<ItemValue>, ScopeFailure> {
        check_scope_name(name_bytes, false)?;
        self.copy_script_value(name_bytes)
            .map(|script_value| create_item(script_value).ok_or(ScopeFailure::MemoryShortage))
            .transpose()
    }

    fn write_value(
        &mut self,
        name_bytes: &[u8],
        item_value: &ItemValue,
    ) -> Result<(), ScopeFailure> {
        check_scope_name(name_bytes, true)?;
        let new_value = read_item(item_value).ok_or(ScopeFailure::MemoryShortage)?;
        self.script_interpreter
            .write_named_value(name_bytes, self.frame_index, new_value)
            .map_err(|_| ScopeFailure::NameFailed(NameFailure::TooManyNames))
    }

    fn join_name(name_parts: [&[u8]; 3]) -> Result<Vec<u8>, ScopeFailure> {
        Ok(name_parts.concat())
    }

    fn find_named_place(&mut self, name_bytes: &[u8]) -> Option<usize> {
        let frame_names = self.frame_names;
        let variable_slot = frame_names.find_slot_by_bytes(name_bytes)? as usize;
        frame_names
            .has_plain_name(variable_slot, [&[], &[], name_bytes])
            .then_some(variable_slot)
    }

    #[inline(always)]
    fn find_scope_mark(&self) -> usize {
        Rc::as_ptr(self.frame_names) as usize
    }

    #[inline(always)]
    fn check_place_name(&self, variable_place: usize, name_parts: [&[u8]; 3]) -> bool {
        self.frame_names.has_plain_name(variable_place, name_parts)
    }

    #[inline(always)]
    fn has_place_value(&self, variable_place: usize) -> bool {
        !matches!(
            self.script_interpreter.slot_cells[variable_place],
            ScriptValue::NoValue
        )
    }

    #[inline(always)]
    fn write_place(
        &mut self,
        variable_place: usize,
        item_value: &ItemValue,
    ) -> Result<(), ScopeFailure> {
        let new_value = read_item(item_value).ok_or(ScopeFailure::MemoryShortage)?;
        self.script_interpreter
            .write_slot(variable_place as u32, new_value);
        Ok(())
    }
}

impl FrameScope<'_, '_> {
    fn copy_script_value(&self, name_bytes: &[u8]) -> Option<ScriptValue> {
        self.script_interpreter
            .find_named_value(name_bytes, self.frame_index)
            .ok()
            .flatten()
    }
}

/// `get_defined_vars()` from the array of a function's names
/// (`find_name_template` of the bytecode): a copy with each variable's
/// value in its place; `None` when a variable has no value.
fn fill_name_template(
    name_template: &ArrayValue,
    frame_cells: &[ScriptValue],
) -> Option<ArrayValue> {
    let variable_cells = frame_cells.get(..name_template.find_view().count_places())?;
    if variable_cells
        .iter()
        .any(|variable_cell| matches!(variable_cell, ScriptValue::NoValue))
    {
        return None;
    }
    let mut listed_array = name_template.clone();
    for (place_index, variable_cell) in variable_cells.iter().enumerate() {
        listed_array
            .replace_item(place_index, create_item(variable_cell.clone())?)
            .ok()?;
    }
    Some(listed_array)
}

/// The script's functions, by name in lower case.
type FunctionNames = crate::scope_names::NamedItems<i64>;

/// Variables made by name (`$$name = ...`).
pub(crate) type NamedValues = crate::scope_names::NamedItems<ScriptValue>;

/// Names, each with a value, in order.
pub(crate) type NamedPairs = Vec<(Box<[u8]>, ScriptValue)>;

/// Takes a constant's name and value.
type ConstantVisitor<'visit> =
    &'visit mut dyn FnMut(&[u8], ScriptValue) -> Result<(), ArrayFailure>;

/// A call with too few values for its function's parameters, as the
/// function's own program describes it (a function code from `eval`
/// declared is called from another program).
#[derive(Debug)]
pub(crate) struct FewArguments {
    pub(crate) function_name: String,
    /// Too few values, or fewer than the parameters with no default value.
    pub(crate) call_failure: CallFailure,
    /// How many values the call has, and how many the function needs.
    pub(crate) count_pair: (u32, u32),
    /// The parameter the call left out before one it gave a value by name,
    /// counted from 1, and its name; `None` when it only gave too few.
    pub(crate) missing_parameter: Option<(u32, String)>,
    /// Where the first parameter with no value is: a real path and a line.
    pub(crate) declared_place: Option<(String, u32)>,
    /// The frame of the call.
    pub(crate) call_frame: String,
}

impl FewArguments {
    /// PHP's message, with `place_mark` for the place of the call, which
    /// the compiled code knows.
    #[cfg(nphp_runtime)]
    pub(crate) fn create_marked_message(&self, place_mark: char) -> String {
        if self.missing_parameter.is_some() {
            return self.create_message(None);
        }
        let mut error_message = String::from("Too few arguments to function ");
        let _ = crate::php_messages::write_lossy_path(
            self.function_name.as_bytes(),
            &mut error_message,
        );
        let (argument_count, required_count) = self.count_pair;
        let _ = core::fmt::Write::write_fmt(
            &mut error_message,
            format_args!(
                "(), {argument_count} passed in {place_mark}{}{required_count} expected",
                self.call_failure.find_count_words()
            ),
        );
        error_message
    }

    /// PHP's message, with the place of the call (`other_place`), if it has
    /// one.
    pub(crate) fn create_message(&self, other_place: Option<(&str, u32)>) -> String {
        let Some((argument_number, parameter_name)) = &self.missing_parameter else {
            return self.call_failure.create_message(
                &self.function_name,
                self.count_pair,
                other_place,
            );
        };
        let mut error_message = String::new();
        let _ = write_missing_argument(
            self.function_name.as_bytes(),
            *argument_number,
            parameter_name.as_bytes(),
            &mut error_message,
        );
        error_message
    }
}

/// Why an instruction failed, found again on the slow path to build the
/// message.
#[derive(Debug)]
pub(crate) enum InstructionFailure {
    /// An operand (0 or 1) is a variable with no value.
    UnsetOperand(usize),
    /// The variable of `++` or `--` has no value.
    UnsetStep,
    /// This part of a string is NAN, which PHP warns about.
    WarnedPart(usize),
    /// PHP would stop, or warn and go on.
    OperationFailed(OperationFailure),
    /// The output failed, or an included file or a called function
    /// stopped: already a [`RunStop`].
    RunStopped(RunStop),
    /// A call that can't be made.
    CallFailed(CallFailure),
    /// Not a failure: a call is ready, and the function's block (this
    /// one) runs next, in the same loop.
    EnterFunction(usize),
    /// A failure of nphp's own limits whose message is known already,
    /// at the instruction's line.
    DescribedFailure(String),
    /// An error PHP throws, or a fatal error.
    ThrownError(Box<ThrownError>),
    /// Too few values for a function's parameters.
    TooFewArguments(Box<FewArguments>),
    /// Not a failure: the instruction is done, and PHP's warnings for it
    /// wait to be printed with its place; then the run goes on at this
    /// index (`usize::MAX`: the one the loop has).
    Noticed(usize),
    /// `exit`: the script ends, with this exit status when it gives one,
    /// once the warnings waiting and this text are printed.
    ExitCalled(Box<(Option<u8>, Vec<u8>)>),
    /// A failure after PHP's warnings for it, by level.
    WarnedFirst(Box<(Vec<(i64, String)>, InstructionFailure)>),
    /// `trigger_error(message, E_USER_ERROR)`: the error handler may
    /// take it, and the script goes on; otherwise it ends the script.
    UserFatal(Box<ThrownError>),
    /// A call that gives values by name left one out: PHP finds it at the
    /// line of its last value.
    FailedLast(Box<InstructionFailure>),
}

impl From<OperationFailure> for InstructionFailure {
    fn from(operation_failure: OperationFailure) -> InstructionFailure {
        InstructionFailure::OperationFailed(operation_failure)
    }
}

/// A failure PHP throws (or ends the script with), or one of nphp's
/// limits.
fn describe_failure(
    thrown_class: Option<Option<ThrownClass>>,
    error_message: String,
    call_frame: Option<String>,
) -> InstructionFailure {
    match thrown_class {
        Some(thrown_class) => InstructionFailure::ThrownError(Box::new(ThrownError {
            thrown_class,
            error_message,
            call_frame,
            error_place: None,
        })),
        None => InstructionFailure::DescribedFailure(error_message),
    }
}

/// The failure of a call of PHP's function `function_name` with these
/// values: the frame of the call goes with it.
fn fail_function_call(
    function_failure: FunctionFailure<'_>,
    function_name: &str,
    argument_values: &[ScriptValue],
) -> InstructionFailure {
    let mut error_message = String::new();
    let _ = function_failure.write_message(&mut error_message);
    let call_frame = create_call_frame(function_name, argument_values);
    describe_failure(
        function_failure.find_thrown_class().map(Some),
        error_message,
        Some(call_frame),
    )
}

/// The values of an array, in order.
fn list_values(array_view: crate::array_blocks::ArrayView<'_>) -> Vec<ScriptValue> {
    (0..array_view.count_places())
        .filter_map(|place_index| array_view.find_place_value(place_index))
        .filter_map(read_item)
        .collect()
}

/// PHP's TypeError for `next` and the others of a value that is no array.
#[cold]
fn refuse_pointer_value(pointer_use: PointerUse, given_value: &ScriptValue) -> InstructionFailure {
    let spot_failure = pointer_use.refuse_value(view_argument(given_value));
    fail_function_call(
        FunctionFailure::OperationFailed(spot_failure),
        pointer_use.find_spot().function_name,
        core::slice::from_ref(given_value),
    )
}

/// A call of one of nphp's own functions as a stack trace shows it, with
/// the values `...$args` took by name after the others.
fn describe_named_call(
    function_number: i64,
    argument_values: &[ScriptValue],
    (named_values, argument_names): (&[(usize, ScriptValue)], &[String]),
) -> String {
    let mut shown_values = argument_values.to_vec();
    let mut shown_names = Vec::with_capacity(named_values.len());
    for (name_index, named_value) in named_values {
        shown_values.push(named_value.clone());
        shown_names.push(argument_names[*name_index].clone());
    }
    create_named_frame(
        find_own_name(function_number).unwrap_or("?"),
        &shown_values,
        &shown_names,
    )
}

/// What `set_error_handler` and `get_error_handler` give: the handler's
/// name, or `null`.
fn view_handler(error_handler: Option<ErrorHandler>) -> ScriptValue {
    match error_handler {
        Some(error_handler) => ScriptValue::TextString(error_handler.handler_name),
        None => ScriptValue::NullValue,
    }
}

/// A failure of PHP's function `function_name` that has no frame yet
/// gets the frame of its call, with these values.
fn add_call_frame(
    instruction_failure: InstructionFailure,
    function_name: &str,
    argument_values: &[ScriptValue],
) -> InstructionFailure {
    match instruction_failure {
        InstructionFailure::ThrownError(mut thrown_error) if thrown_error.call_frame.is_none() => {
            thrown_error.call_frame = Some(create_call_frame(function_name, argument_values));
            InstructionFailure::ThrownError(thrown_error)
        }
        // A fatal error (the memory limit) inside the function: PHP shows
        // its call too.
        InstructionFailure::OperationFailed(operation_failure)
            if operation_failure.is_fatal() && operation_failure.find_thrown_class().is_none() =>
        {
            let mut error_message = String::new();
            let _ = operation_failure.write_message(&mut error_message);
            InstructionFailure::ThrownError(Box::new(ThrownError {
                thrown_class: None,
                error_message,
                call_frame: Some(create_call_frame(function_name, argument_values)),
                error_place: None,
            }))
        }
        instruction_failure => instruction_failure,
    }
}

/// A call as a stack trace shows it: `name(1, 'a')`.
fn create_call_frame(function_name: &str, argument_values: &[ScriptValue]) -> String {
    let mut call_frame = String::new();
    let _ = write_call_frame(
        function_name.as_bytes(),
        argument_values.iter().filter_map(view_value),
        &mut call_frame,
    );
    call_frame
}

/// The same, of a call whose last values have these names:
/// `name(1, size: 'a')`.
fn create_named_frame(
    function_name: &str,
    argument_values: &[ScriptValue],
    argument_names: &[String],
) -> String {
    let mut call_frame = String::new();
    let _ = write_named_frame(
        function_name.as_bytes(),
        argument_values
            .iter()
            .map(|argument_value| view_value(argument_value).unwrap_or(ValueView::NullValue)),
        argument_values.len() - argument_names.len(),
        |name_index| argument_names[name_index].as_bytes(),
        &mut call_frame,
    );
    call_frame
}

/// The bytes of a slot, for [`FRAME_MEMORY_SIZE`]: the size of a
/// [`ScriptValue`], as compiler mode's cells.
const SLOT_SIZE: u64 = 16;
/// The memory the memory limit counts for a call's frame of
/// `slot_count` slots, as PHP's: its header and its slots.
fn find_frame_bytes(slot_count: usize) -> u64 {
    crate::script_memory::CALL_FRAME_SIZE + SLOT_SIZE * slot_count as u64
}

/// Counts frames up to `needed_bytes` with what is counted ahead
/// (`reserved_bytes`), and a batch more when the limit leaves room: the
/// bytes it counted, or PHP's fatal error when they pass the memory
/// limit.
#[cold]
#[inline(never)]
fn reserve_frame_batch(needed_bytes: u64, reserved_bytes: u64) -> Result<u64, InstructionFailure> {
    if let Some(taken_bytes) = crate::script_memory::reserve_memory_ahead(
        needed_bytes - reserved_bytes,
        crate::script_memory::SPARE_MEMORY_SIZE,
        crate::script_memory::CALL_FRAME_SIZE,
    ) {
        return Ok(taken_bytes);
    }
    // The same words as compiler mode, whose calls take the stack: the
    // call's header is what didn't fit.
    let limit_bytes = crate::script_memory::take_memory_shortage().map_or(
        crate::script_memory::find_memory_limit(),
        |(limit_bytes, _)| limit_bytes,
    );
    Err(InstructionFailure::OperationFailed(
        OperationFailure::MemoryExhausted(limit_bytes, crate::script_memory::CALL_FRAME_SIZE),
    ))
}

/// The place a wait for the time limit's stop takes when any next step
/// with a line will do ([`ScriptInterpreter::find_time_failure`]).
const ANY_STOP_PLACE: (usize, usize) = (usize::MAX, usize::MAX);

/// Whether `run_instruction` tests a loop's condition.
fn check_loop_test(run_instruction: &RunInstruction) -> bool {
    matches!(
        run_instruction,
        RunInstruction::JumpIfBelow { .. }
            | RunInstruction::JumpCompareNumber { .. }
            | RunInstruction::JumpCompareLoopEnd { .. }
            | RunInstruction::ModuloTwiceJump { .. }
            | RunInstruction::ModuloCompareJump { .. }
            | RunInstruction::IncrementJumpIfBelow { .. }
            | RunInstruction::JumpIfSlot { .. }
            | RunInstruction::JumpCompareSlots { .. }
            | RunInstruction::JumpCompareText { .. }
            | RunInstruction::IncrementJumpSlots { .. }
            | RunInstruction::JumpTwice { .. }
            | RunInstruction::JumpLoopEnd { .. }
            | RunInstruction::JumpTwiceLoopEnd { .. }
            | RunInstruction::CountLoop { .. }
            | RunInstruction::GeneralStep(
                CodeInstruction::JumpIfCompare { .. }
                    | CodeInstruction::JumpIfValue { .. }
                    | CodeInstruction::JumpIfLess { .. }
            )
    )
}

/// How many frames of calls that ended are kept to be used again: enough
/// for calls in loops, not the memory of a deep recursion.
const MAX_SPARE_FRAMES: usize = 256;

/// Why [`ScriptInterpreter::run_instructions`] stopped running a block.
enum BlockExit {
    /// The block ended, or a general `return` ended it (its value waits in
    /// `return_value`).
    BlockEnded,
    /// A call's function (this block) runs next; its record is on top.
    FunctionEntered(usize),
}

/// Where a variable found by name is: a slot of the frame that runs, or
/// the variable at an index of the short list of those its scope made by
/// name.
#[derive(Clone, Copy)]
enum VariablePlace {
    FrameSlot(u32),
    NamedItem(u32),
}

/// What a [`NamedPlace`] is kept for: a name of up to 16 bytes, its first
/// and last 8 (each the whole name when shorter, the rest 0), or the
/// whole number on the right of `'<text>' . $number`, which is all a
/// [`RunInstruction::ReadByJoinedName`]'s name needs.
#[derive(Clone, Copy, PartialEq, Eq)]
struct PlaceKey {
    name_head: u64,
    name_tail: u64,
    /// The name's length; [`PlaceKey::NUMBER_LENGTH`] for a number.
    name_length: u32,
}

impl PlaceKey {
    /// The length of the key of a number.
    const NUMBER_LENGTH: u32 = u32::MAX;

    /// The key of a name; `None` for an empty name or one past 16 bytes,
    /// which no place is kept for.
    #[inline(always)]
    fn create_key(name_bytes: &[u8]) -> Option<PlaceKey> {
        let name_length = name_bytes.len();
        let (name_head, name_tail) = match name_length {
            1..=8 => {
                let mut head_bytes = [0u8; 8];
                head_bytes[..name_length].copy_from_slice(name_bytes);
                (u64::from_le_bytes(head_bytes), 0)
            }
            9..=16 => (
                u64::from_le_bytes(name_bytes[..8].try_into().expect("8 bytes")),
                u64::from_le_bytes(name_bytes[name_length - 8..].try_into().expect("8 bytes")),
            ),
            _ => return None,
        };
        Some(PlaceKey {
            name_head,
            name_tail,
            name_length: name_length as u32,
        })
    }

    /// The key of the number on the right of a joined name.
    #[inline(always)]
    fn create_number_key(right_number: i64) -> PlaceKey {
        PlaceKey {
            name_head: right_number as u64,
            name_tail: 0,
            name_length: PlaceKey::NUMBER_LENGTH,
        }
    }
}

/// A place one step found, for the name of its key, while the variables
/// made by name had the shape `named_shape` and the call was at
/// `call_depth`.
#[derive(Clone, Copy)]
struct NamedPlace {
    place_key: PlaceKey,
    named_shape: u64,
    call_depth: u32,
    variable_place: VariablePlace,
}

/// How many elements a step that calls `extract` keeps the variables
/// of.
const EXTRACT_PLACE_COUNT: usize = 8;

/// Where the first [`EXTRACT_PLACE_COUNT`] elements of the array one step
/// that calls `extract` the quick way was given last go, each by its
/// place in the array: its key and the slot of its variable. A step is
/// of one frame's code, with one prefix, so what a key leads to there
/// never changes; the list holds a use of each key, so a key is the same
/// string as long as it is the same in memory. About 130 bytes a step,
/// and the keys, which are the script's own.
#[derive(Clone, Default)]
struct ExtractPlaceList {
    entry_items: [Option<(KeyText, u16)>; EXTRACT_PLACE_COUNT],
}

impl ExtractPlaceList {
    /// The slot each place of the array goes to, when it is a table with
    /// a value in every place, whose keys are each the one kept for its
    /// place, and none goes to `own_slot`, the array's.
    #[inline(always)]
    fn find_places(
        &self,
        array_view: ArrayView<'_>,
        own_slot: u32,
    ) -> Option<[u16; EXTRACT_PLACE_COUNT]> {
        let place_count = array_view.count_places();
        if place_count > EXTRACT_PLACE_COUNT {
            return None;
        }
        let mut slot_items = [0; EXTRACT_PLACE_COUNT];
        for (place_index, slot_item) in slot_items.iter_mut().enumerate().take(place_count) {
            let (kept_key, variable_slot) = self.entry_items[place_index].as_ref()?;
            let (_, place_key) = array_view.find_keyed_value(place_index)?;
            if !is_same_key_block(kept_key, place_key) || u32::from(*variable_slot) == own_slot {
                return None;
            }
            *slot_item = *variable_slot;
        }
        Some(slot_items)
    }
}

/// What the steps that work out a name found for their last names, each
/// by its `place_index` (since improvement 15.2).
struct KeptPlaces {
    /// Of each step that finds a variable by name.
    named_place_items: Vec<NamedPlaceList>,
    /// Of each step that finds a function by name.
    found_place_items: Vec<FoundPlaceList>,
    /// Of each step that reads a constant by name.
    constant_place_items: Vec<ConstantPlaceList>,
    /// Of each call whose last values have names, by its `named_index`:
    /// where they go in the function it called last (since epic 19). A
    /// function's parameters never change.
    argument_place_items: Vec<Option<NamedPlaces>>,
    /// Of each step that calls `extract` the quick way.
    extract_place_items: Vec<ExtractPlaceList>,
}

/// Empty lists for as many steps as [`PreparedProgram::place_counts`]
/// says.
#[cold]
#[inline(never)]
fn create_kept_places(
    [
        named_place_count,
        found_place_count,
        constant_place_count,
        named_call_count,
        extract_place_count,
    ]: [usize; 5],
) -> Box<KeptPlaces> {
    Box::new(KeptPlaces {
        named_place_items: vec![NamedPlaceList::default(); named_place_count],
        found_place_items: vec![FoundPlaceList::default(); found_place_count],
        constant_place_items: vec![ConstantPlaceList::default(); constant_place_count],
        argument_place_items: vec![None; named_call_count],
        extract_place_items: vec![ExtractPlaceList::default(); extract_place_count],
    })
}

/// How many places a step keeps.
const NAMED_PLACE_COUNT: usize = 4;

/// The functions one step that finds a function by name (`$name()`,
/// `call_user_func`) found for its last [`NAMED_PLACE_COUNT`] names, each
/// of 1 to 16 bytes (since improvement 15.2); a fifth takes the oldest's
/// place. A name, once a function's, stays that function's: no function
/// is ever taken away. In about 160 bytes a step.
#[derive(Clone, Copy, Default)]
struct FoundPlaceList {
    found_items: [Option<(PlaceKey, i64)>; NAMED_PLACE_COUNT],
    next_index: usize,
}

impl FoundPlaceList {
    /// The number of the function kept for `place_key`.
    #[inline(always)]
    fn find_function(&self, place_key: PlaceKey) -> Option<i64> {
        self.found_items
            .iter()
            .flatten()
            .find_map(|&(found_key, function_number)| {
                (found_key == place_key).then_some(function_number)
            })
    }

    /// Keeps a function found, in place of the oldest when the list is
    /// full.
    fn keep_function(&mut self, place_key: PlaceKey, function_number: i64) {
        self.found_items[self.next_index % NAMED_PLACE_COUNT] = Some((place_key, function_number));
        self.next_index = (self.next_index + 1) % NAMED_PLACE_COUNT;
    }
}

/// How many values a [`ConstantPlaceList`] keeps.
const CONSTANT_PLACE_COUNT: usize = 16;

/// What one step that reads a constant by name (`defined($name)`,
/// `constant('LIMIT_' . $number)`) found (since improvement 15.2): `true`
/// for `defined`, the value for `constant`, each in the place its key's
/// hash gives among [`CONSTANT_PLACE_COUNT`], over the one there before.
/// A constant, once made, is never taken away or changed, so what the
/// step found stays right; a name no constant has is not kept. In about
/// 800 bytes a step.
#[derive(Clone, Default)]
struct ConstantPlaceList {
    value_items: [Option<(PlaceKey, ScriptValue)>; CONSTANT_PLACE_COUNT],
}

impl ConstantPlaceList {
    /// The place of a key.
    #[inline(always)]
    fn find_index(place_key: PlaceKey) -> usize {
        let mixed_bits = place_key
            .name_head
            .wrapping_add(place_key.name_tail.rotate_left(17))
            .wrapping_add(u64::from(place_key.name_length))
            .wrapping_mul(0x9E37_79B9_7F4A_7C15);
        (mixed_bits >> 60) as usize % CONSTANT_PLACE_COUNT
    }

    /// The value kept for `place_key`.
    #[inline(always)]
    fn find_value(&self, place_key: PlaceKey) -> Option<&ScriptValue> {
        match &self.value_items[ConstantPlaceList::find_index(place_key)] {
            Some((found_key, found_value)) if *found_key == place_key => Some(found_value),
            _ => None,
        }
    }

    /// Keeps a value found, over the one in its place.
    fn keep_value(&mut self, place_key: PlaceKey, found_value: ScriptValue) {
        self.value_items[ConstantPlaceList::find_index(place_key)] = Some((place_key, found_value));
    }
}

/// The places one step that finds a variable by name found for its last
/// [`NAMED_PLACE_COUNT`] names (since improvement 15.2); a fifth takes the
/// oldest's place. A place is used only while the variables made by
/// name keep the shape they had and the call is as deep, so it is the
/// place a search would find; in about 200 bytes a step.
#[derive(Clone, Copy)]
struct NamedPlaceList {
    place_items: [Option<NamedPlace>; NAMED_PLACE_COUNT],
    next_index: usize,
}

impl Default for NamedPlaceList {
    fn default() -> NamedPlaceList {
        NamedPlaceList {
            place_items: [None; NAMED_PLACE_COUNT],
            next_index: 0,
        }
    }
}

impl NamedPlaceList {
    /// The place kept for `place_key`, if it was found in this shape at
    /// this depth.
    #[inline(always)]
    fn find_place(
        &self,
        place_key: PlaceKey,
        named_shape: u64,
        call_depth: u32,
    ) -> Option<VariablePlace> {
        self.place_items.iter().flatten().find_map(|named_place| {
            (named_place.place_key == place_key
                && named_place.named_shape == named_shape
                && named_place.call_depth == call_depth)
                .then_some(named_place.variable_place)
        })
    }

    /// Keeps a place found, in place of the oldest when the list is full.
    #[inline(always)]
    fn keep_place(
        &mut self,
        place_key: PlaceKey,
        named_shape: u64,
        call_depth: u32,
        variable_place: VariablePlace,
    ) {
        self.place_items[self.next_index] = Some(NamedPlace {
            place_key,
            named_shape,
            call_depth,
            variable_place,
        });
        self.next_index = (self.next_index + 1) % NAMED_PLACE_COUNT;
    }
}

/// The variables a scope made by name that are not among its slots
/// (`$$name = ...`), for the call at `call_depth` (0: the script's own
/// scope).
struct NamedScope {
    call_depth: u32,
    variable_map: NamedValues,
}

/// The longest name [`CopiedName`] keeps with no memory of its own.
const SHORT_NAME_LENGTH: usize = 40;

/// The text of a value used as a variable's name, copied out of it: a
/// short one, as most are, takes no memory, though it is read each time.
enum CopiedName {
    ShortName([u8; SHORT_NAME_LENGTH], u8),
    LongName(Vec<u8>),
}

impl CopiedName {
    fn view_bytes(&self) -> &[u8] {
        match self {
            CopiedName::ShortName(name_store, name_length) => &name_store[..*name_length as usize],
            CopiedName::LongName(name_bytes) => name_bytes,
        }
    }
}

/// The text of a value used as a variable's name, as `echo` prints it.
fn find_name_bytes(name_view: ValueView<'_>, notice_list: &NoticeList) -> CopiedName {
    let mut value_buffer = ValueBuffer::default();
    let name_bytes = format_value(name_view, &mut value_buffer, notice_list);
    if name_bytes.len() > SHORT_NAME_LENGTH {
        return CopiedName::LongName(name_bytes.to_vec());
    }
    let mut name_store = [0; SHORT_NAME_LENGTH];
    name_store[..name_bytes.len()].copy_from_slice(name_bytes);
    CopiedName::ShortName(name_store, name_bytes.len() as u8)
}

/// `rand(min, max)`'s values, as whole numbers.
fn convert_random_bounds(
    minimum_view: ValueView<'_>,
    maximum_view: ValueView<'_>,
    notice_list: &NoticeList,
) -> Result<(i64, i64), InstructionFailure> {
    let fail_random = |operation_failure: OperationFailure| {
        let mut error_message = String::new();
        let _ = operation_failure.write_message(&mut error_message);
        let mut call_frame = String::from("rand(");
        let _ = write_trace_value(minimum_view, &mut call_frame);
        call_frame.push_str(", ");
        let _ = write_trace_value(maximum_view, &mut call_frame);
        call_frame.push(')');
        describe_failure(
            operation_failure.find_thrown_class().map(Some),
            error_message,
            Some(call_frame),
        )
    };
    let minimum_spot = ArgumentSpot {
        function_name: "rand",
        argument_number: 1,
        parameter_name: "min",
    };
    let maximum_spot = ArgumentSpot {
        function_name: "rand",
        argument_number: 2,
        parameter_name: "max",
    };
    let minimum_number = convert_to_integer_argument(minimum_spot, minimum_view, notice_list)
        .map_err(fail_random)?;
    let maximum_number = convert_to_integer_argument(maximum_spot, maximum_view, notice_list)
        .map_err(fail_random)?;
    Ok((minimum_number, maximum_number))
}

/// A failure of a function found by its name, with its message.
pub(crate) fn describe_function_failure(
    function_failure: FunctionFailure<'_>,
) -> InstructionFailure {
    let mut error_message = String::new();
    let _ = function_failure.write_message(&mut error_message);
    describe_failure(
        function_failure.find_thrown_class().map(Some),
        error_message,
        None,
    )
}

/// The script's functions a call by name can find, by their names in
/// lower case. nphp's own and PHP's are looked for in their fixed lists
/// ([`find_switched_function`]): a map of PHP's 700 names, built by each
/// interpreter (each `eval`, the functions for the end), cost each one
/// more than the call.
fn create_function_name_map(
    script_program: &ScriptProgram,
    function_switch_items: &[bool],
) -> FunctionNames {
    let mut function_name_map = FunctionNames::default();
    for (function_index, script_function) in script_program.function_items.iter().enumerate() {
        if script_function.function_body.is_none() {
            continue;
        }
        let lower_name = script_function.function_name.to_ascii_lowercase();
        // One whose name PHP has can't be declared: the name is PHP's.
        if script_function.is_contested && is_php_function(&lower_name) {
            continue;
        }
        // Of several declarations of a name, the one that ran.
        if function_switch_items[function_index]
            || function_name_map.get(lower_name.as_bytes()).is_none()
        {
            function_name_map.insert(lower_name.into_bytes().into(), function_index as i64);
        }
    }
    function_name_map
}

/// The number of a function the script can call now, by its name as
/// written (any case): an included file's only once its `include` ran,
/// or nphp's own. One of PHP's that nphp doesn't have is found by
/// [`find_missing_function`].
fn find_switched_function(
    function_name_map: &FunctionNames,
    function_switch_items: &[bool],
    bare_name: &[u8],
) -> Option<i64> {
    let mut lower_store = [0; SHORT_NAME_LENGTH];
    let lower_name = create_lower_name(bare_name, &mut lower_store);
    find_lower_function(function_name_map, function_switch_items, &lower_name)
}

/// [`find_switched_function`] of a name already in lower case.
fn find_lower_function(
    function_name_map: &FunctionNames,
    function_switch_items: &[bool],
    lower_name: &[u8],
) -> Option<i64> {
    if let Some(&function_number) = function_name_map.get(lower_name) {
        return function_switch_items[function_number as usize].then_some(function_number);
    }
    if !OWN_NAME_FILTER.may_have(lower_name) {
        return None;
    }
    OWN_FUNCTION_ITEMS
        .iter()
        .find(|(function_name, _)| function_name.as_bytes() == lower_name)
        .map(|(_, function_number)| *function_number)
}

/// Copies `part_bytes` into `name_buffer` from `part_start`, where they
/// fit, in pieces of a fixed size: a copy of any length would be a call.
#[inline(always)]
fn copy_short_part(name_buffer: &mut [u8; JOINED_NAME_SIZE], part_start: usize, part_bytes: &[u8]) {
    let part_length = part_bytes.len();
    let target_part = &mut name_buffer[part_start..part_start + part_length];
    if part_length >= 8 {
        // Pieces of 8 bytes, the last one ending with the part (it may
        // cover bytes the one before copied).
        let mut piece_start = 0;
        while piece_start + 8 < part_length {
            target_part[piece_start..piece_start + 8]
                .copy_from_slice(&part_bytes[piece_start..piece_start + 8]);
            piece_start += 8;
        }
        target_part[part_length - 8..].copy_from_slice(&part_bytes[part_length - 8..]);
    } else if part_length >= 4 {
        target_part[..4].copy_from_slice(&part_bytes[..4]);
        target_part[part_length - 4..].copy_from_slice(&part_bytes[part_length - 4..]);
    } else {
        for (target_byte, &part_byte) in target_part.iter_mut().zip(part_bytes) {
            *target_byte = part_byte;
        }
    }
}

/// A name in lower case: itself when it is already, as most are; in
/// `lower_store` when it is short, with no memory taken.
#[inline]
fn create_lower_name<'name>(
    bare_name: &'name [u8],
    lower_store: &'name mut [u8; SHORT_NAME_LENGTH],
) -> Cow<'name, [u8]> {
    if !crate::value_rules::has_matching_byte(bare_name, crate::value_rules::match_upper_bytes) {
        return Cow::Borrowed(bare_name);
    }
    match lower_store.get_mut(..bare_name.len()) {
        Some(lower_bytes) => {
            lower_bytes.copy_from_slice(bare_name);
            lower_bytes.make_ascii_lowercase();
            Cow::Borrowed(lower_bytes)
        }
        None => Cow::Owned(bare_name.to_ascii_lowercase()),
    }
}

/// [`MISSING_FUNCTION`] for a function of PHP's that nphp doesn't have,
/// by its name (any case). It is looked for last: a search of PHP's
/// names, and none of them is a name the script or code from `eval`
/// can declare.
fn find_missing_function(bare_name: &[u8]) -> Option<i64> {
    let mut lower_store = [0; SHORT_NAME_LENGTH];
    let lower_name = create_lower_name(bare_name, &mut lower_store);
    is_php_lower_function(&lower_name).then_some(MISSING_FUNCTION)
}

/// A failure of a variable found by its name, with its message.
pub(crate) fn describe_name_failure(name_failure: NameFailure<'_>) -> InstructionFailure {
    let mut error_message = String::new();
    let _ = name_failure.write_message(&mut error_message);
    describe_failure(
        name_failure
            .is_thrown_error()
            .then_some(Some(ThrownClass::Error)),
        error_message,
        None,
    )
}

/// A call that runs: where its caller goes on, and the caller's frame.
///
/// Every field is a whole word, two numbers in one where they are small:
/// a record of 4-byte parts is built on the stack in parts and then
/// copied into the list in 16-byte pieces, and the processor makes each
/// piece wait about 15 cycles for parts that are not yet in memory.
struct CallRecord<'run> {
    caller_cells: Vec<ScriptValue>,
    return_items: &'run [RunInstruction],
    /// The block the caller goes on in (high half) and the index there.
    return_place: u64,
    /// The block of the function called, for a stack trace (high half),
    /// and the caller's slot that gets the value the function gives.
    callee_target: u64,
    /// The instruction a stack trace shows as the place of a call made
    /// for this interpreter (an error handler's: where the warning is),
    /// its block plus 1 in the high half; 0 when there is none.
    shown_place: u64,
}

impl<'run> CallRecord<'run> {
    #[inline(always)]
    fn create_record(
        (callee_block, target_slot): (u32, u32),
        shown_place: Option<(u32, u32)>,
        caller_cells: Vec<ScriptValue>,
        (return_block, return_index, return_items): (u32, u32, &'run [RunInstruction]),
    ) -> CallRecord<'run> {
        CallRecord {
            caller_cells,
            return_items,
            return_place: join_halves(return_block, return_index),
            callee_target: join_halves(callee_block, target_slot),
            shown_place: shown_place.map_or(0, |(shown_block, shown_index)| {
                join_halves(shown_block + 1, shown_index)
            }),
        }
    }

    #[inline(always)]
    fn read_callee_block(&self) -> u32 {
        (self.callee_target >> 32) as u32
    }

    #[inline(always)]
    fn read_target_slot(&self) -> u32 {
        self.callee_target as u32
    }

    #[inline(always)]
    fn read_return_block(&self) -> usize {
        (self.return_place >> 32) as usize
    }

    #[inline(always)]
    fn read_return_index(&self) -> usize {
        self.return_place as u32 as usize
    }

    fn read_shown_place(&self) -> Option<(u32, u32)> {
        (self.shown_place != 0)
            .then(|| ((self.shown_place >> 32) as u32 - 1, self.shown_place as u32))
    }
}

/// Two 32-bit numbers in one word, the first in the high half.
#[inline(always)]
fn join_halves(high_half: u32, low_half: u32) -> u64 {
    (u64::from(high_half) << 32) | u64::from(low_half)
}

/// A call started and not yet run: the function, and its frame, which
/// gets the values as they are passed.
struct PendingCall {
    function_index: u32,
    slot_cells: Vec<ScriptValue>,
}

/// The key of a string's character: a number that is written out, or a
/// variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CharacterKey {
    NumberKey(i64),
    SlotKey(u32),
}

impl RunInstruction {
    /// Gives `visit_number` each whole number of the script the step
    /// holds, in order: those that say nothing about what kind of step it
    /// is ([`KeptCode`]).
    #[inline(always)]
    fn visit_numbers(&mut self, visit_number: &mut dyn FnMut(&mut i64)) {
        match self {
            RunInstruction::GeneralStep(code_instruction)
            | RunInstruction::ItemStep(code_instruction) => {
                code_instruction.visit_numbers(visit_number);
            }
            RunInstruction::ArithmeticConstant { right_number, .. }
            | RunInstruction::AddConstant { right_number, .. }
            | RunInstruction::JumpCompareNumber { right_number, .. } => visit_number(right_number),
            RunInstruction::TurnedArithmetic { left_number, .. } => visit_number(left_number),
            RunInstruction::CopyNumber { copied_number, .. } => visit_number(copied_number),
            RunInstruction::JumpIfBelow { limit_value, .. } => visit_number(limit_value),
            RunInstruction::ReadCharacterAt { offset_value, .. } => visit_number(offset_value),
            RunInstruction::FillSlot {
                default_operand: ValueOperand::ConstantValue(step_number),
                ..
            } => visit_number(step_number),
            _ => {}
        }
    }
}

impl CharacterKey {
    fn create_key(key_operand: ValueOperand) -> Option<CharacterKey> {
        match key_operand {
            ValueOperand::ConstantValue(offset_value) => {
                Some(CharacterKey::NumberKey(offset_value))
            }
            ValueOperand::SlotValue(slot_index) => Some(CharacterKey::SlotKey(slot_index)),
            ValueOperand::ConstantItem(_) => None,
        }
    }

    fn find_operand(self) -> ValueOperand {
        match self {
            CharacterKey::NumberKey(offset_value) => ValueOperand::ConstantValue(offset_value),
            CharacterKey::SlotKey(slot_index) => ValueOperand::SlotValue(slot_index),
        }
    }
}

/// An instruction as the loop runs it: a [`CodeInstruction`] whose
/// operands' kinds are known, so it reads them without asking. A run
/// block has one for each instruction of its code block, at the same
/// index, so a failure is explained from the code block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunInstruction {
    /// Any [`CodeInstruction`] with no faster form.
    GeneralStep(CodeInstruction),
    /// A [`CodeInstruction`] that makes, reads or writes an array: its
    /// usual cases are done with no other step's work
    /// ([`run_item_quickly`]).
    ItemStep(CodeInstruction),
    /// A key of the path of the step before it, a string written in the
    /// script.
    KnownPathKey(KnownKey),
    /// `target = $container['key']`, with a string that is no number.
    ReadKnownItem {
        target_slot: u32,
        container_slot: u32,
        known_key: KnownKey,
        read_kind: OffsetReadKind,
    },
    /// `$container['key'] = <stored>`, with no use for the result.
    WriteKnownItem {
        container_slot: u32,
        known_key: KnownKey,
        stored_operand: StoredOperand,
        is_moved: bool,
    },
    /// `target = count($source)`.
    CountSlot { target_slot: u32, source_slot: u32 },
    /// The next turn of a `foreach` ([`CodeInstruction::WalkNext`]).
    WalkNext {
        list_slot: u32,
        value_slot: u32,
        key_slot: u32,
        target_index: u32,
        /// Whether the turns go to the loop of number steps
        /// ([`mark_number_loops`]).
        turns_numbers: bool,
    },
    /// `echo $variable`.
    EchoSlot { slot_index: u32 },
    /// Text outside the tags, or `echo` of a string written in the script:
    /// from the number of the first ones on, a constant's index
    /// ([`add_text_echoes`]).
    PrintText { text_index: u32 },
    /// `$$name`, read: with no step through [`CodeInstruction`]s'.
    ReadByName {
        target_slot: u32,
        name_operand: ValueOperand,
        frame_index: u32,
        is_quiet: bool,
        is_taken: bool,
        /// Its [`NamedPlaceList`] ([`number_named_places`]).
        place_index: u32,
    },
    /// `$$name = ...`.
    WriteByName {
        name_operand: ValueOperand,
        source_operand: ValueOperand,
        frame_index: u32,
        /// Its [`NamedPlaceList`] ([`number_named_places`]).
        place_index: u32,
    },
    /// `target = $left + $right`.
    AddSlots {
        target_slot: u32,
        left_slot: u32,
        right_slot: u32,
    },
    /// `target = $left <operator> $right`.
    ArithmeticSlots {
        arithmetic_operator: ArithmeticOperator,
        target_slot: u32,
        left_slot: u32,
        right_slot: u32,
    },
    /// `target = $left <operator> <whole number>`.
    ArithmeticConstant {
        arithmetic_operator: ArithmeticOperator,
        target_slot: u32,
        left_slot: u32,
        right_number: i64,
    },
    /// `target = <whole number> <operator> $right`: at once when `$right`
    /// is a whole number, `true` or `false` (`2 * ($n < 4)`).
    TurnedArithmetic {
        arithmetic_operator: ArithmeticOperator,
        target_slot: u32,
        left_number: i64,
        right_slot: u32,
    },
    /// `target = $left <operator> <constant>`, or, when it `is_turned`,
    /// `<constant> <operator> $left`, with a constant that is not a whole
    /// number: at once for numbers when one of them is a float.
    ArithmeticItem {
        arithmetic_operator: ArithmeticOperator,
        is_turned: bool,
        target_slot: u32,
        left_slot: u32,
        constant_index: u32,
    },
    /// An [`RunInstruction::ArithmeticItem`] whose constant is `true`,
    /// `false`, `null` or a string that is a number: its number, read
    /// once ([`add_number_constants`]).
    ArithmeticKnown {
        arithmetic_operator: ArithmeticOperator,
        is_turned: bool,
        target_slot: u32,
        left_slot: u32,
        constant_index: u32,
        /// The number's bits: a float's when `is_float_constant`.
        constant_bits: u64,
        is_float_constant: bool,
    },
    /// An [`RunInstruction::ArithmeticItem`] with `+`, `-`, `*` or `/` and
    /// a float written in the script, read once
    /// ([`add_number_constants`]): with a whole number or a float, a float
    /// at once; any other value, or a division by zero, takes the step it
    /// was made from.
    FloatConstant {
        arithmetic_operator: ArithmeticOperator,
        is_turned: bool,
        target_slot: u32,
        left_slot: u32,
        /// The float's bits.
        float_bits: u64,
    },
    /// A [`RunInstruction::FloatConstant`] whose float only the step after
    /// it reads, a `+`, `-`, `*` or `/` with a number written in the
    /// script (`$x + 1.5 - 1`): both in one step ([`join_float_pairs`]).
    /// Any other value, or a division by zero, takes the first step.
    FloatConstantTwice {
        first_operator: ArithmeticOperator,
        is_first_turned: bool,
        second_operator: ArithmeticOperator,
        is_second_turned: bool,
        left_slot: u32,
        target_slot: u32,
        first_bits: u64,
        second_bits: u64,
    },
    /// `+`, `-` or `*` of two variables, one of them a float, whose result
    /// only a [`RunInstruction::FloatConstant`] after it reads
    /// (`$a - $b - 0.25`): both in one step ([`join_float_pairs`]). Two
    /// whole numbers, or any other value, take the first step.
    FloatSlotsThen {
        first_operator: ArithmeticOperator,
        second_operator: ArithmeticOperator,
        is_second_turned: bool,
        left_slot: u32,
        right_slot: u32,
        target_slot: u32,
        float_bits: u64,
    },
    /// `target = rand(low, high)` with constant bounds: the range is
    /// measured once ([`measure_range`]).
    RandomFrom {
        target_slot: u32,
        low_value: i64,
        range_size: u64,
    },
    /// `$name < <whole number>` and a jump.
    JumpIfBelow {
        variable_slot: u32,
        limit_value: i64,
        target_index: u32,
    },
    /// `$name <operator> <whole number>` and a jump when it is
    /// `jump_when`.
    JumpCompareNumber {
        comparison_operator: ComparisonOperator,
        jump_when: bool,
        /// Which of below, equal and above jump ([`create_jump_mask`]).
        jump_mask: u8,
        variable_slot: u32,
        right_number: i64,
        target_index: u32,
    },
    /// A [`RunInstruction::JumpCompareNumber`] whose jump goes to the end
    /// of a loop, a [`RunInstruction::IncrementJumpIfBelow`]: when it
    /// jumps, that end runs in the same step (the `else` of an `if` at the
    /// end of a `while`). `loop_end_index` is where that end is.
    JumpCompareLoopEnd {
        comparison_operator: ComparisonOperator,
        jump_when: bool,
        jump_mask: u8,
        variable_slot: u32,
        right_number: i64,
        loop_end_index: u32,
        loop_slot: u32,
        limit_value: i64,
        loop_start_index: u32,
    },
    /// `${<constant> . $right}`, read: the name is put together on the
    /// stack, with no string made, and the [`RunInstruction::ReadByName`]
    /// after it is skipped. When the variable has no value, or the name
    /// doesn't fit, the join is done as written and the read runs, with
    /// PHP's warning.
    ReadByJoinedName {
        target_slot: u32,
        join_slot: u32,
        constant_index: u32,
        right_slot: u32,
        frame_index: u32,
        /// Its [`NamedPlaceList`] ([`number_named_places`]).
        place_index: u32,
    },
    /// `$GLOBALS[<constant> . $right] += $added`, the joined name read
    /// nowhere else: the name is put together on the stack, with no
    /// string made, and the sum is written where the script's variable
    /// is; on to `after_index`, past the read, the addition and the write
    /// this step is before. When the variable or what is added is no
    /// whole number, the sum is none, or the name doesn't fit or isn't
    /// one of the script's own, the join is done as written and those
    /// steps run, with PHP's messages.
    AddGlobalJoined {
        join_slot: u32,
        constant_index: u32,
        right_slot: u32,
        added_slot: u32,
        after_index: u32,
    },
    /// `extract($array, <flags>, '<prefix>')` of a variable, the flags
    /// and the prefix (the constant `prefix_index`; `u32::MAX` for none)
    /// written in the script: the quick way of the rules
    /// (`extract_named_places`), the array read where its variable is,
    /// then on to `after_index`, past the call's own values, the call and
    /// their ends this step is before. A call that way refuses has its
    /// array copied to `copy_slot`, as written, and those steps run, with
    /// PHP's messages.
    ExtractSlot {
        target_slot: u32,
        array_slot: u32,
        copy_slot: u32,
        prefix_index: u32,
        frame_index: u32,
        /// Its [`ExtractPlaceList`] ([`number_named_places`]).
        place_index: u32,
        after_index: u32,
        extract_flags: u8,
    },
    /// `count(get_defined_vars())`: how many variables of the frame have
    /// a value, with no array made; on to `after_index`, past the number
    /// the step is given, the step and the number's end.
    CountVariables {
        target_slot: u32,
        frame_index: u32,
        after_index: u32,
    },
    /// `defined(<name>)` or `constant(<name>)`, the name a variable or
    /// `<constant> . $right`: the constant read here, with no string made
    /// for a joined name, and the two steps after this one, which give the
    /// call its function and its name, and the call, skipped. When the
    /// script made no constant of that name, this step writes the
    /// function's number in `callee_slot`, as the step it replaced did,
    /// and those steps run: the long way, with PHP's messages.
    ReadConstantNamed {
        target_slot: u32,
        callee_slot: u32,
        function_number: i64,
        constant_name: ConstantName,
        /// The step's own [`ConstantPlaceList`] ([`number_named_places`]).
        place_index: u32,
    },
    /// `function_exists(<constant> . $right)` or `is_callable(...)`: the
    /// name is put together on the stack, with no string made, and the
    /// [`RunInstruction::CheckFunctionNamed`] after it is skipped. When the
    /// name doesn't fit or needs the long way, the join is done as written
    /// and the check runs.
    CheckJoinedName {
        target_slot: u32,
        join_slot: u32,
        constant_index: u32,
        right_slot: u32,
    },
    /// `target = <constant> . $right`: built at once when the constant is
    /// a string and `$right` a whole number or a string.
    JoinTextSlot {
        target_slot: u32,
        constant_index: u32,
        right_slot: u32,
    },
    /// `target = $text[<number>]`: the character is read at once when
    /// there is a string that has it.
    ReadCharacterAt {
        target_slot: u32,
        container_slot: u32,
        offset_value: i64,
        read_kind: OffsetReadKind,
    },
    /// `target = $text[$offset]`, as [`RunInstruction::ReadCharacterAt`].
    /// `is_key_moved`: the offset is a temporary value that the step just
    /// before joined from its parts and that nothing else reads
    /// ([`mark_moved_keys`]).
    ReadCharacterSlot {
        target_slot: u32,
        container_slot: u32,
        offset_slot: u32,
        read_kind: OffsetReadKind,
        is_key_moved: bool,
    },
    /// `if ($text[<key>] === '<byte>')`: the character is compared where it
    /// is ([`find_character_jump`]). When there is no such character, the
    /// read runs as it is, and the jump after it.
    JumpIfCharacter {
        target_slot: u32,
        container_slot: u32,
        character_key: CharacterKey,
        text_byte: u8,
        jumps_on_equal: bool,
        read_kind: OffsetReadKind,
        target_index: u32,
    },
    /// `$text[<key>] = <character>;`: in place, when the string has that
    /// character and nothing else uses it.
    WriteCharacter {
        container_slot: u32,
        character_key: CharacterKey,
        stored_operand: StoredOperand,
        is_moved: bool,
    },
    /// [`CodeInstruction::JoinParts`] with `part_count` parts, at once when
    /// each is a string or a whole number. `is_target_read`: the target is
    /// one of them.
    JoinParts {
        target_slot: u32,
        part_items: [PartOperand; JOINED_PART_COUNT],
        part_count: u8,
        is_target_read: bool,
    },
    /// `target = <left> . <right>` with two slots or constants: at once
    /// when each is a string, a number, `true`, `false` or `null`. Not for
    /// `$a .= ...`, whose string grows where it is.
    JoinTwoParts {
        target_slot: u32,
        left_part: PartOperand,
        right_part: PartOperand,
    },
    /// Goes to `target_index`.
    JumpAlways { target_index: u32 },
    /// `target = $left % <divisor>`, with no division for a left side
    /// from 0 to 2^32 - 1 ([`take_remainder`]).
    ModuloNumber {
        target_slot: u32,
        left_slot: u32,
        divisor_number: u32,
        divisor_magic: u64,
    },
    /// `target = $left / <divisor>`, with no division for a left side
    /// from 0 to 2^32 - 1: a whole number when it comes out even, else a
    /// float.
    DivideNumber {
        target_slot: u32,
        left_slot: u32,
        divisor_number: u32,
        divisor_magic: u64,
    },
    /// A [`RunInstruction::ModuloNumber`] into a variable, then the
    /// [`RunInstruction::ModuloCompareJump`] on that variable just after
    /// it, whose remainder isn't kept, at once (a loop's
    /// `$loop_value = $loop_index % 100;` then
    /// `if ($loop_value % 2 == 0)`). Both stay where they are; the run
    /// goes on after the second one's jump when there is no jump.
    ModuloTwiceJump {
        target_slot: u32,
        left_slot: u32,
        divisor_number: u32,
        divisor_magic: u64,
        second_divisor: u32,
        second_magic: u64,
        jump_mask: u8,
        right_number: i64,
        target_index: u32,
    },
    /// [`RunInstruction::ModuloNumber`] and the
    /// [`RunInstruction::JumpCompareNumber`] on its result just after it,
    /// at once (`if ($a % 2 == 0)`). The jump stays where it is; the run
    /// goes on after it when there is no jump.
    ModuloCompareJump {
        target_slot: u32,
        left_slot: u32,
        divisor_number: u32,
        divisor_magic: u64,
        /// Which of below, equal and above jump ([`create_jump_mask`]).
        jump_mask: u8,
        right_number: i64,
        target_index: u32,
        /// Whether the remainder is written to `target_slot`: only when
        /// that is a variable, as a temporary value is read by nothing
        /// but the comparison.
        keeps_remainder: bool,
    },
    /// `target = <whole number>`, then on at `next_index`: the next
    /// step, or where the [`RunInstruction::JumpAlways`] after it goes
    /// (the end of a `? :`).
    CopyNumber {
        target_slot: u32,
        copied_number: i64,
        next_index: u32,
    },
    /// A [`RunInstruction::CopyConstant`], then a
    /// [`RunInstruction::JumpCompareText`] of the same variable with
    /// another string written in the script, whose answer is known
    /// (`$path = '/a'; if ($path === '/b')`): the copy, then on at
    /// `next_index`, past the jump or where it goes.
    CopyConstantTo {
        target_slot: u32,
        constant_index: u32,
        next_index: u32,
    },
    /// Two steps in a row that each add a whole number to a variable
    /// (`$a++; $b--;`, `$a += 2; $b++;`): both at once on numbers. The
    /// second stays after it, for other values.
    AddTwice {
        first_slot: u32,
        first_number: i32,
        second_slot: u32,
        second_number: i32,
    },
    /// A [`RunInstruction::CopySlot`], then the
    /// [`RunInstruction::JumpAlways`] after it.
    CopySlotJump {
        target_slot: u32,
        source_slot: u32,
        target_index: u32,
    },
    /// A [`RunInstruction::JumpIfPresent`], then the copy after it, which
    /// ends a `??`: `target = $source` when `$checked` has no value, then
    /// on at `missing_index`.
    CopyIfMissing {
        checked_slot: u32,
        target_slot: u32,
        source_slot: u32,
        present_index: u32,
        missing_index: u32,
    },
    /// A [`RunInstruction::JumpIfPresent`], the copy of a constant after
    /// it, the jump over the next and that next copy of a constant into
    /// the same slot (`$flag = isset($list[$key])`): the constant the
    /// answer chooses, with nothing for the processor to guess, then on
    /// at `end_index`. The three stay.
    ChoosePresent {
        checked_slot: u32,
        jump_when: bool,
        target_slot: u32,
        first_constant: u32,
        second_constant: u32,
        end_index: u32,
    },
    /// The [`RunInstruction::ReadCharacterSlot`] of an `isset`, then the
    /// [`RunInstruction::ChoosePresent`] after it, which alone reads what
    /// it gives: for an array and a whole number as the key, the
    /// constant the answer chooses with no value read. Both stay.
    ChoosePresentItem {
        checked_slot: u32,
        container_slot: u32,
        offset_slot: u32,
        is_key_moved: bool,
        jump_when: bool,
        target_slot: u32,
        first_constant: u32,
        second_constant: u32,
        end_index: u32,
    },
    /// A [`RunInstruction::JumpIfSlot`], then the copy of the same slot
    /// after it, which ends a `?:`.
    CopyIfTrue {
        condition_slot: u32,
        target_slot: u32,
        true_index: u32,
        false_index: u32,
    },
    /// `$left <operator> $right` and a jump, at once when both are whole
    /// numbers, or both `true` or `false` ([`read_number_pair`]).
    JumpCompareSlots {
        comparison_operator: ComparisonOperator,
        jump_when: bool,
        /// Which of below, equal and above jump ([`create_jump_mask`]).
        jump_mask: u8,
        left_slot: u32,
        right_slot: u32,
        target_index: u32,
    },
    /// `$left <operator> '<string>'` and a jump, at once when `$left` is
    /// a string.
    JumpCompareText {
        comparison_operator: ComparisonOperator,
        jump_when: bool,
        left_slot: u32,
        constant_index: u32,
        target_index: u32,
    },
    /// A [`RunInstruction::JoinTextSlot`] whose string only the
    /// [`RunInstruction::JumpCompareText`] after it reads
    /// (`'0' . $number == '02'`): when the constant is a short string and
    /// `$right` a whole number, the string is built on the stack and
    /// compared, and the jump after it is done too ([`join_text_compares`]).
    JumpJoinedText {
        comparison_operator: ComparisonOperator,
        jump_when: bool,
        prefix_index: u32,
        right_slot: u32,
        compared_index: u32,
        target_index: u32,
    },
    /// A comparison that is the last `if` of a loop, with the end of that
    /// loop, at `loop_end_index`: the test, what the `if` does, what its
    /// `else` does, and the loop's end run in one step when both are small
    /// ([`SmallStep`]). A loop that is nothing else turns inside the step
    /// ([`turn_compare_loop`]).
    JumpLoopEnd {
        compare_test: CompareTest,
        /// Whether the loop is nothing else.
        is_turning: bool,
        left_slot: u32,
        right_value: ComparedValue,
        then_step: SmallStep,
        else_step: SmallStep,
        /// Where the comparison's own jump goes.
        else_index: u32,
        loop_end_index: u32,
    },
    /// A [`RunInstruction::JumpAlways`] to the test at the end of a loop
    /// whose body starts just after it (the start of a `while`): that
    /// test, here. On whole numbers, into the body when the test's jump
    /// is taken, past the test when not; other values go to the test
    /// itself, at `test_index`.
    EnterLoop {
        compare_test: CompareTest,
        left_slot: u32,
        right_value: ComparedValue,
        test_index: u32,
    },
    /// Two comparisons of whole numbers joined by `&&` or `||`, and their
    /// jump. `is_either` (`||`): the first one jumps into the `if`, not
    /// past it.
    JumpTwice {
        first_test: CompareTest,
        second_test: CompareTest,
        is_either: bool,
        first_left: u32,
        first_right: ComparedValue,
        second_left: u32,
        second_right: ComparedValue,
        target_index: u32,
    },
    /// A loop that is nothing but such an `if`: it turns inside the step
    /// ([`turn_twice_loop`]).
    JumpTwiceLoopEnd {
        first_test: CompareTest,
        second_test: CompareTest,
        is_either: bool,
        first_left: u32,
        first_right: ComparedValue,
        second_left: u32,
        second_right: ComparedValue,
        then_step: SmallStep,
        loop_end_index: u32,
    },
    /// The end of a loop that goes to itself: a loop with nothing in it.
    /// It turns inside the step ([`turn_empty_loop`]).
    CountLoop {
        variable_slot: u32,
        loop_limit: LoopLimit,
        /// Where the run goes on after the loop; its test is just before.
        end_index: u32,
    },
    /// `$name++` and the [`RunInstruction::JumpCompareSlots`] just after
    /// it that compares `$name`: the end of a loop up to a variable
    /// (`$i < $count`). That jump stays where it is, at `compare_index`.
    IncrementJumpSlots {
        variable_slot: u32,
        limit_slot: u32,
        target_index: u32,
        compare_index: u32,
        /// See [`mark_number_loops`].
        turns_numbers: bool,
    },
    /// `target = $left <operator> $right`, a comparison, at once for the
    /// same values.
    CompareSlotsInto {
        comparison_operator: ComparisonOperator,
        true_mask: u8,
        /// See [`mark_joined_compares`].
        is_side_joined: bool,
        target_slot: u32,
        left_slot: u32,
        right_slot: u32,
    },
    /// `target = $left <=> $right`.
    OrderSlots {
        target_slot: u32,
        left_slot: u32,
        right_slot: u32,
    },
    /// [`CodeInstruction::JumpIfPresent`] (`??`).
    JumpIfPresent {
        checked_slot: u32,
        jump_when: bool,
        target_index: u32,
    },
    /// `target = $left xor $right`, 1 or 0, at once when both are `true`
    /// or `false`.
    XorSlots {
        target_slot: u32,
        left_slot: u32,
        right_slot: u32,
    },
    /// `target = <value>`: a copy of a variable or a constant.
    CopySlot { target_slot: u32, source_slot: u32 },
    /// `target = <constant>`: a copy of a value written in the script
    /// (a string, a float, `true`, `false` or `null`).
    CopyConstant {
        target_slot: u32,
        constant_index: u32,
    },
    /// `target = !$source`, at once when the source is `true`, `false`,
    /// `null` or a whole number.
    NotSlot { target_slot: u32, source_slot: u32 },
    /// A [`RunInstruction::ModuloNumber`] into a slot, a copy of that
    /// slot (a value passed to a function copied in its place), and a
    /// [`RunInstruction::ModuloCompareJump`] of the copy that keeps no
    /// remainder: the three in one step. Its number fits 32 bits, so the
    /// step stays 48 bytes.
    ModuloCopyJump {
        target_slot: u32,
        left_slot: u32,
        divisor_number: u32,
        divisor_magic: u64,
        copy_slot: u32,
        second_divisor: u32,
        second_magic: u64,
        jump_mask: u8,
        right_number: i32,
        target_index: u32,
    },
    /// A [`RunInstruction::RandomFrom`] into `random_slot`, then an
    /// [`RunInstruction::AddSlots`] of a variable and that slot (`$sum =
    /// $sum + rand(1, 10)`): both in one step.
    RandomAdd {
        target_slot: u32,
        left_slot: u32,
        random_slot: u32,
        low_value: i64,
        range_size: u64,
    },
    /// Two [`RunInstruction::CopySlot`]s, one after the other (the values
    /// of a function's call copied in its place): both in one step.
    CopyTwoSlots {
        first_target: u32,
        first_source: u32,
        second_target: u32,
        second_source: u32,
    },
    /// A [`RunInstruction::ReadCached`] into `cached_slot`, then a
    /// [`RunInstruction::ArithmeticSlots`] with that slot on its right:
    /// both in one step, when the constant is a whole number.
    ArithmeticCached {
        arithmetic_operator: ArithmeticOperator,
        target_slot: u32,
        left_slot: u32,
        cached_slot: u32,
        cache_index: u32,
    },
    /// Two steps that each add a whole number to a variable (`$a += 2`,
    /// `$i++`), then `$name < <limit>` and a jump: the end of a loop, all
    /// in one step. The second one may be the loop's own `$i++`.
    AddTwiceLoop {
        first_slot: u32,
        first_number: i32,
        second_slot: u32,
        second_number: i32,
        variable_slot: u32,
        loop_limit: LoopLimit,
        target_index: u32,
        /// Where the run goes on after the loop; its test is just before.
        end_index: u32,
        /// See [`mark_number_loops`].
        turns_numbers: bool,
    },
    /// `target = $left + <whole number>`, or, when it `is_turned`,
    /// `<whole number> + $left`: the same but for the order in which an
    /// error names their types.
    AddConstant {
        target_slot: u32,
        left_slot: u32,
        right_number: i64,
        is_turned: bool,
    },
    /// `target = $first + $second + $third...`: the first `slot_count`
    /// of `slot_items`, added in one step when they are all
    /// numbers. If not, this step adds the first two, into
    /// `first_target`, and the steps after it, which stay, add the others.
    AddChain {
        target_slot: u32,
        first_target: u32,
        slot_items: [u32; MAX_CHAIN_SLOTS],
        slot_count: u8,
    },
    /// Two [`RunInstruction::ArithmeticConstant`]s of `+`, `-` or `*`,
    /// the second of the first's value, which nothing else reads
    /// (`$total + 27 - 27`, `$count * 2 + 1`): in one step when both give
    /// whole numbers. If not, this step is the first, and the second,
    /// which stays, runs after it.
    ArithmeticTwice {
        first_operator: ArithmeticOperator,
        second_operator: ArithmeticOperator,
        left_slot: u32,
        target_slot: u32,
        first_number: i64,
        second_number: i64,
    },
    /// The most common [`RunInstruction::ArithmeticTwice`], two whole
    /// numbers added or taken away (`$total + 27 - 27`), with a number
    /// taken away added as its opposite: two checked additions, with no
    /// choice of operator while running.
    AddTwiceTo {
        left_slot: u32,
        target_slot: u32,
        first_number: i64,
        second_number: i64,
    },
    /// A [`RunInstruction::StepAlone`] that adds 1 to `step_slot`, then
    /// the end of a loop, [`RunInstruction::IncrementJumpIfBelow`]: both
    /// in one step. The most common [`RunInstruction::AddTwiceLoop`], with
    /// less to look at.
    StepThenLoop {
        step_slot: u32,
        variable_slot: u32,
        limit_value: i64,
        target_index: u32,
        compare_index: u32,
        /// See [`mark_number_loops`].
        turns_numbers: bool,
    },
    /// `$name++` or `$name--` on its own.
    StepAlone {
        step_direction: StepDirection,
        variable_slot: u32,
    },
    /// `$name++` and the [`CodeInstruction::JumpIfLess`] after it,
    /// `$name < <whole number>`, at once: the end of a loop. When `$name`
    /// is not below, the run goes on after that jump. A jump to it is
    /// replaced by a copy of it, so the run goes to `compare_index`
    /// rather than to the next instruction.
    IncrementJumpIfBelow {
        variable_slot: u32,
        limit_value: i64,
        target_index: u32,
        /// Where the [`CodeInstruction::JumpIfLess`] is.
        compare_index: u32,
        /// See [`mark_number_loops`].
        turns_numbers: bool,
    },
    /// A whole call in one step, of a function the script's own file
    /// declares: a [`CodeInstruction::StartCall`], a
    /// [`CodeInstruction::PassArgument`] of a variable or a temporary
    /// value for each parameter (at most [`MAX_DIRECT_ARGUMENTS`]), and
    /// the [`CodeInstruction::FinishCall`]. When nothing is worked out
    /// between them it stands at the StartCall; otherwise at the
    /// FinishCall, once the values are worked out ([`find_direct_call`]).
    /// The caller goes on after the FinishCall, at `finish_index + 1`.
    CallDirect {
        function_block: u32,
        frame_size: u32,
        argument_slots: [u32; MAX_DIRECT_ARGUMENTS],
        /// Two bits for each value ([`ArgumentKind`]): what its number in
        /// `argument_slots` is.
        argument_kinds: u8,
        argument_count: u8,
        /// How many of the values are the function's parameters: those
        /// past them are kept at the frame's end, for a function that
        /// asks for its call's values.
        parameter_count: u8,
        /// [`DirectCall::kept_count_slot`]; `u32::MAX` for none.
        kept_count_slot: u32,
        target_slot: u32,
        finish_index: u32,
    },
    /// A [`RunInstruction::CallDirect`] of a light function, with a value
    /// for each parameter and no more ([`find_light_program`]): it runs in
    /// [`ScriptInterpreter::run_light_call`], with the light functions it
    /// calls.
    CallLight {
        function_block: u32,
        frame_size: u32,
        argument_slots: [u32; MAX_DIRECT_ARGUMENTS],
        argument_kinds: u8,
        argument_count: u8,
        /// The values past these are dropped: a light function never reads
        /// them.
        parameter_count: u8,
        /// The slot that keeps how many values the call got
        /// ([`DirectCall::kept_count_slot`]); `u8::MAX` for none.
        kept_count_slot: u8,
        target_slot: u32,
        finish_index: u32,
        /// Where its steps start in [`LightProgram::light_steps`].
        function_start: u32,
    },
    /// A constant read by its plain name ([`CodeInstruction::ReadConstant`]):
    /// from its cache, without leaving the loop, once it was read there.
    ReadCached {
        target_slot: u32,
        name_operand: ValueOperand,
        cache_index: u32,
    },
    /// `return $slot;`: ends the function, which gives the slot's value.
    ReturnSlot { return_slot: u32 },
    /// `return <value written in the script>;`, and `return;`: ends the
    /// function, which gives that value.
    ReturnConstant { return_operand: ValueOperand },
    /// Nothing: the [`CodeInstruction::StartCall`] and the
    /// [`CodeInstruction::PassArgument`]s of a call a
    /// [`RunInstruction::CallDirect`] makes at its FinishCall.
    SkipStep,
    /// The [`CodeInstruction::PassArgument`] of a variable past the
    /// parameters of a call a [`RunInstruction::CallDirect`] makes at its
    /// FinishCall: dropped, after PHP's warning when it has no value.
    CheckArgument { slot_index: u32 },
    /// [`CodeInstruction::FindFunction`], in its own step: the function
    /// found last by the same name is kept, so a loop's call by name
    /// finds it again with one compare.
    FindFunctionNamed {
        target_slot: u32,
        name_operand: ValueOperand,
        find_kind: FindKind,
        /// The step's own [`FoundPlaceList`] ([`number_named_places`]).
        place_index: u32,
    },
    /// `<constant> . $right`, then the [`RunInstruction::FindFunctionNamed`]
    /// after it, whose joined name nothing else reads
    /// ([`join_named_finds`]): a whole number on the right finds the
    /// function it found before with no name put together.
    FindFunctionJoined {
        target_slot: u32,
        join_slot: u32,
        constant_index: u32,
        right_slot: u32,
        find_kind: FindKind,
        /// The step's own [`FoundPlaceList`] ([`number_named_places`]).
        place_index: u32,
    },
    /// [`CodeInstruction::CheckFunction`], with no step through
    /// [`CodeInstruction`]s'.
    CheckFunctionNamed {
        target_slot: u32,
        checked_operand: ValueOperand,
        find_kind: FindKind,
    },
    /// [`CodeInstruction::CountArguments`], `func_num_args()`: the count
    /// the call kept, copied, with no step through [`CodeInstruction`]s'.
    CountArgumentsIn { target_slot: u32, frame_index: u32 },
    /// [`CodeInstruction::ReadArgument`] of a position written in the
    /// script, `func_get_arg(1)`: the value read at once when the call
    /// gave one there; else the long way, which warns.
    ReadArgumentAt {
        target_slot: u32,
        argument_position: u32,
        frame_index: u32,
    },
    /// A [`RunInstruction::CopySlot`] of the one value of the
    /// [`RunInstruction::CallFoundSlots`] just after it
    /// ([`join_found_calls`]): a light function runs with the value read
    /// where the copy reads it, and the run goes on past both; else the
    /// copy, then the call's own step.
    CopyThenCallFound {
        source_slot: u32,
        argument_slot: u32,
        target_slot: u32,
        callee_slot: u32,
        /// See [`mark_number_loops`]: for the steps after the call.
        turns_numbers: bool,
    },
    /// [`CodeInstruction::CallFound`]: a function of the script found by
    /// its name, called as a [`RunInstruction::CallDirect`] when its
    /// values fit it; else the long way.
    CallFoundSlots {
        target_slot: u32,
        callee_slot: u32,
        argument_slot: u32,
        argument_count: u32,
        /// See [`mark_number_loops`]: for the steps after the call.
        turns_numbers: bool,
    },
    /// [`CodeInstruction::CallNamed`]: a function of the script found by
    /// its name, called with no list of its values when they fit it; else
    /// the long way.
    CallNamedSlots {
        target_slot: u32,
        callee_slot: u32,
        argument_slot: u32,
        named_index: u32,
        /// See [`mark_number_loops`]: for the steps after the call.
        turns_numbers: bool,
    },
    /// [`CodeInstruction::FillParameter`].
    FillSlot {
        parameter_slot: u32,
        default_operand: ValueOperand,
    },
    /// [`CodeInstruction::StartDefault`].
    FillKeptSlot {
        parameter_slot: u32,
        cache_index: u32,
        is_left_out: bool,
        target_index: u32,
    },
    /// [`CodeInstruction::CallFound`] of one of nphp's own functions
    /// named in the script (but `call_user_func`), whose number a step
    /// before wrote in `callee_slot`: with no step through
    /// [`CodeInstruction`]s'.
    CallOwnSlots {
        target_slot: u32,
        callee_slot: u32,
        argument_slot: u32,
        argument_count: u32,
    },
    /// A [`RunInstruction::CopyNumber`] of the number of one of nphp's
    /// own functions into `callee_slot`, then the
    /// [`RunInstruction::CallOwnSlots`] after it, which stays.
    CallOwnNumber {
        target_slot: u32,
        callee_slot: u32,
        argument_slot: u32,
        argument_count: u32,
        function_number: i64,
    },
    /// A [`RunInstruction::CallOwnNumber`] of `get_included_files()` or
    /// `get_required_files()`: the list that is kept, at once; with none
    /// kept, the number's copy, and the call after it lists them.
    ListFilesInto {
        target_slot: u32,
        callee_slot: u32,
        function_number: i64,
    },
    /// `get_error_handler()` (a [`RunInstruction::CallOwnSlots`] with no
    /// value): the handler's name, or `null`, at once.
    ReadHandlerInto { target_slot: u32 },
    /// `restore_error_handler()` (a [`RunInstruction::CallOwnSlots`]
    /// with no value): the handler set aside last comes back, at once.
    RestoreHandlerInto { target_slot: u32 },
    /// `target = $left <operator> <whole number>`, a comparison: `true` or
    /// `false`.
    CompareNumberInto {
        comparison_operator: ComparisonOperator,
        /// Which of below, equal and above give `true`
        /// ([`create_jump_mask`]).
        true_mask: u8,
        target_slot: u32,
        left_slot: u32,
        right_number: i64,
    },
    /// A jump when a slot's value counts as `jump_when`
    /// ([`CodeInstruction::JumpIfValue`]), at once when it is `true` or
    /// `false`.
    JumpIfSlot {
        condition_slot: u32,
        jump_when: bool,
        target_index: u32,
    },
}

/// The right side of a comparison in a step that joins it with others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ComparedValue {
    SlotValue(u32),
    WholeNumber(i32),
    /// A string written in the script, by its constant's index.
    ConstantText(u32),
}

impl ComparedValue {
    /// `$left <operator> <this>` and its jump when both are whole
    /// numbers; `None` for other values.
    #[inline(always)]
    fn test_numbers(
        self,
        slot_cells: &[ScriptValue],
        left_slot: u32,
        jump_mask: u8,
    ) -> Option<bool> {
        let ScriptValue::IntegerNumber(left_number) = slot_cells[left_slot as usize] else {
            return None;
        };
        let right_number = match self {
            ComparedValue::SlotValue(right_slot) => match slot_cells[right_slot as usize] {
                ScriptValue::IntegerNumber(right_number) => right_number,
                _ => return None,
            },
            ComparedValue::WholeNumber(right_number) => i64::from(right_number),
            ComparedValue::ConstantText(_) => return None,
        };
        Some(is_jump_taken(jump_mask, left_number, right_number))
    }

    /// The two values a comparison with `$left` takes, when both are in
    /// memory.
    #[inline(always)]
    fn find_cells<'cells>(
        self,
        slot_cells: &'cells [ScriptValue],
        constant_values: &'cells [ScriptValue],
        left_slot: u32,
    ) -> Option<(&'cells ScriptValue, &'cells ScriptValue)> {
        let right_cell = match self {
            ComparedValue::SlotValue(right_slot) => &slot_cells[right_slot as usize],
            ComparedValue::ConstantText(constant_index) => {
                &constant_values[constant_index as usize]
            }
            ComparedValue::WholeNumber(_) => return None,
        };
        Some((&slot_cells[left_slot as usize], right_cell))
    }
}

/// Whether two strings are equal, and the answer that jumps: a
/// [`CompareTest`] taken apart once, before a loop turns.
#[derive(Clone, Copy)]
struct EqualTest {
    /// `===`: strings of digits are no numbers.
    is_exact: bool,
    /// Whether the jump is taken when they are the same.
    jumps_when_same: bool,
}

impl EqualTest {
    fn find_equal_test(compare_test: CompareTest) -> Option<EqualTest> {
        let (is_exact, is_negated) = match compare_test.comparison_operator {
            ComparisonOperator::IsEqual => (false, false),
            ComparisonOperator::NotEqual => (false, true),
            ComparisonOperator::IsIdentical => (true, false),
            ComparisonOperator::NotIdentical => (true, true),
            _ => return None,
        };
        Some(EqualTest {
            is_exact,
            jumps_when_same: compare_test.is_jump_when() != is_negated,
        })
    }

    /// Whether the two jump; `None` when one is no string.
    #[inline(always)]
    fn test_cells(self, left_cell: &ScriptValue, right_cell: &ScriptValue) -> Option<bool> {
        let (ScriptValue::TextString(left_text), ScriptValue::TextString(right_text)) =
            (left_cell, right_cell)
        else {
            return None;
        };
        let is_same = match left_text.compare_at_once(right_text) {
            Some(is_same) => is_same,
            None => {
                core::hint::cold_path();
                !self.is_exact
                    && compare_texts_generally(ComparisonOperator::IsEqual, left_text, right_text)
            }
        };
        Some(is_same == self.jumps_when_same)
    }
}

/// What a comparison asks, in a step that joins it with others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CompareTest {
    comparison_operator: ComparisonOperator,
    /// Which of below, equal and above jump ([`create_jump_mask`]), and in
    /// [`JUMP_WHEN_BIT`] the answer that jumps.
    jump_mask: u8,
}

/// The bit of [`CompareTest::jump_mask`] set when `true` jumps.
const JUMP_WHEN_BIT: u8 = 1 << 7;

impl CompareTest {
    /// Whether `$left <operator> <right>` jumps; `None` when one is a
    /// variable with no value, which warns.
    #[inline(always)]
    fn test_jump(
        self,
        slot_cells: &[ScriptValue],
        constant_values: &[ScriptValue],
        left_slot: u32,
        right_value: ComparedValue,
    ) -> Option<bool> {
        let left_cell = &slot_cells[left_slot as usize];
        let right_cell = match right_value {
            ComparedValue::SlotValue(right_slot) => &slot_cells[right_slot as usize],
            ComparedValue::ConstantText(constant_index) => {
                &constant_values[constant_index as usize]
            }
            ComparedValue::WholeNumber(right_number) => {
                let right_number = i64::from(right_number);
                if let ScriptValue::IntegerNumber(left_number) = left_cell {
                    return Some(is_jump_taken(self.jump_mask, *left_number, right_number));
                }
                &ScriptValue::IntegerNumber(right_number)
            }
        };
        match (left_cell, right_cell) {
            (ScriptValue::IntegerNumber(left_number), ScriptValue::IntegerNumber(right_number)) => {
                Some(is_jump_taken(self.jump_mask, *left_number, *right_number))
            }
            (ScriptValue::TextString(left_text), ScriptValue::TextString(right_text)) => Some(
                compare_text_values::<false>(self.comparison_operator, left_text, right_text)
                    == self.is_jump_when(),
            ),
            _ => compare_present_cells(self.comparison_operator, left_cell, right_cell)
                .map(|is_true| is_true == self.is_jump_when()),
        }
    }

    fn is_jump_when(self) -> bool {
        self.jump_mask & JUMP_WHEN_BIT != 0
    }
}

/// `left <operator> right` on two strings, where that is rare enough for
/// a call.
#[inline(never)]
fn compare_text_pair(
    comparison_operator: ComparisonOperator,
    left_text: &TextValue,
    right_text: &TextValue,
) -> bool {
    compare_text_values::<false>(comparison_operator, left_text, right_text)
}

/// `left <operator> right` on two values, when both are there; `None`
/// when one is a variable with no value, which warns. A whole number and
/// a float, or two floats, are compared here as PHP compares them (as
/// floats, and NAN equal to nothing); the other types by
/// [`compare_values`].
#[inline(never)]
fn compare_present_cells(
    comparison_operator: ComparisonOperator,
    left_cell: &ScriptValue,
    right_cell: &ScriptValue,
) -> Option<bool> {
    let (left_float, right_float, is_same_type) = match (left_cell, right_cell) {
        (ScriptValue::FloatNumber(left_float), ScriptValue::FloatNumber(right_float)) => {
            (*left_float, *right_float, true)
        }
        (ScriptValue::IntegerNumber(left_integer), ScriptValue::FloatNumber(right_float)) => {
            (*left_integer as f64, *right_float, false)
        }
        (ScriptValue::FloatNumber(left_float), ScriptValue::IntegerNumber(right_integer)) => {
            (*left_float, *right_integer as f64, false)
        }
        (ScriptValue::TextString(left_text), ScriptValue::TextString(right_text)) => {
            return Some(compare_text_pair(
                comparison_operator,
                left_text,
                right_text,
            ));
        }
        // A number is no string, whatever it is.
        (ScriptValue::IntegerNumber(_), ScriptValue::TextString(_))
            if matches!(
                comparison_operator,
                ComparisonOperator::IsIdentical | ComparisonOperator::NotIdentical
            ) =>
        {
            return Some(comparison_operator == ComparisonOperator::NotIdentical);
        }
        // A whole number and a string of digits, as `5 == '5'`: two whole
        // numbers, never the same type.
        (ScriptValue::IntegerNumber(left_integer), ScriptValue::TextString(right_text))
            if let Some(right_integer) = read_digit_text(right_text.find_bytes()) =>
        {
            return Some(compare_number_text(
                comparison_operator,
                *left_integer,
                right_integer,
            ));
        }
        (ScriptValue::TextString(left_text), ScriptValue::IntegerNumber(right_integer))
            if let Some(left_integer) = read_digit_text(left_text.find_bytes()) =>
        {
            return Some(compare_number_text(
                comparison_operator,
                left_integer,
                *right_integer,
            ));
        }
        // Never identical, as `$found === null` asks most often.
        (left_cell, right_cell)
            if let ComparisonOperator::IsIdentical | ComparisonOperator::NotIdentical =
                comparison_operator
                && let (left_bit @ 1.., right_bit @ 1..) =
                    (find_kind_bit(left_cell), find_kind_bit(right_cell))
                && (left_bit != right_bit || left_bit == NULL_KIND_BIT) =>
        {
            let is_identical = left_bit == right_bit;
            return Some(is_identical == (comparison_operator == ComparisonOperator::IsIdentical));
        }
        _ => {
            return Some(compare_values(
                comparison_operator,
                view_value(left_cell)?,
                view_value(right_cell)?,
            ));
        }
    };
    Some(compare_float_pair(
        comparison_operator,
        left_float,
        right_float,
        is_same_type,
    ))
}

/// The name [`RunInstruction::ReadConstantNamed`] reads a constant by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConstantName {
    /// A variable's value.
    SlotName(u32),
    /// `<constant> . $right`.
    JoinedName {
        constant_index: u32,
        right_slot: u32,
    },
}

/// What an `if` or its `else` does, inside a step that joins it with the
/// end of its loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SmallStep {
    /// Steps of their own, which run after this one.
    OtherSteps,
    /// Nothing: an `if` with no `else`.
    NoStep,
    /// `$target = $source;`, nothing else.
    CopySlot { target_slot: u32, source_slot: u32 },
    /// `$name++;`, `$name += 2;`, nothing else.
    AddNumber { target_slot: u32, added_number: i32 },
}

impl SmallStep {
    /// What `run_instruction` does, when it is one small step that changes
    /// neither of `loop_slots`: the loop's own number and its limit.
    fn find_small_step(run_instruction: &RunInstruction, loop_slots: [u32; 2]) -> SmallStep {
        let small_step = match *run_instruction {
            RunInstruction::CopySlot {
                target_slot,
                source_slot,
            } => SmallStep::CopySlot {
                target_slot,
                source_slot,
            },
            _ => match find_added_number(run_instruction) {
                Some((target_slot, added_number)) => SmallStep::AddNumber {
                    target_slot,
                    added_number,
                },
                None => SmallStep::OtherSteps,
            },
        };
        match small_step {
            SmallStep::CopySlot { target_slot, .. } | SmallStep::AddNumber { target_slot, .. }
                if loop_slots.contains(&target_slot) =>
            {
                SmallStep::OtherSteps
            }
            _ => small_step,
        }
    }

    /// The slot the step changes.
    fn find_target(self) -> Option<u32> {
        match self {
            SmallStep::CopySlot { target_slot, .. } | SmallStep::AddNumber { target_slot, .. } => {
                Some(target_slot)
            }
            SmallStep::OtherSteps | SmallStep::NoStep => None,
        }
    }

    /// Runs the small step; `false`, with nothing done, when its steps
    /// are to run on their own.
    #[inline(always)]
    fn run_step(self, slot_cells: &mut [ScriptValue]) -> bool {
        let (target_slot, new_number) = match self {
            SmallStep::OtherSteps => return false,
            SmallStep::NoStep => return true,
            SmallStep::CopySlot {
                target_slot,
                source_slot,
            } => match slot_cells[source_slot as usize] {
                ScriptValue::IntegerNumber(source_number) => (target_slot, source_number),
                _ => return false,
            },
            SmallStep::AddNumber {
                target_slot,
                added_number,
            } => return add_to_slot(slot_cells, target_slot, added_number),
        };
        match &mut slot_cells[target_slot as usize] {
            ScriptValue::IntegerNumber(target_number) => *target_number = new_number,
            target_cell => *target_cell = ScriptValue::IntegerNumber(new_number),
        }
        true
    }
}

/// Adds to a slot's number; `false`, with nothing done, for another type
/// or a sum past the whole numbers.
#[inline(always)]
fn add_to_slot(slot_cells: &mut [ScriptValue], target_slot: u32, added_number: i32) -> bool {
    match &mut slot_cells[target_slot as usize] {
        ScriptValue::IntegerNumber(target_number)
            if let Some(sum_number) = target_number.checked_add(i64::from(added_number)) =>
        {
            *target_number = sum_number;
            true
        }
        ScriptValue::FloatNumber(target_number) => {
            *target_number += f64::from(added_number);
            true
        }
        _ => false,
    }
}

/// The variable a step adds a whole number to, and that number: `$a++`,
/// `$a--`, `$a += 2`, `$a = $a - 2`.
fn find_added_number(run_instruction: &RunInstruction) -> Option<(u32, i32)> {
    match *run_instruction {
        RunInstruction::StepAlone {
            step_direction,
            variable_slot,
        } => Some((
            variable_slot,
            match step_direction {
                StepDirection::StepUp => 1,
                StepDirection::StepDown => -1,
            },
        )),
        RunInstruction::AddConstant {
            target_slot,
            left_slot,
            right_number,
            is_turned: false,
        } if target_slot == left_slot => Some((target_slot, i32::try_from(right_number).ok()?)),
        RunInstruction::ArithmeticConstant {
            arithmetic_operator: ArithmeticOperator::SubtractOperator,
            target_slot,
            left_slot,
            right_number,
            // `-0.0 - 0` is `-0.0`, and `-0.0 + 0` is `0.0`.
        } if target_slot == left_slot && right_number != 0 => Some((
            target_slot,
            i32::try_from(right_number.checked_neg()?).ok()?,
        )),
        _ => None,
    }
}

/// The end of a loop, for a step that joins it: `$name++`, then
/// `$name < <limit>` and a jump to `start_index`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LoopEnd {
    loop_slot: u32,
    start_index: u32,
    loop_limit: LoopLimit,
    /// Whether its turns go to the loop of number steps
    /// ([`mark_number_loops`]).
    turns_numbers: bool,
}

/// The most turns of a loop from 0 that [`LoopLimit::is_short_loop`]
/// calls few.
const SHORT_LOOP_TURNS: i64 = 4;

/// What a loop counts up to: a whole number, or a variable's slot. The
/// number is in two halves, so the step that holds it stays at 48 bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LoopLimit {
    NumberLimit { low_half: u32, high_half: i32 },
    SlotLimit(u32),
}

impl LoopLimit {
    fn create_number(limit_number: i64) -> LoopLimit {
        LoopLimit::NumberLimit {
            low_half: limit_number as u32,
            high_half: (limit_number >> 32) as i32,
        }
    }

    /// The limit; the least number, below which no loop turns, when its
    /// variable holds no whole number.
    #[inline(always)]
    fn read_turn_limit(self, slot_cells: &[ScriptValue]) -> i64 {
        self.read_limit(slot_cells).unwrap_or(i64::MIN)
    }

    /// The limit; `None` when its variable holds no whole number.
    #[inline(always)]
    fn read_limit(self, slot_cells: &[ScriptValue]) -> Option<i64> {
        match self {
            LoopLimit::NumberLimit {
                low_half,
                high_half,
            } => Some((i64::from(high_half) << 32) | i64::from(low_half)),
            LoopLimit::SlotLimit(limit_slot) => match slot_cells[limit_slot as usize] {
                ScriptValue::IntegerNumber(limit_number) => Some(limit_number),
                _ => None,
            },
        }
    }

    /// Whether the loop turns only a few times from 0: a limit written in
    /// the code, at most [`SHORT_LOOP_TURNS`]. Setting up a loop of turns
    /// of its own ([`turn_compare_loop`]) costs more than such a loop.
    fn is_short_loop(self) -> bool {
        match self {
            LoopLimit::NumberLimit {
                low_half,
                high_half,
            } => ((i64::from(high_half) << 32) | i64::from(low_half)) <= SHORT_LOOP_TURNS,
            LoopLimit::SlotLimit(_) => false,
        }
    }
}

impl LoopEnd {
    /// The end of a loop that `run_instruction` is, when it is one.
    #[inline(always)]
    fn find_loop_end(run_instruction: Option<&RunInstruction>) -> Option<LoopEnd> {
        match run_instruction {
            Some(&RunInstruction::IncrementJumpIfBelow {
                variable_slot,
                limit_value,
                target_index,
                turns_numbers,
                ..
            }) => Some(LoopEnd {
                loop_slot: variable_slot,
                start_index: target_index,
                loop_limit: LoopLimit::create_number(limit_value),
                turns_numbers,
            }),
            Some(&RunInstruction::IncrementJumpSlots {
                variable_slot,
                limit_slot,
                target_index,
                turns_numbers,
                ..
            }) if limit_slot != variable_slot => Some(LoopEnd {
                loop_slot: variable_slot,
                start_index: target_index,
                loop_limit: LoopLimit::SlotLimit(limit_slot),
                turns_numbers,
            }),
            _ => None,
        }
    }

    /// The same for a loop that turns inside one step, whose end may add
    /// to another variable too ([`RunInstruction::AddTwiceLoop`]); with
    /// that variable, and what the end adds to each.
    #[inline(always)]
    fn find_turning_end(run_instruction: Option<&RunInstruction>) -> Option<TurningEnd> {
        if let Some(loop_end) = LoopEnd::find_loop_end(run_instruction) {
            return Some(TurningEnd {
                loop_end,
                loop_step: 1,
                other_addition: None,
            });
        }
        if let Some(&RunInstruction::StepThenLoop {
            step_slot,
            variable_slot,
            limit_value,
            target_index,
            turns_numbers,
            ..
        }) = run_instruction
        {
            return Some(TurningEnd {
                loop_end: LoopEnd {
                    loop_slot: variable_slot,
                    start_index: target_index,
                    loop_limit: LoopLimit::create_number(limit_value),
                    turns_numbers,
                },
                loop_step: 1,
                other_addition: Some((step_slot, 1)),
            });
        }
        let Some(&RunInstruction::AddTwiceLoop {
            first_slot,
            first_number,
            second_slot,
            second_number,
            variable_slot,
            loop_limit,
            target_index,
            turns_numbers,
            ..
        }) = run_instruction
        else {
            return None;
        };
        let (loop_step, other_slot, other_number) = if second_slot == variable_slot {
            (second_number, first_slot, first_number)
        } else if first_slot == variable_slot {
            (first_number, second_slot, second_number)
        } else {
            return None;
        };
        let loop_end = LoopEnd {
            loop_slot: variable_slot,
            start_index: target_index,
            loop_limit,
            turns_numbers,
        };
        if loop_end.list_loop_slots().contains(&other_slot)
            || loop_limit == LoopLimit::SlotLimit(variable_slot)
        {
            return None;
        }
        Some(TurningEnd {
            loop_end,
            loop_step,
            other_addition: Some((other_slot, other_number)),
        })
    }

    /// The slots no step of the loop joined with its end may change.
    fn list_loop_slots(&self) -> [u32; 2] {
        match self.loop_limit {
            LoopLimit::SlotLimit(limit_slot) => [self.loop_slot, limit_slot],
            LoopLimit::NumberLimit { .. } => [self.loop_slot; 2],
        }
    }

    /// `$name++`, when the loop then goes on: `false`, with nothing done,
    /// at the last turn and for values that are no whole numbers.
    #[inline(always)]
    fn count_turn(self, slot_cells: &mut [ScriptValue], limit_number: i64) -> bool {
        match &mut slot_cells[self.loop_slot as usize] {
            // `old < limit` first: then `old + 1` can't overflow.
            ScriptValue::IntegerNumber(loop_number)
                if *loop_number < limit_number && *loop_number + 1 < limit_number =>
            {
                *loop_number += 1;
                true
            }
            _ => false,
        }
    }
}

/// The test of a loop that turns inside one step: whether it jumps, or
/// `None` for values it can't take. Types with a method, not closures,
/// which can't be told to run in place: a call in each turn took half as
/// long again as the turn.
trait TurnTest: Copy {
    fn test_turn(self, slot_cells: &[ScriptValue]) -> Option<bool>;
}

/// Two whole numbers.
#[derive(Clone, Copy)]
struct NumberTurnTest {
    left_slot: u32,
    right_value: ComparedValue,
    jump_mask: u8,
}

impl TurnTest for NumberTurnTest {
    #[inline(always)]
    fn test_turn(self, slot_cells: &[ScriptValue]) -> Option<bool> {
        self.right_value
            .test_numbers(slot_cells, self.left_slot, self.jump_mask)
    }
}

/// Whether two variables hold equal strings.
#[derive(Clone, Copy)]
struct TextTurnTest {
    equal_test: EqualTest,
    left_slot: u32,
    right_slot: u32,
}

impl TurnTest for TextTurnTest {
    #[inline(always)]
    fn test_turn(self, slot_cells: &[ScriptValue]) -> Option<bool> {
        self.equal_test.test_cells(
            &slot_cells[self.left_slot as usize],
            &slot_cells[self.right_slot as usize],
        )
    }
}

/// Whether a variable holds a string equal to one written in the script.
#[derive(Clone, Copy)]
struct ConstantTurnTest<'run> {
    equal_test: EqualTest,
    left_slot: u32,
    right_cell: &'run ScriptValue,
}

impl TurnTest for ConstantTurnTest<'_> {
    #[inline(always)]
    fn test_turn(self, slot_cells: &[ScriptValue]) -> Option<bool> {
        self.equal_test
            .test_cells(&slot_cells[self.left_slot as usize], self.right_cell)
    }
}

/// Any two values.
#[derive(Clone, Copy)]
struct ValueTurnTest<'run> {
    compare_test: CompareTest,
    constant_values: &'run [ScriptValue],
    left_slot: u32,
    right_value: ComparedValue,
}

impl TurnTest for ValueTurnTest<'_> {
    #[inline(always)]
    fn test_turn(self, slot_cells: &[ScriptValue]) -> Option<bool> {
        self.compare_test.test_jump(
            slot_cells,
            self.constant_values,
            self.left_slot,
            self.right_value,
        )
    }
}

/// Two tests joined by `&&` or (`is_either`) `||`.
#[derive(Clone, Copy)]
struct TwiceTurnTest<'run> {
    first_turn: ValueTurnTest<'run>,
    second_turn: ValueTurnTest<'run>,
    is_either: bool,
}

impl TurnTest for TwiceTurnTest<'_> {
    #[inline(always)]
    fn test_turn(self, slot_cells: &[ScriptValue]) -> Option<bool> {
        if self.first_turn.test_turn(slot_cells)? {
            return Some(!self.is_either);
        }
        self.second_turn.test_turn(slot_cells)
    }
}

/// The end of a loop that turns inside one step.
#[derive(Clone, Copy)]
struct TurningEnd {
    loop_end: LoopEnd,
    /// What each turn adds to the loop's number.
    loop_step: i32,
    /// Another variable each turn adds to, and what.
    other_addition: Option<(u32, i32)>,
}

impl TurningEnd {
    /// The loop's end, when the loop then goes on: `false`, with nothing
    /// done, at the last turn and for values it can't take.
    #[inline(always)]
    fn count_turn(self, slot_cells: &mut [ScriptValue], limit_number: i64) -> bool {
        let Some((other_slot, other_number)) = self.other_addition else {
            return self.loop_end.count_turn(slot_cells, limit_number);
        };
        let loop_slot = self.loop_end.loop_slot as usize;
        let ScriptValue::IntegerNumber(loop_number) = &slot_cells[loop_slot] else {
            return false;
        };
        let Some(next_number) = loop_number
            .checked_add(i64::from(self.loop_step))
            .filter(|next_number| *next_number < limit_number)
        else {
            return false;
        };
        if !add_to_slot(slot_cells, other_slot, other_number) {
            return false;
        }
        slot_cells[loop_slot] = ScriptValue::IntegerNumber(next_number);
        true
    }

    /// Turns a loop whose body is one `if`, from the step of its test at
    /// `own_index`: `turn_test` gives whether the test jumps (to
    /// `else_index`), or `None` for values it can't take. Gives the index
    /// the run goes on at, or `None` for the test to run on its own. The
    /// loop turns here until it ends, or until a script passes the time
    /// limit.
    #[inline(always)]
    fn turn_loop(
        self,
        slot_cells: &mut [ScriptValue],
        turn_test: impl TurnTest,
        ([then_step, else_step], then_index): ([SmallStep; 2], usize),
        (own_index, else_index, loop_end_index): (usize, u32, u32),
    ) -> Option<usize> {
        // Every slot is tested here once, so the turns needn't.
        let slot_count = slot_cells.len();
        let mut step_slots = [self.loop_end.loop_slot; 4];
        if let Some((other_slot, _)) = self.other_addition {
            step_slots[1] = other_slot;
        }
        step_slots[2] = then_step.find_target().unwrap_or(step_slots[0]);
        step_slots[3] = else_step.find_target().unwrap_or(step_slots[0]);
        if step_slots
            .iter()
            .any(|step_slot| *step_slot as usize >= slot_count)
        {
            return None;
        }
        // The steps in the loop don't change it (`find_small_step`).
        let limit_number = self.loop_end.loop_limit.read_turn_limit(slot_cells);
        loop {
            if turn_test.test_turn(slot_cells)? {
                if !else_step.run_step(slot_cells) {
                    return Some(else_index as usize);
                }
            } else if !then_step.run_step(slot_cells) {
                return Some(then_index);
            }
            // The last turn, and values that are no whole numbers, take the
            // step of the loop's end itself.
            if !self.count_turn(slot_cells, limit_number) {
                return Some(loop_end_index as usize);
            }
            if crate::script_clock::is_time_pending() {
                return Some(own_index);
            }
        }
    }
}

/// Runs a [`RunInstruction::JumpLoopEnd`], at `own_index`: see
/// [`TurningEnd::turn_loop`]. Out of the interpreter's loop, so the turns
/// keep what they read in registers.
#[inline(never)]
fn turn_compare_loop(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    run_instruction_items: &[RunInstruction],
    own_index: usize,
) -> Option<usize> {
    let RunInstruction::JumpLoopEnd {
        compare_test,
        left_slot,
        right_value,
        then_step,
        else_step,
        else_index,
        loop_end_index,
        ..
    } = *run_instruction_items.get(own_index)?
    else {
        return None;
    };
    let turning_end =
        LoopEnd::find_turning_end(run_instruction_items.get(loop_end_index as usize))?;
    let step_items = ([then_step, else_step], own_index + 1);
    let index_items = (own_index, else_index, loop_end_index);
    // What the test compares is nearly always of one type in every turn:
    // two whole numbers, or two strings and whether they are equal, get
    // turns of their own. When a type changes, the test runs once on its
    // own, then comes back here.
    let number_test = NumberTurnTest {
        left_slot,
        right_value,
        jump_mask: compare_test.jump_mask,
    };
    if number_test.test_turn(slot_cells).is_some() {
        return turning_end.turn_loop(slot_cells, number_test, step_items, index_items);
    }
    if let Some(equal_test) = EqualTest::find_equal_test(compare_test)
        && let Some((ScriptValue::TextString(_), ScriptValue::TextString(_))) =
            right_value.find_cells(slot_cells, constant_values, left_slot)
    {
        // Where the right side is, looked up once and not in each turn.
        return match right_value {
            ComparedValue::ConstantText(constant_index) => {
                let turn_test = ConstantTurnTest {
                    equal_test,
                    left_slot,
                    right_cell: &constant_values[constant_index as usize],
                };
                turning_end.turn_loop(slot_cells, turn_test, step_items, index_items)
            }
            ComparedValue::SlotValue(right_slot) => {
                let turn_test = TextTurnTest {
                    equal_test,
                    left_slot,
                    right_slot,
                };
                turning_end.turn_loop(slot_cells, turn_test, step_items, index_items)
            }
            ComparedValue::WholeNumber(_) => None,
        };
    }
    let turn_test = ValueTurnTest {
        compare_test,
        constant_values,
        left_slot,
        right_value,
    };
    turning_end.turn_loop(slot_cells, turn_test, step_items, index_items)
}

/// Runs a [`RunInstruction::JumpTwiceLoopEnd`], at `own_index`, as
/// [`turn_compare_loop`].
#[inline(never)]
fn turn_twice_loop(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    run_instruction_items: &[RunInstruction],
    own_index: usize,
) -> Option<usize> {
    let RunInstruction::JumpTwiceLoopEnd {
        first_test,
        second_test,
        is_either,
        first_left,
        first_right,
        second_left,
        second_right,
        then_step,
        loop_end_index,
    } = *run_instruction_items.get(own_index)?
    else {
        return None;
    };
    let turning_end =
        LoopEnd::find_turning_end(run_instruction_items.get(loop_end_index as usize))?;
    turning_end.turn_loop(
        slot_cells,
        TwiceTurnTest {
            first_turn: ValueTurnTest {
                compare_test: first_test,
                constant_values,
                left_slot: first_left,
                right_value: first_right,
            },
            second_turn: ValueTurnTest {
                compare_test: second_test,
                constant_values,
                left_slot: second_left,
                right_value: second_right,
            },
            is_either,
        },
        ([then_step, SmallStep::NoStep], own_index + 2),
        (own_index, loop_end_index, loop_end_index),
    )
}

/// Turns an empty loop ([`RunInstruction::CountLoop`]) to its end, or
/// until a script passes the time limit: whether it ended; `None` when
/// its values are no whole numbers.
#[inline(never)]
fn turn_empty_loop(
    slot_cells: &mut [ScriptValue],
    variable_slot: u32,
    loop_limit: LoopLimit,
) -> Option<bool> {
    let limit_number = loop_limit.read_limit(slot_cells)?;
    let ScriptValue::IntegerNumber(loop_number) = &mut slot_cells[variable_slot as usize] else {
        return None;
    };
    let mut turn_number = loop_number.checked_add(1)?;
    while turn_number < limit_number && !crate::script_clock::is_time_pending() {
        turn_number += 1;
    }
    *loop_number = turn_number;
    Some(turn_number >= limit_number)
}

/// What the number of a value a [`RunInstruction::CallDirect`] passes
/// is, in two bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum ArgumentKind {
    /// A slot's value.
    FromSlot = 0,
    /// A whole number written in the script, of 32 bits.
    WrittenNumber = 1,
    /// A value written in the script, by its constant index.
    WrittenConstant = 2,
}

/// How many names a call by name has, at most, to be made in a few steps
/// ([`ScriptInterpreter::start_named_call`]).
const MAX_QUICK_NAMES: usize = 8;

/// Where the values of a call go whose last ones have names, in the
/// function `function_index` ([`ScriptInterpreter::place_named_values`]).
#[derive(Debug, Clone, Copy)]
struct NamedPlaces {
    function_index: u32,
    /// How many values with no name the function gets.
    positional_count: u8,
    /// How many values the function has then, up to the last one given.
    argument_count: u8,
    name_count: u8,
    /// The parameter of each name, by the names' order.
    parameter_indexes: [u8; MAX_QUICK_NAMES],
}

impl NamedPlaces {
    /// The parameter of each value, in the values' order.
    #[inline(always)]
    fn list_parameters(&self) -> impl Iterator<Item = usize> {
        (0..usize::from(self.positional_count)).chain(
            self.parameter_indexes
                .iter()
                .take(usize::from(self.name_count))
                .map(|&parameter_index| usize::from(parameter_index)),
        )
    }
}

/// Where the values of a call go in `function_body` when all but the
/// first `positional_count` have `argument_names`: `None` when a name is
/// not one of its parameters or has a value already, when a parameter that
/// needs a value has none, and for more than a [`NamedPlaces`] holds.
#[cold]
#[inline(never)]
fn find_named_places(
    function_body: &FunctionBody,
    direct_call: DirectCall,
    (function_index, positional_count): (usize, usize),
    argument_names: &[String],
) -> Option<NamedPlaces> {
    if argument_names.len() > MAX_QUICK_NAMES
        || positional_count > direct_call.parameter_count as usize
    {
        return None;
    }
    let mut parameter_indexes = [0u8; MAX_QUICK_NAMES];
    let mut argument_count = positional_count;
    for (parameter_index, argument_name) in parameter_indexes.iter_mut().zip(argument_names) {
        let found_index = function_body
            .find_parameter(argument_name.as_bytes())
            .filter(|&found_index| found_index >= positional_count)?;
        *parameter_index = u8::try_from(found_index).ok()?;
        argument_count = argument_count.max(found_index + 1);
    }
    if (positional_count..direct_call.required_count as usize).any(|parameter_index| {
        !parameter_indexes[..argument_names.len()]
            .iter()
            .any(|&named_index| usize::from(named_index) == parameter_index)
    }) {
        return None;
    }
    Some(NamedPlaces {
        function_index: function_index as u32,
        positional_count: u8::try_from(positional_count).ok()?,
        argument_count: u8::try_from(argument_count).ok()?,
        name_count: argument_names.len() as u8,
        parameter_indexes,
    })
}

/// How many values a [`RunInstruction::CallDirect`] passes, at most.
const MAX_DIRECT_ARGUMENTS: usize = 4;

/// A frame kept from another function, given `frame_size` slots: those
/// it had have no value. Kept apart from the loop of steps.
#[cold]
#[inline(never)]
fn fit_spare_frame(callee_cells: &mut Vec<ScriptValue>, frame_size: usize) {
    callee_cells.resize(frame_size, ScriptValue::NoValue);
}

/// A copy of the value written in the script at `constant_index`, for a
/// call that passes it. Kept apart from the loop of steps.
#[cold]
#[inline(never)]
fn copy_constant_value(constant_values: &[ScriptValue], constant_index: u32) -> ScriptValue {
    constant_values[constant_index as usize].clone()
}

/// What a [`RunInstruction::CallDirect`] needs of a function: its block,
/// its frame's size and how many parameters it has.
#[derive(Debug, Clone, Copy)]
struct DirectCall {
    function_block: u32,
    frame_size: u32,
    parameter_count: u32,
    /// How many of the parameters have no default value.
    required_count: u32,
    /// The slot that keeps how many values the call got, for a function
    /// that asks for its call's values (`func_get_arg`), or whose
    /// parameters have default values; those past its
    /// parameters are kept at the frame's end.
    kept_count_slot: Option<u32>,
    /// Whether it exists from the script's start. A call of any other
    /// checks its switch first ([`CodeInstruction::CheckDeclared`]).
    is_on_from_start: bool,
}

/// For each function, by index, what a direct call needs: `None` for a
/// function no file declares.
fn find_direct_calls(
    script_program: &ScriptProgram,
    bytecode_program: &BytecodeProgram,
) -> Vec<Option<DirectCall>> {
    (0..script_program.function_items.len())
        .map(|function_index| {
            let function_block = bytecode_program.function_block_items[function_index]?;
            let frame_index = bytecode_program.block_items[function_block].frame_index;
            Some(DirectCall {
                function_block: function_block as u32,
                frame_size: bytecode_program.frame_items[frame_index].slot_count,
                parameter_count: bytecode_program
                    .find_parameter_count(script_program, function_index as u32),
                required_count: bytecode_program
                    .find_required_count(script_program, function_index as u32),
                kept_count_slot: bytecode_program.frame_items[frame_index].argument_list_slot,
                is_on_from_start: bytecode_program.function_start_items[function_index],
            })
        })
        .collect()
}

/// An include that runs (one whose file nphp read with the script):
/// how many calls ran when it started, and its place, for a stack trace.
struct IncludeRecord {
    call_count: usize,
    block_index: usize,
    instruction_index: usize,
    file_index: usize,
    include_kind: IncludeKind,
}

struct ScriptInterpreter<'run> {
    script_program: &'run ScriptProgram,
    /// The program that runs, when it is code that arrived while the
    /// script runs: what it declares, the whole script can call.
    arrived_program: Option<&'run Rc<PreparedProgram>>,
    /// PHP's warnings an operation gave, until they are printed with the
    /// instruction's place.
    notice_list: NoticeList,
    /// Other warnings waiting to be printed with the instruction's
    /// place: their level, and their message.
    pending_message_items: Vec<(i64, String)>,
    /// The message of `trigger_error` among those waiting (by its
    /// index), kept as the script's string: its handler takes it with no
    /// copy, and the message waiting is empty.
    user_message_text: Option<(usize, TextValue)>,
    /// The block whose instructions run.
    running_block: usize,
    /// The includes that run, the last started last.
    include_record_items: Vec<IncludeRecord>,
    /// The calls and includes below these counts belong to an
    /// interpreter around this one's call ([`Self::call_function_now`]),
    /// whose stack trace adds them in its place.
    trace_base: (usize, usize),
    /// How deep this interpreter runs inside others (0: the script's).
    nesting_level: u32,
    /// A `null` value written in the program, for an operand that has
    /// none.
    null_operand: ValueOperand,
    /// The interpreter that runs this one's code, for code from `eval`.
    eval_host: Option<&'run mut dyn EvalHost>,
    shared_world: Rc<RefCell<SharedWorld>>,
    /// The numbers of the functions found outside the program, by name
    /// in lower case ([`OUTSIDE_FUNCTION_BASE`]).
    outside_function_map: NameMap<Box<[u8]>, i64>,
    /// Their names, by number.
    outside_name_items: Vec<Box<[u8]>>,
    bytecode_program: &'run BytecodeProgram,
    /// The [`RunInstruction`]s of each block, by the block's index.
    run_block_items: &'run [Box<[RunInstruction]>],
    number_program_list: &'run NumberProgramList,
    /// What a direct call needs of each function, by its index: a call
    /// by name takes it too ([`RunInstruction::CallFoundSlots`]).
    direct_call_items: &'run [Option<DirectCall>],
    /// The steps of the light functions, when there are any.
    light_program: Option<&'run LightProgram>,
    /// Where the usual loop goes on after light calls were handed back
    /// to it ([`LightExit::HandedBack`]): a block, and an index there.
    handed_place: (usize, usize),
    /// The value of each variable and temporary value, by slot.
    slot_cells: Vec<ScriptValue>,
    /// The values written in the script, by constant index.
    constant_values: &'run [ScriptValue],
    random_source: &'run mut RandomSource,
    output_target: OutputTarget<'run>,
    /// The calls started and not yet run, the last started last.
    pending_call_items: Vec<PendingCall>,
    /// Frames of calls that ended, kept to be used again: each slot
    /// without a value, so a call of a function with a frame of the same
    /// size takes one as it is.
    spare_frame_items: Vec<Vec<ScriptValue>>,
    /// The calls that run, the last started last.
    call_record_items: Vec<CallRecord<'run>>,
    /// How many calls are running.
    call_depth: u32,
    /// How many slots the frames of the running calls hold together.
    frame_slot_count: usize,
    /// The bytes the memory limit counts for those frames.
    frame_memory_bytes: u64,
    /// The bytes this interpreter has counted in the script's count for
    /// its frames, at least [`Self::frame_memory_bytes`]: the rest is
    /// counted ahead (`SPARE_MEMORY_SIZE` at a time), so most calls
    /// don't touch the script's count. Given back when the interpreter
    /// ends (also when an error ends the script, before the functions
    /// for the end run).
    frame_reserved_bytes: u64,
    /// Where the last step was, while the script has passed its time
    /// limit and hasn't stopped yet ([`Self::find_time_failure`]).
    time_wait_place: (usize, usize),
    /// Whether a loop jumped back while the script has passed its time
    /// limit: it stops at the next step that has a line.
    is_time_reached: bool,
    /// Where that wait began: back there, it stops.
    time_reached_place: (usize, usize),
    /// What the function that ended last gives; `null` until a `return`
    /// gives another value.
    return_value: ScriptValue,
    /// What the `return` at the top level of the file that ended last
    /// gave, until its include (or `eval`) takes it.
    file_return_value: Option<ScriptValue>,
    /// Whether each function, by index, is on: declared by the script's
    /// own file, or by an included file whose `include` has run.
    function_switch_items: Vec<bool>,
    /// The variables made by name of the scopes that run, the innermost
    /// last; a scope that made none has none here.
    named_scope_items: Vec<NamedScope>,
    /// What the steps that work out a name found, when the code has any.
    /// Boxed: most code from `eval` has none, and each `eval` makes and
    /// drops an interpreter.
    kept_places: Option<Box<KeptPlaces>>,
    /// The shape of [`Self::named_scope_items`]: a new number each time a
    /// scope is added or ends, or its variables are added, taken or
    /// replaced, so that a place kept before is not used.
    named_shape: u64,
    /// Every function a call by name can find, made when one is first
    /// looked for ([`create_function_name_map`]).
    /// Boxed: it moves out and back for each search.
    function_name_map: Option<Box<FunctionNames>>,
    /// The last names calls by name found, their kind, and the
    /// functions' numbers: a function found stays found, so a loop that
    /// calls a few names looks each up once. The names' values: a
    /// string's bytes are shared, not copied. At most
    /// [`FOUND_NAME_COUNT`], the oldest given up first.
    found_name_items: Vec<FoundName>,
    /// The next of `found_name_items` a new name takes, once it is full.
    next_found_index: usize,
    /// The place the next call made for this interpreter shows in a
    /// stack trace ([`CallRecord::shown_place`]).
    shown_call_place: Option<(usize, usize)>,
    /// The last file's path an error handler was given, and its value.
    handler_path_value: Option<(Box<str>, ScriptValue)>,
    /// The last message of PHP's own an error handler was given, as a
    /// string: the same message again (a warning in a loop) is this
    /// string, shared, with no copy made.
    handler_message_text: Option<TextValue>,
    /// This interpreter's number ([`INTERPRETER_COUNT`]), which an error
    /// handler it set keeps.
    interpreter_key: usize,
    /// What each place that reads a constant by its name has read, once
    /// it has ([`CodeInstruction::ReadConstant`]).
    constant_cache_items: Vec<Option<ScriptValue>>,
    /// Whether the variables of the first frame are the script's own, the
    /// ones `$GLOBALS` names: the script's, and those of code that arrives
    /// there.
    is_script_scope: bool,
    /// For code that arrives: which of its own variables got the value of
    /// one the scope had made by name.
    given_slot_items: Vec<usize>,
}

impl Drop for ScriptInterpreter<'_> {
    fn drop(&mut self) {
        crate::script_memory::release_memory(self.frame_reserved_bytes);
    }
}

impl<'run> ScriptInterpreter<'run> {
    /// An operand's value; `None` for a variable with no value.
    #[inline(always)]
    fn view_operand(&self, value_operand: ValueOperand) -> Option<ValueView<'_>> {
        view_operand_in(&self.slot_cells, self.constant_values, value_operand)
    }

    #[inline(always)]
    fn view_operand_pair(
        &self,
        left_operand: ValueOperand,
        right_operand: ValueOperand,
    ) -> Result<(ValueView<'_>, ValueView<'_>), InstructionFailure> {
        let Some(left_view) = self.view_operand(left_operand) else {
            return Err(InstructionFailure::UnsetOperand(0));
        };
        let Some(right_view) = self.view_operand(right_operand) else {
            return Err(InstructionFailure::UnsetOperand(1));
        };
        Ok((left_view, right_view))
    }

    #[inline(always)]
    fn write_slot(&mut self, slot_index: u32, slot_value: ScriptValue) {
        self.slot_cells[slot_index as usize] = slot_value;
    }

    #[inline(always)]
    fn write_number(&mut self, slot_index: u32, number_value: NumberValue) {
        self.write_slot(slot_index, create_number_value(number_value));
    }

    /// A float worked out, over the one there when the slot holds a float
    /// already, as most do in a loop: only its bits are written. The usual
    /// way may let go of a string, for which the float waits on the stack.
    #[inline(always)]
    fn write_float(&mut self, slot_index: u32, float_value: f64) {
        if let ScriptValue::FloatNumber(target_float) = &mut self.slot_cells[slot_index as usize] {
            *target_float = float_value;
        } else {
            self.write_slot(slot_index, ScriptValue::FloatNumber(float_value));
        }
    }

    /// The byte of a slot's string at an offset, from the end when it is
    /// below 0; `None` when there is no such byte or no string.
    #[inline(always)]
    fn read_character(&self, container_slot: u32, offset_value: i64) -> Option<u8> {
        read_character_of(&self.slot_cells, container_slot, offset_value)
    }

    /// A character's offset; `None` when the key is no whole number.
    #[inline(always)]
    fn read_character_key(&self, character_key: CharacterKey) -> Option<i64> {
        match character_key {
            CharacterKey::NumberKey(offset_value) => Some(offset_value),
            CharacterKey::SlotKey(slot_index) => self.read_integer(slot_index),
        }
    }

    /// `$text[<key>] = <string of one byte>` in a string that has that
    /// character and that nothing else uses: `false`, with nothing done,
    /// for anything else.
    #[inline(always)]
    fn write_known_character(
        &mut self,
        container_slot: u32,
        character_key: CharacterKey,
        stored_operand: StoredOperand,
    ) -> bool {
        write_known_character(
            &mut self.slot_cells,
            self.constant_values,
            (container_slot, character_key),
            stored_operand,
        )
    }

    /// Puts a string of one byte in a slot: in the one it holds, when
    /// nothing else uses it.
    #[inline(always)]
    fn write_character(
        &mut self,
        slot_index: u32,
        text_byte: u8,
    ) -> Result<(), InstructionFailure> {
        if let ScriptValue::TextString(text_value) = &mut self.slot_cells[slot_index as usize]
            && text_value.replace_character(text_byte)
        {
            return Ok(());
        }
        let text_value = TextValue::create_joined(&[text_byte], b"")
            .ok_or_else(crate::script_memory::find_text_failure)?;
        self.write_slot(slot_index, ScriptValue::TextString(text_value));
        Ok(())
    }

    /// `$a .= <value>` where `$a` is a string nothing else uses: the
    /// string grows where it is. `false`, with nothing done, when it
    /// isn't, when the value is not a string or a whole number, and past a
    /// limit.
    fn append_to_slot(&mut self, target_slot: u32, right_operand: ValueOperand) -> bool {
        let target_cell = &mut self.slot_cells[target_slot as usize];
        if right_operand == ValueOperand::SlotValue(target_slot)
            || !matches!(target_cell, ScriptValue::TextString(_))
        {
            return false;
        }
        let mut left_value = core::mem::take(target_cell);
        let mut is_appended = false;
        if let ScriptValue::TextString(left_text) = &mut left_value
            // The other types may have a warning, which comes once: from the
            // general way.
            && let Some(
                right_view @ (ValueView::TextBytes(_) | ValueView::IntegerNumber(_)),
            ) = self.view_operand(right_operand)
        {
            let mut right_buffer = ValueBuffer::default();
            let right_text = format_value(right_view, &mut right_buffer, &self.notice_list);
            is_appended = left_text.append_bytes(right_text);
        }
        self.slot_cells[target_slot as usize] = left_value;
        is_appended
    }

    /// `target = <all parts>` ([`CodeInstruction::JoinParts`]), each read in
    /// its turn, as PHP does.
    #[cold]
    #[inline(never)]
    fn join_parts(
        &mut self,
        target_slot: u32,
        part_items: [PartOperand; JOINED_PART_COUNT],
    ) -> Result<(), InstructionFailure> {
        let mut number_buffers =
            [const { core::mem::MaybeUninit::<ValueBuffer>::uninit() }; JOINED_PART_COUNT];
        let mut text_items: [&[u8]; JOINED_PART_COUNT] = [b""; JOINED_PART_COUNT];
        let mut part_count = 0;
        let mut joined_length = 0;
        for (part_operand, number_buffer) in part_items.into_iter().zip(&mut number_buffers) {
            let part_value = if let Some(slot_index) = part_operand.find_slot() {
                &self.slot_cells[slot_index as usize]
            } else if part_operand == PartOperand::NO_PART {
                break;
            } else if let Some(ValueOperand::ConstantItem(constant_index)) =
                part_operand.find_operand()
            {
                &self.constant_values[constant_index as usize]
            } else {
                let known_text: &[u8] = if part_operand == PartOperand::NAN_TEXT {
                    b"NAN"
                } else {
                    b"Array"
                };
                text_items[part_count] = known_text;
                part_count += 1;
                joined_length += known_text.len();
                continue;
            };
            let text_bytes = match part_value {
                ScriptValue::TextString(text_value) => text_value.find_bytes(),
                ScriptValue::FloatNumber(float_value) if float_value.is_nan() => {
                    return Err(InstructionFailure::WarnedPart(part_count));
                }
                ScriptValue::ArrayItems(_) => {
                    return Err(InstructionFailure::WarnedPart(part_count));
                }
                _ => format_value(
                    view_value(part_value).ok_or(InstructionFailure::UnsetOperand(part_count))?,
                    number_buffer.write(ValueBuffer::default()),
                    &self.notice_list,
                ),
            };
            text_items[part_count] = text_bytes;
            part_count += 1;
            joined_length += text_bytes.len();
        }
        let text_items = &text_items[..part_count];
        let text_value = TextValue::create_from_parts(text_items, joined_length)
            .ok_or_else(create_text_failure)?;
        self.write_slot(target_slot, ScriptValue::TextString(text_value));
        Ok(())
    }

    /// [`copy_constant_into`], for this frame.
    #[inline(always)]
    fn copy_constant(&mut self, target_slot: u32, constant_index: u32) {
        copy_constant_into(
            &mut self.slot_cells,
            self.constant_values,
            target_slot,
            constant_index,
        );
    }

    /// A slot's whole number; `None` when it holds another type or no
    /// value.
    #[inline(always)]
    fn read_integer(&self, slot_index: u32) -> Option<i64> {
        match self.slot_cells[slot_index as usize] {
            ScriptValue::IntegerNumber(integer_value) => Some(integer_value),
            _ => None,
        }
    }

    /// Runs one file's instructions.
    ///
    /// A call doesn't nest this function: the function's block runs in
    /// the same loop, and the caller's place waits in `call_record_items`,
    /// as in PHP's own engine. So calls can nest as deep as
    /// [`MAX_CALL_DEPTH`] on any stack.
    fn run_block(&mut self, block_index: usize) -> Result<(), RunStop> {
        self.run_block_above(block_index, self.call_record_items.len())
    }

    /// Runs a block until the calls above `call_base` have ended.
    fn run_block_above(&mut self, block_index: usize, call_base: usize) -> Result<(), RunStop> {
        let running_block = self.running_block;
        let run_result = self.run_calls_above(block_index, call_base);
        self.running_block = running_block;
        run_result
    }

    fn run_calls_above(&mut self, mut block_index: usize, call_base: usize) -> Result<(), RunStop> {
        let mut run_instruction_items: &'run [RunInstruction] = &self.run_block_items[block_index];
        let mut start_index = 0;
        loop {
            match self.run_instructions(block_index, run_instruction_items, start_index)? {
                BlockExit::FunctionEntered(function_block) => {
                    block_index = function_block;
                    run_instruction_items = &self.run_block_items[function_block];
                    start_index = 0;
                }
                BlockExit::BlockEnded if self.call_record_items.len() == call_base => {
                    return Ok(());
                }
                BlockExit::BlockEnded => {
                    // A function's block ended, or a general `return`
                    // ended it.
                    let return_value =
                        core::mem::replace(&mut self.return_value, ScriptValue::NullValue);
                    (block_index, run_instruction_items, start_index) =
                        self.leave_function(return_value);
                }
            }
        }
    }

    /// A call is ready (its record is on top): the caller goes on at
    /// `return_index` when the function ends.
    #[inline(never)]
    fn enter_function(
        &mut self,
        (return_block, return_items, return_index): (usize, &'run [RunInstruction], usize),
    ) {
        let call_record = self
            .call_record_items
            .last_mut()
            .expect("a call that is entered has its record");
        call_record.return_place = join_halves(return_block as u32, return_index as u32);
        call_record.return_items = return_items;
    }

    /// The usual [`RunInstruction::CallDirect`], in a few steps: a value
    /// for each parameter and no more, each a slot that is set or a value
    /// written in the script, a frame kept from an earlier call, and room
    /// in what is counted ahead for frames. `false` leaves the call to
    /// [`Self::start_direct_call`], which explains the others. What is
    /// rare is kept out of the loop of steps, which keeps its registers.
    #[inline(always)]
    fn start_slot_call(
        &mut self,
        (function_block, frame_size, argument_slots, argument_kinds, argument_count, target_slot): (
            u32,
            u32,
            &[u32; MAX_DIRECT_ARGUMENTS],
            u8,
            u8,
            u32,
        ),
        (return_block, return_items, return_index): (usize, &'run [RunInstruction], usize),
    ) -> bool {
        const SLOT_KIND: u8 = ArgumentKind::FromSlot as u8;
        const NUMBER_KIND: u8 = ArgumentKind::WrittenNumber as u8;
        let frame_size = frame_size as usize;
        let frame_slot_count = self.frame_slot_count + frame_size;
        let frame_memory_bytes = self.frame_memory_bytes + find_frame_bytes(frame_size);
        let passed_slots = &argument_slots[..usize::from(argument_count)];
        if self.call_depth >= MAX_CALL_DEPTH
            || frame_memory_bytes > self.frame_reserved_bytes
            || frame_slot_count as u64 * SLOT_SIZE > FRAME_MEMORY_SIZE - 1024 * 1024
            || self.spare_frame_items.is_empty()
            || passed_slots
                .iter()
                .enumerate()
                .any(|(argument_index, &argument_slot)| {
                    (argument_kinds >> (2 * argument_index)) & 3 == SLOT_KIND
                        && matches!(
                            self.slot_cells[argument_slot as usize],
                            ScriptValue::NoValue
                        )
                })
        {
            return false;
        }
        let Some(mut callee_cells) = self.spare_frame_items.pop() else {
            return false;
        };
        if callee_cells.len() != frame_size {
            fit_spare_frame(&mut callee_cells, frame_size);
        }
        // Each kind written where it is made: one value made for every
        // kind is built on the stack in parts and then copied whole, and
        // the processor makes the copy wait for the parts.
        for (argument_index, (callee_cell, &argument_number)) in
            callee_cells.iter_mut().zip(passed_slots).enumerate()
        {
            match (argument_kinds >> (2 * argument_index)) & 3 {
                SLOT_KIND => match self.slot_cells[argument_number as usize] {
                    ScriptValue::IntegerNumber(integer_value) => {
                        *callee_cell = ScriptValue::IntegerNumber(integer_value);
                    }
                    ref other_value => *callee_cell = other_value.clone(),
                },
                NUMBER_KIND => {
                    *callee_cell = ScriptValue::IntegerNumber(i64::from(argument_number as i32));
                }
                _ => *callee_cell = copy_constant_value(self.constant_values, argument_number),
            }
        }
        self.frame_memory_bytes = frame_memory_bytes;
        let caller_cells = core::mem::replace(&mut self.slot_cells, callee_cells);
        self.call_depth += 1;
        self.frame_slot_count = frame_slot_count;
        self.call_record_items.push(CallRecord::create_record(
            (function_block, target_slot),
            None,
            caller_cells,
            (return_block as u32, return_index as u32, return_items),
        ));
        true
    }

    /// A [`RunInstruction::CallDirect`]: the function's frame gets a copy
    /// of each value, and becomes the one that runs; the caller goes on
    /// at the return place. A failure gives the index of the instruction
    /// it explains: the PassArgument of a variable with no value, or the
    /// FinishCall.
    #[inline(never)]
    fn start_direct_call(
        &mut self,
        (
            function_block,
            frame_size,
            argument_slots,
            argument_kinds,
            (argument_count, parameter_count, kept_count_slot),
            target_slot,
        ): (
            u32,
            u32,
            [u32; MAX_DIRECT_ARGUMENTS],
            u8,
            (u8, u8, u32),
            u32,
        ),
        (return_block, return_items, return_index): (usize, &'run [RunInstruction], usize),
    ) -> Result<(), (InstructionFailure, usize)> {
        let finish_index = return_index - 1;
        // The values past the parameters are kept at the frame's end.
        let extra_count = usize::from(argument_count.saturating_sub(parameter_count));
        let frame_size = frame_size as usize + extra_count;
        let frame_slot_count = self.frame_slot_count + frame_size;
        if self.call_depth >= MAX_CALL_DEPTH {
            return Err((
                InstructionFailure::CallFailed(CallFailure::CallsTooDeep),
                finish_index,
            ));
        }
        if frame_slot_count as u64 * SLOT_SIZE > FRAME_MEMORY_SIZE - 1024 * 1024 {
            return Err((
                InstructionFailure::CallFailed(CallFailure::FramesTooLarge),
                finish_index,
            ));
        }
        if let Err(instruction_failure) = self.reserve_frame_memory(frame_size) {
            return Err((instruction_failure, finish_index));
        }
        let mut callee_cells = self.take_spare_frame(frame_size);
        if kept_count_slot != u32::MAX {
            callee_cells[kept_count_slot as usize] =
                ScriptValue::IntegerNumber(i64::from(argument_count));
        }
        let extra_start = frame_size - extra_count;
        for (argument_index, &argument_number) in argument_slots
            .iter()
            .enumerate()
            .take(argument_count as usize)
        {
            // Where the value goes: its parameter, or the frame's end.
            let cell_index = if argument_index < usize::from(parameter_count) {
                argument_index
            } else {
                extra_start + argument_index - usize::from(parameter_count)
            };
            const SLOT_KIND: u8 = ArgumentKind::FromSlot as u8;
            const NUMBER_KIND: u8 = ArgumentKind::WrittenNumber as u8;
            match (argument_kinds >> (2 * argument_index)) & 3 {
                SLOT_KIND => {}
                NUMBER_KIND => {
                    callee_cells[cell_index] =
                        ScriptValue::IntegerNumber(i64::from(argument_number as i32));
                    continue;
                }
                _ => {
                    callee_cells[cell_index] =
                        self.constant_values[argument_number as usize].clone();
                    continue;
                }
            }
            match &self.slot_cells[argument_number as usize] {
                // PHP warns, and passes `null`.
                ScriptValue::NoValue => {
                    let pass_index = find_pass_index(
                        &self.bytecode_program.block_items[return_block].instruction_items,
                        finish_index,
                        argument_index,
                    );
                    if let Err(run_stop) = self.warn_unset_operand(return_block, pass_index, 0) {
                        self.keep_spare_frame(callee_cells);
                        return Err((InstructionFailure::RunStopped(run_stop), pass_index));
                    }
                    callee_cells[cell_index] = ScriptValue::NullValue;
                }
                argument_value => callee_cells[cell_index] = argument_value.clone(),
            }
        }
        let caller_cells = core::mem::replace(&mut self.slot_cells, callee_cells);
        self.call_depth += 1;
        self.frame_slot_count = frame_slot_count;
        self.call_record_items.push(CallRecord::create_record(
            (function_block, target_slot),
            None,
            caller_cells,
            (return_block as u32, return_index as u32, return_items),
        ));
        Ok(())
    }

    /// The call of an error handler, a function of the script, with the
    /// values of a message, made ready in a few steps
    /// ([`Self::start_found_call`]'s): its parameters take the first
    /// values, and those past them are dropped, as the function doesn't
    /// keep its call's values. `false`, with nothing changed, leaves the
    /// call to the long way, which explains the others. The value goes
    /// in the slot added last to the caller's frame.
    fn start_handler_call(
        &mut self,
        function_number: i64,
        argument_values: &mut [ScriptValue; 4],
    ) -> bool {
        if !(0..OUTSIDE_FUNCTION_BASE).contains(&function_number) {
            return false;
        }
        let function_index = function_number as usize;
        let Some(Some(direct_call)) = self.direct_call_items.get(function_index).copied() else {
            return false;
        };
        let parameter_count = direct_call.parameter_count as usize;
        if direct_call.kept_count_slot.is_some()
            || parameter_count > argument_values.len()
            || !self.function_switch_items[function_index]
        {
            return false;
        }
        let frame_size = direct_call.frame_size as usize;
        let frame_slot_count = self.frame_slot_count + frame_size;
        if self.call_depth >= MAX_CALL_DEPTH
            || frame_slot_count as u64 * SLOT_SIZE > FRAME_MEMORY_SIZE - 1024 * 1024
            || self.reserve_frame_memory(frame_size).is_err()
        {
            return false;
        }
        let mut callee_cells = self.take_spare_frame(frame_size);
        for (callee_cell, argument_value) in callee_cells[..parameter_count]
            .iter_mut()
            .zip(argument_values)
        {
            core::mem::swap(callee_cell, argument_value);
        }
        let caller_cells = core::mem::replace(&mut self.slot_cells, callee_cells);
        self.call_depth += 1;
        self.frame_slot_count = frame_slot_count;
        let shown_place = self
            .shown_call_place
            .take()
            .map(|(shown_block, shown_index)| (shown_block as u32, shown_index as u32));
        self.call_record_items.push(CallRecord::create_record(
            (direct_call.function_block, caller_cells.len() as u32 - 1),
            shown_place,
            caller_cells,
            (0, 0, &[]),
        ));
        true
    }

    /// A [`RunInstruction::CallFoundSlots`] the way of a direct call, when
    /// it calls a function of the script that is declared, with a value
    /// for each parameter and no more, each set, and within the limits
    /// of calls: the function's block, whose frame runs next. `None`
    /// leaves the call to the long way, which explains the others.
    #[inline(never)]
    fn start_found_call(
        &mut self,
        (target_slot, callee_slot, argument_slot, argument_count): (u32, u32, u32, u32),
        (return_block, return_items, return_index): (usize, &'run [RunInstruction], usize),
    ) -> Option<usize> {
        let ScriptValue::IntegerNumber(function_number) = self.slot_cells[callee_slot as usize]
        else {
            return None;
        };
        if !(0..OUTSIDE_FUNCTION_BASE).contains(&function_number) {
            if matches!(function_number, SPREAD_CALL | SPREAD_ARRAY_CALL) {
                return self.start_spread_call(
                    (target_slot, argument_slot),
                    (return_block, return_items, return_index),
                );
            }
            return None;
        }
        let function_index = function_number as usize;
        let direct_call = (*self.direct_call_items.get(function_index)?)?;
        // A function that keeps its call's values takes those past its
        // parameters too, at its frame's end.
        let extra_count = match direct_call.kept_count_slot {
            Some(_) if argument_count >= direct_call.required_count => {
                argument_count.saturating_sub(direct_call.parameter_count) as usize
            }
            _ if direct_call.parameter_count == argument_count => 0,
            _ => return None,
        };
        if !self.function_switch_items[function_index] || self.shown_call_place.is_some() {
            return None;
        }
        let frame_size = direct_call.frame_size as usize + extra_count;
        let frame_slot_count = self.frame_slot_count + frame_size;
        if self.call_depth >= MAX_CALL_DEPTH
            || frame_slot_count as u64 * SLOT_SIZE > FRAME_MEMORY_SIZE - 1024 * 1024
        {
            return None;
        }
        let argument_range = argument_slot as usize..(argument_slot + argument_count) as usize;
        if self.slot_cells[argument_range.clone()]
            .iter()
            .any(|argument_value| matches!(argument_value, ScriptValue::NoValue))
        {
            return None;
        }
        self.reserve_frame_memory(frame_size).ok()?;
        let mut callee_cells = self.take_spare_frame(frame_size);
        let parameter_count = direct_call.parameter_count.min(argument_count) as usize;
        // The values are in temporary slots of their own, which nothing
        // reads again: they are moved, with no copy.
        let argument_cells = &mut self.slot_cells[argument_range];
        let (parameter_cells, extra_cells) = argument_cells.split_at_mut(parameter_count);
        let (callee_parameters, callee_rest) = callee_cells.split_at_mut(parameter_count);
        let extra_start = callee_rest.len() - extra_count;
        for (callee_cell, argument_cell) in callee_parameters
            .iter_mut()
            .zip(parameter_cells)
            .chain(callee_rest[extra_start..].iter_mut().zip(extra_cells))
        {
            core::mem::swap(callee_cell, argument_cell);
        }
        if let Some(count_slot) = direct_call.kept_count_slot {
            callee_cells[count_slot as usize] =
                ScriptValue::IntegerNumber(i64::from(argument_count));
        }
        let caller_cells = core::mem::replace(&mut self.slot_cells, callee_cells);
        self.call_depth += 1;
        self.frame_slot_count = frame_slot_count;
        self.call_record_items.push(CallRecord::create_record(
            (direct_call.function_block, target_slot),
            None,
            caller_cells,
            (return_block as u32, return_index as u32, return_items),
        ));
        Some(direct_call.function_block as usize)
    }

    /// [`Self::start_found_call`] of a call whose function's number is in
    /// `number_slot`, and the array of its values, which nothing reads
    /// again, in the slot after it: `name(...$values)`.
    #[inline(never)]
    fn start_spread_call(
        &mut self,
        (target_slot, number_slot): (u32, u32),
        (return_block, return_items, return_index): (usize, &'run [RunInstruction], usize),
    ) -> Option<usize> {
        let ScriptValue::IntegerNumber(function_number) = self.slot_cells[number_slot as usize]
        else {
            return None;
        };
        // One of nphp's own or of code that arrived has none.
        let function_index = usize::try_from(function_number).ok()?;
        let direct_call = (*self.direct_call_items.get(function_index)?)?;
        let ScriptValue::ArrayItems(value_array) = &self.slot_cells[number_slot as usize + 1]
        else {
            return None;
        };
        let array_view = value_array.find_view();
        let argument_count = array_view.count_elements();
        let parameter_count = direct_call.parameter_count as usize;
        if !array_view.is_list()
            || array_view.count_places() != argument_count
            || argument_count < parameter_count
            || !self.function_switch_items[function_index]
            || self.shown_call_place.is_some()
        {
            return None;
        }
        // A function that doesn't keep its call's values has no use for
        // those past its parameters.
        let extra_count = match direct_call.kept_count_slot {
            Some(_) => argument_count - parameter_count,
            None => 0,
        };
        let frame_size = direct_call.frame_size as usize + extra_count;
        let frame_slot_count = self.frame_slot_count + frame_size;
        if self.call_depth >= MAX_CALL_DEPTH
            || frame_slot_count as u64 * SLOT_SIZE > FRAME_MEMORY_SIZE - 1024 * 1024
        {
            return None;
        }
        self.reserve_frame_memory(frame_size).ok()?;
        let mut callee_cells = self.take_spare_frame(frame_size);
        let ScriptValue::ArrayItems(value_array) = self.take_slot(number_slot + 1) else {
            unreachable!("the slot has the array of the call's values")
        };
        let array_view = value_array.find_view();
        let (callee_parameters, callee_rest) = callee_cells.split_at_mut(parameter_count);
        let extra_start = callee_rest.len() - extra_count;
        for (place_index, callee_cell) in callee_parameters
            .iter_mut()
            .chain(&mut callee_rest[extra_start..])
            .enumerate()
        {
            if let Some(argument_value) =
                array_view.find_place_value(place_index).and_then(read_item)
            {
                *callee_cell = argument_value;
            }
        }
        drop(value_array);
        if let Some(count_slot) = direct_call.kept_count_slot {
            callee_cells[count_slot as usize] = ScriptValue::IntegerNumber(argument_count as i64);
        }
        let caller_cells = core::mem::replace(&mut self.slot_cells, callee_cells);
        self.call_depth += 1;
        self.frame_slot_count = frame_slot_count;
        self.call_record_items.push(CallRecord::create_record(
            (direct_call.function_block, target_slot),
            None,
            caller_cells,
            (return_block as u32, return_index as u32, return_items),
        ));
        Some(direct_call.function_block as usize)
    }

    /// A step that gives a parameter its default value, out of the way of
    /// [`Self::run_instructions`]'s loop: the index the run goes on at.
    #[inline(never)]
    fn run_default_step(&mut self, run_instruction: &RunInstruction, next_index: usize) -> usize {
        match *run_instruction {
            RunInstruction::FillSlot {
                parameter_slot,
                default_operand,
            } => self.fill_parameter(parameter_slot, default_operand),
            RunInstruction::FillKeptSlot {
                parameter_slot,
                cache_index,
                is_left_out,
                target_index,
            } if self.fill_kept_default(parameter_slot, cache_index, is_left_out) => {
                return target_index as usize;
            }
            _ => {}
        }
        next_index
    }

    /// Gives a parameter its default value, written in the script, when
    /// the call gave it none.
    #[inline]
    fn fill_parameter(&mut self, parameter_slot: u32, default_operand: ValueOperand) {
        if matches!(
            self.slot_cells[parameter_slot as usize],
            ScriptValue::NoValue
        ) {
            let default_value = self
                .read_operand_value(default_operand)
                .expect("a default value is written in the script");
            self.write_slot(parameter_slot, default_value);
        }
    }

    /// Whether a parameter has its value: the call's, or the default value
    /// kept from an earlier call, given here. `false` leaves its default
    /// value to be worked out.
    #[inline]
    fn fill_kept_default(
        &mut self,
        parameter_slot: u32,
        cache_index: u32,
        is_left_out: bool,
    ) -> bool {
        if is_left_out
            || matches!(
                self.slot_cells[parameter_slot as usize],
                ScriptValue::NoValue
            )
        {
            let Some(kept_value) = &self.constant_cache_items[cache_index as usize] else {
                return false;
            };
            let default_value = kept_value.clone();
            self.write_slot(parameter_slot, default_value);
        }
        true
    }

    /// A call by name whose last values have names, the way of
    /// [`Self::start_found_call`]: a function of the script, or the one
    /// `call_user_func` calls, when each name is one of its parameters and
    /// each parameter it needs has a value. A light one runs with no frame
    /// ([`Self::run_light_cells`]); the frame of another one runs next, from
    /// [`Self::handed_place`] (`HandedBack`). `NotStarted`, with nothing
    /// changed, leaves the call to the long way, which explains the others.
    #[inline(never)]
    fn run_named_call(
        &mut self,
        call_slots: (u32, u32, u32, u32),
        return_place: (usize, &'run [RunInstruction], usize),
    ) -> LightExit {
        let Some((named_places, first_slot)) = self.place_named_values(call_slots) else {
            return LightExit::NotStarted;
        };
        let light_exit =
            self.run_light_named(&named_places, (first_slot, call_slots.0), return_place);
        if matches!(light_exit, LightExit::NotStarted)
            && let Some(function_block) = self.start_named_call(
                &named_places,
                (call_slots.0, call_slots.2 as usize, first_slot),
                return_place,
            )
        {
            self.handed_place = (function_block, 0);
            self.running_block = function_block;
            return LightExit::HandedBack;
        }
        light_exit
    }

    /// Where the values of a [`Self::run_named_call`] go in the function it
    /// calls, and the slot of the first one the function gets; `None` when
    /// the long way has to look.
    #[inline]
    fn place_named_values(
        &mut self,
        (_, callee_slot, argument_slot, named_index): (u32, u32, u32, u32),
    ) -> Option<(NamedPlaces, usize)> {
        let ScriptValue::IntegerNumber(mut function_number) = self.slot_cells[callee_slot as usize]
        else {
            return None;
        };
        let named_arguments = &self.bytecode_program.named_call_items[named_index as usize];
        let mut first_slot = argument_slot as usize;
        let mut positional_count = named_arguments.positional_count as usize;
        if function_number == USER_CALL_FUNCTION && positional_count > 0 {
            let ScriptValue::TextString(name_text) = &self.slot_cells[first_slot] else {
                return None;
            };
            function_number =
                self.find_kept_function(name_text.find_bytes(), FindKind::UserCall)?;
            first_slot += 1;
            positional_count -= 1;
        }
        if !(0..OUTSIDE_FUNCTION_BASE).contains(&function_number)
            || !*self.function_switch_items.get(function_number as usize)?
            || self.shown_call_place.is_some()
        {
            return None;
        }
        let kept_item = self
            .kept_places
            .as_mut()?
            .argument_place_items
            .get_mut(named_index as usize)?;
        if let Some(named_places) = *kept_item
            && i64::from(named_places.function_index) == function_number
            && usize::from(named_places.positional_count) == positional_count
        {
            return Some((named_places, first_slot));
        }
        let function_index = function_number as usize;
        let named_places = find_named_places(
            self.script_program.function_items[function_index]
                .function_body
                .as_ref()?,
            (*self.direct_call_items.get(function_index)?)?,
            (function_index, positional_count),
            &named_arguments.argument_names,
        )?;
        *kept_item = Some(named_places);
        Some((named_places, first_slot))
    }

    /// A [`Self::run_named_call`] of a light function whose values are
    /// each a whole number, a float, `true`, `false` or `null`.
    #[inline]
    fn run_light_named(
        &mut self,
        named_places: &NamedPlaces,
        (first_slot, target_slot): (usize, u32),
        return_place: (usize, &'run [RunInstruction], usize),
    ) -> LightExit {
        let Some(&Some(found_entry)) = self.light_program.and_then(|light_program| {
            light_program
                .found_entry_items
                .get(named_places.function_index as usize)
        }) else {
            return LightExit::NotStarted;
        };
        let mut light_cells = [LightCell::NO_VALUE; LIGHT_SLOT_COUNT];
        for (parameter_index, argument_value) in named_places
            .list_parameters()
            .zip(&self.slot_cells[first_slot..])
        {
            let (Some(light_cell), Some(argument_cell)) = (
                light_cells.get_mut(parameter_index),
                LightCell::find_cell(argument_value),
            ) else {
                return LightExit::NotStarted;
            };
            *light_cell = argument_cell;
        }
        found_entry.keep_count(&mut light_cells, u32::from(named_places.argument_count));
        self.run_light_cells(
            light_cells,
            (
                found_entry.frame_size,
                found_entry.function_start,
                target_slot,
            ),
            return_place,
        )
    }

    /// A [`Self::run_named_call`] with a frame of its own: the function's
    /// block, whose frame runs next.
    #[inline]
    fn start_named_call(
        &mut self,
        named_places: &NamedPlaces,
        (target_slot, argument_slot, first_slot): (u32, usize, usize),
        (return_block, return_items, return_index): (usize, &'run [RunInstruction], usize),
    ) -> Option<usize> {
        let direct_call = self.direct_call_items[named_places.function_index as usize]?;
        let frame_size = direct_call.frame_size as usize;
        let frame_slot_count = self.frame_slot_count + frame_size;
        if self.call_depth >= MAX_CALL_DEPTH
            || frame_slot_count as u64 * SLOT_SIZE > FRAME_MEMORY_SIZE - 1024 * 1024
        {
            return None;
        }
        self.reserve_frame_memory(frame_size).ok()?;
        let mut callee_cells = self.take_spare_frame(frame_size);
        // The values are in temporary slots of their own, which nothing
        // reads again: they are moved, with no copy. But a stack trace shows
        // those of `call_user_func` too.
        for (parameter_index, argument_cell) in named_places
            .list_parameters()
            .zip(&mut self.slot_cells[first_slot..])
        {
            if first_slot == argument_slot {
                core::mem::swap(&mut callee_cells[parameter_index], argument_cell);
            } else {
                callee_cells[parameter_index] = argument_cell.clone();
            }
        }
        if let Some(count_slot) = direct_call.kept_count_slot {
            callee_cells[count_slot as usize] =
                ScriptValue::IntegerNumber(i64::from(named_places.argument_count));
        }
        let caller_cells = core::mem::replace(&mut self.slot_cells, callee_cells);
        self.call_depth += 1;
        self.frame_slot_count = frame_slot_count;
        self.call_record_items.push(CallRecord::create_record(
            (direct_call.function_block, target_slot),
            None,
            caller_cells,
            (return_block as u32, return_index as u32, return_items),
        ));
        Some(direct_call.function_block as usize)
    }

    /// The instruction a faster step stands for (the first one, when it
    /// joins two), the general way, when the step's fast way doesn't fit its values: the index the
    /// run goes on at.
    #[cold]
    #[inline(never)]
    fn run_first_step(
        &mut self,
        block_index: usize,
        instruction_index: usize,
    ) -> Result<usize, InstructionFailure> {
        let code_instruction =
            self.bytecode_program.block_items[block_index].instruction_items[instruction_index - 1];
        self.run_general_step(code_instruction, instruction_index)
    }

    /// PHP's fatal error when this thread's script passed its time
    /// limit, before `run_instruction` (at `instruction_index` of the
    /// block `block_index`). The interpreter looks before each step, but
    /// stops where PHP does: where a loop jumps back to, or at the first
    /// step of a function. Where a loop jumps back to its condition's
    /// test, PHP names the line of the loop's first step, so the error
    /// waits for the step after the test, as for a step of no line of
    /// its own.
    #[cold]
    #[inline(never)]
    fn find_time_failure(
        &mut self,
        block_index: usize,
        instruction_index: usize,
        run_instruction: &RunInstruction,
    ) -> Option<OperationFailure> {
        if !crate::script_clock::check_time_out() {
            return None;
        }
        let (last_block, last_index) = self.time_wait_place;
        self.time_wait_place = (block_index, instruction_index);
        let is_stop_place = self.is_time_reached
            || (block_index == last_block && instruction_index <= last_index)
            || (block_index != last_block && instruction_index == 0);
        if !is_stop_place {
            return None;
        }
        let instruction_place =
            self.bytecode_program.block_items[block_index].place_items[instruction_index];
        // Back where the wait began: a whole turn of the loop had no step
        // to stop at (an empty body, or steps of no line of their own),
        // so it stops here, or it would never stop.
        let has_line = instruction_place.find_step_line() != 0;
        let is_turn_done = self.is_time_reached
            && ((block_index, instruction_index) == self.time_reached_place
                || self.time_reached_place == ANY_STOP_PLACE);
        // A turn that ended on a step of no line stops at the next step
        // that has one, the loop's test too.
        if is_turn_done && !has_line {
            self.time_reached_place = ANY_STOP_PLACE;
            return None;
        }
        if !is_turn_done && (!has_line || check_loop_test(run_instruction)) {
            if !self.is_time_reached {
                self.time_reached_place = (block_index, instruction_index);
            }
            self.is_time_reached = true;
            return None;
        }
        self.is_time_reached = false;
        self.time_wait_place = (usize::MAX, 0);
        crate::script_clock::take_time_out().map(OperationFailure::TimeExceeded)
    }

    /// A frame of `slot_count` slots, none with a value: a spare one
    /// when there is one, as it is when it has that size.
    #[inline(always)]
    fn take_spare_frame(&mut self, slot_count: usize) -> Vec<ScriptValue> {
        let mut slot_cells = self.spare_frame_items.pop().unwrap_or_default();
        if slot_cells.len() != slot_count {
            slot_cells.resize(slot_count, ScriptValue::NoValue);
        }
        slot_cells
    }

    /// Keeps a frame to be used again, its values dropped and its size
    /// kept, up to [`MAX_SPARE_FRAMES`] of them.
    #[inline(always)]
    fn keep_spare_frame(&mut self, mut slot_cells: Vec<ScriptValue>) {
        if self.spare_frame_items.len() < MAX_SPARE_FRAMES {
            for slot_cell in &mut slot_cells {
                *slot_cell = ScriptValue::NoValue;
            }
            self.spare_frame_items.push(slot_cells);
        }
    }

    /// Counts a call's frame of `slot_count` slots: PHP's fatal error
    /// when it passes the memory limit.
    #[inline(always)]
    fn reserve_frame_memory(&mut self, slot_count: usize) -> Result<(), InstructionFailure> {
        let frame_memory_bytes = self.frame_memory_bytes + find_frame_bytes(slot_count);
        if frame_memory_bytes > self.frame_reserved_bytes {
            self.frame_reserved_bytes +=
                reserve_frame_batch(frame_memory_bytes, self.frame_reserved_bytes)?;
        }
        self.frame_memory_bytes = frame_memory_bytes;
        Ok(())
    }

    /// Gives back a call's frame of `slot_count` slots: what is counted
    /// ahead past two batches goes back to the script's count.
    #[inline(always)]
    fn release_frame_memory(&mut self, slot_count: usize) {
        self.frame_memory_bytes -= find_frame_bytes(slot_count);
        let spare_bytes = self.frame_reserved_bytes - self.frame_memory_bytes;
        if spare_bytes > 2 * crate::script_memory::SPARE_MEMORY_SIZE {
            let given_bytes = spare_bytes - crate::script_memory::SPARE_MEMORY_SIZE;
            crate::script_memory::release_memory(given_bytes);
            self.frame_reserved_bytes -= given_bytes;
        }
    }

    /// The function that runs ends and gives `return_value`: back to its
    /// caller, whose block, instructions and next index it gives.
    #[inline(always)]
    fn leave_function(
        &mut self,
        return_value: ScriptValue,
    ) -> (usize, &'run [RunInstruction], usize) {
        let call_record = self
            .call_record_items
            .pop()
            .expect("a function that ends has its record");
        let (target_slot, return_block, return_index) = (
            call_record.read_target_slot(),
            call_record.read_return_block(),
            call_record.read_return_index(),
        );
        let callee_cells = core::mem::replace(&mut self.slot_cells, call_record.caller_cells);
        if let Some(named_scope) = self.named_scope_items.last()
            && named_scope.call_depth >= self.call_depth
        {
            self.named_scope_items.pop();
            self.change_named_shape();
        }
        self.call_depth -= 1;
        self.frame_slot_count -= callee_cells.len();
        self.release_frame_memory(callee_cells.len());
        self.keep_spare_frame(callee_cells);
        self.write_slot(target_slot, return_value);
        (return_block, call_record.return_items, return_index)
    }

    /// A call of a light function ([`find_light_program`]) and the light
    /// calls it makes, each a call of [`run_light_frame`] with its frame
    /// on the stack, every value one that holds no memory. The counts of
    /// calls and of frames' memory stay what they were: the calls go on
    /// the usual way before a limit, or before the memory counted ahead
    /// for frames is used (one room of bytes, less than each). Anything
    /// a light step does not do (a value that is not a whole number, a
    /// variable with no value, the time limit) goes back to the usual
    /// loop before that step runs, with the usual frames and records
    /// ([`Self::hand_back_light`]).
    #[inline(never)]
    fn run_light_call(
        &mut self,
        call_instruction: &RunInstruction,
        caller_block: usize,
        caller_items: &'run [RunInstruction],
        return_index: usize,
    ) -> LightExit {
        let &RunInstruction::CallLight { frame_size, .. } = call_instruction else {
            return LightExit::NotStarted;
        };
        // A call is marked light only when the program has light steps.
        if self.light_program.is_none() {
            return LightExit::NotStarted;
        }
        // Most frames have a few slots: clearing more made every call
        // slower.
        if frame_size as usize <= LIGHT_CALL_SLOT_COUNT {
            self.enter_light_frame::<LIGHT_CALL_SLOT_COUNT>(
                call_instruction,
                (caller_block, caller_items, return_index),
            )
        } else {
            self.enter_light_frame::<LIGHT_SLOT_COUNT>(
                call_instruction,
                (caller_block, caller_items, return_index),
            )
        }
    }

    /// [`Self::run_light_call`] with a frame of `SLOT_COUNT` cells.
    #[inline(always)]
    fn enter_light_frame<const SLOT_COUNT: usize>(
        &mut self,
        call_instruction: &RunInstruction,
        (caller_block, caller_items, return_index): (usize, &'run [RunInstruction], usize),
    ) -> LightExit {
        const SLOT_KIND: u8 = ArgumentKind::FromSlot as u8;
        const NUMBER_KIND: u8 = ArgumentKind::WrittenNumber as u8;
        let &RunInstruction::CallLight {
            frame_size,
            argument_slots,
            argument_kinds,
            argument_count,
            parameter_count,
            kept_count_slot,
            target_slot: entry_target,
            function_start,
            ..
        } = call_instruction
        else {
            return LightExit::NotStarted;
        };
        let mut light_cells = [LightCell::NO_VALUE; SLOT_COUNT];
        for argument_index in 0..usize::from(argument_count) {
            let argument_number = argument_slots[argument_index];
            let argument_cell = match (argument_kinds >> (2 * argument_index)) & 3 {
                SLOT_KIND => LightCell::find_cell(&self.slot_cells[argument_number as usize]),
                NUMBER_KIND => Some(LightCell::create_whole(i64::from(argument_number as i32))),
                _ => self
                    .constant_values
                    .get(argument_number as usize)
                    .and_then(LightCell::find_cell),
            };
            let Some(argument_cell) = argument_cell else {
                return LightExit::NotStarted;
            };
            // A value past the parameters was worked out, and is dropped.
            if argument_index < usize::from(parameter_count) {
                light_cells[argument_index & (SLOT_COUNT - 1)] = argument_cell;
            }
        }
        if kept_count_slot != u8::MAX {
            light_cells[usize::from(kept_count_slot) & (SLOT_COUNT - 1)] =
                LightCell::create_whole(i64::from(argument_count));
        }
        self.run_light_cells(
            light_cells,
            (frame_size, function_start, entry_target),
            (caller_block, caller_items, return_index),
        )
    }

    /// [`RunInstruction::CopyThenCallFound`]: the light function run with
    /// the value read where it is (a light frame takes a copy of its own);
    /// else the copy done, and `NotStarted`, for the call's own step. An
    /// unset variable fails as [`RunInstruction::CopySlot`] does, so its
    /// warning names it.
    #[inline(never)]
    fn copy_then_call_found(
        &mut self,
        [source_slot, argument_slot, target_slot, callee_slot]: [u32; 4],
        caller_place: (usize, &'run [RunInstruction], usize),
    ) -> Result<LightExit, InstructionFailure> {
        let light_exit =
            self.run_light_found_call((target_slot, callee_slot, source_slot, 1), caller_place);
        if matches!(light_exit, LightExit::NotStarted) {
            let copied_value = match &self.slot_cells[source_slot as usize] {
                ScriptValue::NoValue => return Err(InstructionFailure::UnsetOperand(0)),
                source_value => source_value.clone(),
            };
            self.write_slot(argument_slot, copied_value);
        }
        Ok(light_exit)
    }

    /// A call by a worked-out name of a light function, with as many
    /// values as its parameters, each a whole number, a float, `true`,
    /// `false` or `null`: run as [`Self::run_light_call`] runs a direct
    /// one, with no frame or record. `NotStarted` for any other call,
    /// which starts the usual way.
    #[inline(never)]
    fn run_light_found_call(
        &mut self,
        (target_slot, callee_slot, argument_slot, argument_count): (u32, u32, u32, u32),
        (caller_block, caller_items, return_index): (usize, &'run [RunInstruction], usize),
    ) -> LightExit {
        let Some(light_program) = self.light_program else {
            return LightExit::NotStarted;
        };
        let ScriptValue::IntegerNumber(function_number) = self.slot_cells[callee_slot as usize]
        else {
            return LightExit::NotStarted;
        };
        // A number past the functions, or below 0, has none.
        let function_index = function_number as usize;
        let Some(&Some(found_entry)) = light_program.found_entry_items.get(function_index) else {
            if matches!(function_number, SPREAD_CALL | SPREAD_ARRAY_CALL) {
                return self.run_light_spread_call(
                    (target_slot, argument_slot),
                    (caller_block, caller_items, return_index),
                );
            }
            return LightExit::NotStarted;
        };
        if !found_entry.takes_count(argument_count)
            || !self.function_switch_items[function_index]
            || self.shown_call_place.is_some()
        {
            return LightExit::NotStarted;
        }
        let argument_range = argument_slot as usize..(argument_slot + argument_count) as usize;
        // As in run_light_call: clearing more slots than most need costs.
        if found_entry.frame_size as usize <= LIGHT_CALL_SLOT_COUNT {
            self.enter_found_frame::<LIGHT_CALL_SLOT_COUNT>(
                found_entry,
                (argument_range, target_slot),
                (caller_block, caller_items, return_index),
            )
        } else {
            self.enter_found_frame::<LIGHT_SLOT_COUNT>(
                found_entry,
                (argument_range, target_slot),
                (caller_block, caller_items, return_index),
            )
        }
    }

    /// [`Self::run_light_found_call`] with a frame of `SLOT_COUNT` cells.
    #[inline(always)]
    fn enter_found_frame<const SLOT_COUNT: usize>(
        &mut self,
        found_entry: FoundEntry,
        (argument_range, target_slot): (core::ops::Range<usize>, u32),
        return_place: (usize, &'run [RunInstruction], usize),
    ) -> LightExit {
        let argument_count = argument_range.len() as u32;
        let mut light_cells = [LightCell::NO_VALUE; SLOT_COUNT];
        for (light_cell, argument_value) in
            light_cells.iter_mut().zip(&self.slot_cells[argument_range])
        {
            let Some(argument_cell) = LightCell::find_cell(argument_value) else {
                return LightExit::NotStarted;
            };
            *light_cell = argument_cell;
        }
        found_entry.keep_count(&mut light_cells, argument_count);
        self.run_light_cells(
            light_cells,
            (
                found_entry.frame_size,
                found_entry.function_start,
                target_slot,
            ),
            return_place,
        )
    }

    /// [`Self::run_light_found_call`] of a call with the values of an
    /// array, as [`Self::start_spread_call`]'s.
    #[inline(never)]
    fn run_light_spread_call(
        &mut self,
        (target_slot, number_slot): (u32, u32),
        (caller_block, caller_items, return_index): (usize, &'run [RunInstruction], usize),
    ) -> LightExit {
        let (
            Some(light_program),
            &ScriptValue::IntegerNumber(function_number),
            ScriptValue::ArrayItems(value_array),
        ) = (
            self.light_program,
            &self.slot_cells[number_slot as usize],
            &self.slot_cells[number_slot as usize + 1],
        )
        else {
            return LightExit::NotStarted;
        };
        let function_index = function_number as usize;
        let Some(&Some(found_entry)) = light_program.found_entry_items.get(function_index) else {
            return LightExit::NotStarted;
        };
        let array_view = value_array.find_view();
        if !array_view.is_list()
            || found_entry.parameter_count as usize != array_view.count_places()
            || !self.function_switch_items[function_index]
            || self.shown_call_place.is_some()
        {
            return LightExit::NotStarted;
        }
        let mut light_cells = [LightCell::NO_VALUE; LIGHT_CALL_SLOT_COUNT];
        for (place_index, light_cell) in light_cells
            .iter_mut()
            .enumerate()
            .take(array_view.count_places())
        {
            let Some(argument_cell) = array_view
                .find_place_value(place_index)
                .filter(|item_value| !item_value.is_block())
                .and_then(read_item)
                .and_then(|argument_value| LightCell::find_cell(&argument_value))
            else {
                return LightExit::NotStarted;
            };
            *light_cell = argument_cell;
        }
        // Out of its slot first: handed back, the caller's slots are in a
        // record.
        let values_value = self.take_slot(number_slot + 1);
        let light_exit = self.run_light_cells(
            light_cells,
            (
                found_entry.frame_size,
                found_entry.function_start,
                target_slot,
            ),
            (caller_block, caller_items, return_index),
        );
        if matches!(light_exit, LightExit::NotStarted) {
            self.write_slot(number_slot + 1, values_value);
        }
        light_exit
    }

    /// A light function run with its parameters in `light_cells`, for a
    /// frame of `frame_size` slots, from the light step `function_start`,
    /// its value to `entry_target`: `NotStarted`, with nothing done, when
    /// a limit is too near or the time limit may be past.
    #[inline(always)]
    fn run_light_cells<const SLOT_COUNT: usize>(
        &mut self,
        mut light_cells: [LightCell; SLOT_COUNT],
        (frame_size, function_start, entry_target): (u32, u32, u32),
        (caller_block, caller_items, return_index): (usize, &'run [RunInstruction], usize),
    ) -> LightExit {
        const FRAME_SLOT_LIMIT: u64 = (FRAME_MEMORY_SIZE - 1024 * 1024) / SLOT_SIZE;
        let Some(light_program) = self.light_program else {
            return LightExit::NotStarted;
        };
        let frame_bytes = find_frame_bytes(frame_size as usize);
        // Each frame takes at least CALL_FRAME_SIZE bytes, and SLOT_SIZE
        // for each slot: one room is less than every limit.
        let call_room = MAX_CALL_DEPTH
            .saturating_sub(self.call_depth)
            .min(MAX_LIGHT_DEPTH);
        let byte_room = (self.frame_reserved_bytes - self.frame_memory_bytes)
            .min(FRAME_SLOT_LIMIT.saturating_sub(self.frame_slot_count as u64) * SLOT_SIZE)
            .min(u64::from(call_room) * crate::script_memory::CALL_FRAME_SIZE);
        let function_start = function_start as usize;
        if byte_room < frame_bytes
            || frame_size as usize > SLOT_COUNT
            || crate::script_clock::is_time_pending()
        {
            return LightExit::NotStarted;
        }
        let mut light_context = LightContext {
            handed_items: Vec::new(),
        };
        let return_cell = run_light_frame(
            &mut light_context,
            &light_program.light_steps,
            function_start,
            &mut light_cells,
            byte_room - frame_bytes,
        );
        if return_cell.cell_kind != LightCell::STOP_KIND {
            self.write_slot(entry_target, return_cell.create_value());
            return LightExit::CallReturned;
        }
        self.handed_place = self.hand_back_light(
            &light_context.handed_items,
            entry_target,
            (caller_block, caller_items, return_index),
        );
        LightExit::HandedBack
    }

    /// A [`RunInstruction::CallLight`] that did not start: the usual
    /// [`Self::start_direct_call`], which gives the function's block.
    #[cold]
    #[inline(never)]
    fn start_unlit_call(
        &mut self,
        call_instruction: &RunInstruction,
        caller_block: usize,
        caller_items: &'run [RunInstruction],
        return_index: usize,
    ) -> Result<usize, (InstructionFailure, usize)> {
        let &RunInstruction::CallLight {
            function_block,
            frame_size,
            argument_slots,
            argument_kinds,
            argument_count,
            parameter_count,
            kept_count_slot,
            target_slot,
            ..
        } = call_instruction
        else {
            unreachable!("only a light call")
        };
        let kept_count_slot = match kept_count_slot {
            u8::MAX => u32::MAX,
            count_slot => u32::from(count_slot),
        };
        self.start_direct_call(
            (
                function_block,
                frame_size,
                argument_slots,
                argument_kinds,
                (argument_count, parameter_count, kept_count_slot),
                target_slot,
            ),
            (caller_block, caller_items, return_index),
        )?;
        Ok(function_block as usize)
    }

    /// The light calls that stopped become usual ones: a frame and a
    /// [`CallRecord`] each, as [`Self::start_slot_call`] would have made
    /// them, counted as it counts them, the innermost's frame the one
    /// that runs. Gives the place the usual loop goes on at.
    #[cold]
    #[inline(never)]
    fn hand_back_light(
        &mut self,
        handed_items: &[HandedFrame],
        entry_target: u32,
        (caller_block, caller_items, return_index): (usize, &'run [RunInstruction], usize),
    ) -> (usize, usize) {
        let mut caller_cells = core::mem::take(&mut self.slot_cells);
        let mut record_place = (caller_block as u32, return_index as u32, caller_items);
        let mut target_slot = entry_target;
        let mut run_place = (caller_block, return_index);
        // From the outermost call in.
        for (handed_index, handed_frame) in handed_items.iter().enumerate().rev() {
            let (block_index, step_index) = self
                .light_program
                .expect("light frames were handed back")
                .find_place(handed_frame.step_index as usize);
            let frame_size = self.bytecode_program.frame_items
                [self.bytecode_program.block_items[block_index].frame_index]
                .slot_count as usize;
            self.call_depth += 1;
            self.frame_slot_count += frame_size;
            self.frame_memory_bytes += find_frame_bytes(frame_size);
            self.call_record_items.push(CallRecord::create_record(
                (block_index as u32, target_slot),
                None,
                caller_cells,
                record_place,
            ));
            let mut frame_cells = self.spare_frame_items.pop().unwrap_or_default();
            frame_cells.clear();
            frame_cells.extend(
                handed_frame.light_cells[..frame_size.min(LIGHT_SLOT_COUNT)]
                    .iter()
                    .map(|light_cell| light_cell.create_value()),
            );
            frame_cells.resize(frame_size, ScriptValue::NoValue);
            let run_items: &'run [RunInstruction] = &self.run_block_items[block_index];
            if handed_index == 0 {
                caller_cells = Vec::new();
                self.slot_cells = frame_cells;
                self.running_block = block_index;
                run_place = (block_index, step_index);
                break;
            }
            caller_cells = frame_cells;
            record_place = (block_index as u32, step_index as u32, run_items);
            target_slot = handed_frame.target_slot;
        }
        if handed_items.is_empty() {
            // Never: a light call that stops hands back its frame.
            self.slot_cells = caller_cells;
        }
        run_place
    }

    /// [`run_number_steps`], from a loop's end: out of the interpreter's
    /// loop, whose code has one call for each kind of end.
    #[inline(never)]
    fn run_number_turns(
        &mut self,
        block_index: usize,
        step_items: &'run [RunInstruction],
        start_index: u32,
    ) -> &'run [RunInstruction] {
        // The script's own variables by their names, when these slots are
        // the script's.
        let script_program = self.script_program;
        let global_names = (self.is_script_scope
            && self.call_record_items.is_empty()
            && script_program.shared_slot_items.is_none())
        .then_some(&script_program.variable_names);
        run_number_steps(
            &mut self.slot_cells,
            self.random_source,
            (self.number_program_list, block_index),
            (step_items, self.constant_values, &self.constant_cache_items),
            (&self.function_switch_items, global_names),
            start_index,
        )
    }

    /// Runs a block's instructions from `instruction_index` to its end,
    /// or until a call is entered or a `return` ends the function: then
    /// [`Self::run_block`] goes on in the right block. Kept apart, with
    /// the block it runs fixed, so the loop keeps its state in
    /// registers.
    #[inline(never)]
    fn run_instructions(
        &mut self,
        mut block_index: usize,
        mut run_instruction_items: &'run [RunInstruction],
        start_index: usize,
    ) -> Result<BlockExit, RunStop> {
        self.running_block = block_index;
        // The steps after the one that runs, rather than an index: the next
        // one is one addition away, and only their end, which stays the
        // same, may wait on the stack.
        let mut left_items = run_instruction_items[start_index..].iter();
        'step_loop: while let Some(run_instruction) = left_items.next() {
            /// On to the next step.
            macro_rules! go_next {
                () => {
                    continue 'step_loop
                };
            }
            /// On to the step at an index.
            macro_rules! go_to {
                ($target_index:expr) => {{
                    left_items = run_instruction_items[$target_index as usize..].iter();
                    continue 'step_loop;
                }};
            }
            /// On to the step at an index, or past the next `$step_count`,
            /// which this step has run. Always a branch, which the
            /// processor predicts, never a conditional move: with one, the
            /// next step could not start before this one's value is loaded
            /// and compared, about 20 cycles a step.
            macro_rules! go_to_if {
                ($is_taken:expr, $target_index:expr) => {{
                    if $is_taken {
                        go_to!($target_index);
                    }
                    // Not rare, but a hint on one side is what makes it a branch.
                    core::hint::cold_path();
                    go_next!();
                }};
                ($is_taken:expr, $target_index:expr, $step_count:literal) => {{
                    if $is_taken {
                        go_to!($target_index);
                    }
                    core::hint::cold_path();
                    skip_steps!($step_count);
                }};
            }
            /// On past the next `$step_count` steps, which this one has run.
            macro_rules! skip_steps {
                ($step_count:literal) => {{
                    left_items = left_items.as_slice()[$step_count..].iter();
                    continue 'step_loop;
                }};
            }
            /// The index of the step after this one: worked out only where a
            /// slower way needs it.
            macro_rules! find_next_index {
                () => {
                    run_instruction_items.len() - left_items.len()
                };
            }
            /// On to the first step of a function's block, whose call is
            /// ready: in the same loop.
            macro_rules! go_into_block {
                ($function_block:expr) => {{
                    block_index = $function_block;
                    run_instruction_items = &self.run_block_items[block_index];
                    self.running_block = block_index;
                    left_items = run_instruction_items.iter();
                    continue 'step_loop;
                }};
            }
            /// On to the step at the index a slower way gives, or its failure.
            macro_rules! go_to_found {
                ($found_index:expr) => {
                    match $found_index {
                        // A `return` gives an index past every step.
                        Ok(next_index) => go_to!(next_index.min(run_instruction_items.len())),
                        Err(instruction_failure) => Err(instruction_failure),
                    }
                };
            }
            /// On to a loop's next turn, in the loop of number steps when
            /// the turn starts with many of them.
            macro_rules! turn_loop {
                ($start_index:expr, $turns_numbers:expr) => {{
                    left_items = if $turns_numbers {
                        self.run_number_turns(block_index, run_instruction_items, $start_index)
                            .iter()
                    } else {
                        run_instruction_items[$start_index as usize..].iter()
                    };
                    continue 'step_loop;
                }};
            }
            // The time limit (epic 16, story 6): one read, before each
            // step, of whether a script passed it.
            if crate::script_clock::is_time_pending()
                && let Some(operation_failure) =
                    self.find_time_failure(block_index, find_next_index!() - 1, run_instruction)
            {
                return Err(self.create_failure(
                    block_index,
                    find_next_index!() - 1,
                    InstructionFailure::OperationFailed(operation_failure),
                ));
            }
            let step_result = match *run_instruction {
                RunInstruction::RandomFrom {
                    target_slot,
                    low_value,
                    range_size,
                } => {
                    let picked_number = self.random_source.pick_from(low_value, range_size);
                    self.write_slot(target_slot, ScriptValue::IntegerNumber(picked_number));
                    go_next!()
                }
                RunInstruction::AddSlots {
                    target_slot,
                    left_slot,
                    right_slot,
                } => match (
                    &self.slot_cells[left_slot as usize],
                    &self.slot_cells[right_slot as usize],
                ) {
                    (
                        ScriptValue::IntegerNumber(left_number),
                        ScriptValue::IntegerNumber(right_number),
                    ) if let Some(sum_number) = left_number.checked_add(*right_number) => {
                        self.write_slot(target_slot, ScriptValue::IntegerNumber(sum_number));
                        go_next!()
                    }
                    // A comparison's `true` or `false` counts as 1 or 0, with
                    // no message.
                    (
                        ScriptValue::IntegerNumber(whole_number),
                        ScriptValue::BooleanValue(truth_value),
                    )
                    | (
                        ScriptValue::BooleanValue(truth_value),
                        ScriptValue::IntegerNumber(whole_number),
                    ) if let Some(sum_number) =
                        whole_number.checked_add(i64::from(*truth_value)) =>
                    {
                        self.write_slot(target_slot, ScriptValue::IntegerNumber(sum_number));
                        go_next!()
                    }
                    (left_value, right_value)
                        if let Some(number_value) = compute_floats(
                            ArithmeticOperator::AddOperator,
                            left_value,
                            right_value,
                        ) =>
                    {
                        self.write_number(target_slot, number_value);
                        go_next!()
                    }
                    // `true`, `false`, `null` and strings that are numbers
                    // with no message, then the general way.
                    (left_value, right_value)
                        if let (Some(left_view), Some(right_view)) =
                            (view_value(left_value), view_value(right_value))
                            && let Some(number_value) = compute_plain_numbers(
                                ArithmeticOperator::AddOperator,
                                left_view,
                                right_view,
                            ) =>
                    {
                        self.write_number(target_slot, number_value);
                        go_next!()
                    }
                    _ => self.compute_general(
                        ArithmeticOperator::AddOperator,
                        target_slot,
                        ValueOperand::SlotValue(left_slot),
                        ValueOperand::SlotValue(right_slot),
                    ),
                },
                RunInstruction::ArithmeticSlots {
                    arithmetic_operator,
                    target_slot,
                    left_slot,
                    right_slot,
                } => match (self.read_integer(left_slot), self.read_integer(right_slot)) {
                    (Some(left_number), Some(right_number))
                        if let Some(number_value) =
                            compute_integers(arithmetic_operator, left_number, right_number) =>
                    {
                        self.write_number(target_slot, number_value);
                        go_next!()
                    }
                    _ if let Some(number_value) = compute_floats(
                        arithmetic_operator,
                        &self.slot_cells[left_slot as usize],
                        &self.slot_cells[right_slot as usize],
                    ) =>
                    {
                        self.write_number(target_slot, number_value);
                        go_next!()
                    }
                    // `true` and `false` with a whole number: 1 and 0.
                    _ if matches!(
                        arithmetic_operator,
                        ArithmeticOperator::AddOperator
                            | ArithmeticOperator::SubtractOperator
                            | ArithmeticOperator::MultiplyOperator
                    ) && let Some(left_number) =
                        read_whole_value(&self.slot_cells[left_slot as usize])
                        && let Some(right_number) =
                            read_whole_value(&self.slot_cells[right_slot as usize])
                        && let Some(number_value) =
                            compute_integers(arithmetic_operator, left_number, right_number) =>
                    {
                        self.write_number(target_slot, number_value);
                        go_next!()
                    }
                    _ => self.compute_general(
                        arithmetic_operator,
                        target_slot,
                        ValueOperand::SlotValue(left_slot),
                        ValueOperand::SlotValue(right_slot),
                    ),
                },
                RunInstruction::ArithmeticKnown {
                    arithmetic_operator,
                    is_turned,
                    target_slot,
                    left_slot,
                    constant_index,
                    constant_bits,
                    is_float_constant,
                } => {
                    let constant_number = if is_float_constant {
                        NumberValue::FloatNumber(f64::from_bits(constant_bits))
                    } else {
                        NumberValue::IntegerNumber(constant_bits as i64)
                    };
                    let slot_number = match self.slot_cells[left_slot as usize] {
                        ScriptValue::IntegerNumber(integer_value) => {
                            Some(NumberValue::IntegerNumber(integer_value))
                        }
                        ScriptValue::FloatNumber(float_value) => {
                            Some(NumberValue::FloatNumber(float_value))
                        }
                        _ => None,
                    };
                    let number_result = slot_number.and_then(|slot_number| {
                        if is_turned {
                            compute_number_pair(arithmetic_operator, constant_number, slot_number)
                        } else {
                            compute_number_pair(arithmetic_operator, slot_number, constant_number)
                        }
                    });
                    if let Some(number_value) = number_result {
                        self.write_number(target_slot, number_value);
                        go_next!()
                    }
                    let (slot_operand, constant_operand) = (
                        ValueOperand::SlotValue(left_slot),
                        ValueOperand::ConstantItem(constant_index),
                    );
                    let (left_operand, right_operand) = if is_turned {
                        (constant_operand, slot_operand)
                    } else {
                        (slot_operand, constant_operand)
                    };
                    self.compute_general(
                        arithmetic_operator,
                        target_slot,
                        left_operand,
                        right_operand,
                    )
                }
                RunInstruction::FloatConstantTwice {
                    first_operator,
                    is_first_turned,
                    second_operator,
                    is_second_turned,
                    left_slot,
                    target_slot,
                    first_bits,
                    second_bits,
                } => {
                    let slot_float = match self.slot_cells[left_slot as usize] {
                        ScriptValue::FloatNumber(float_value) => Some(float_value),
                        ScriptValue::IntegerNumber(integer_value) => Some(integer_value as f64),
                        _ => None,
                    };
                    if let Some(slot_float) = slot_float
                        && let Some(middle_float) = compute_float_step(
                            first_operator,
                            is_first_turned,
                            slot_float,
                            f64::from_bits(first_bits),
                        )
                        && let Some(float_result) = compute_float_step(
                            second_operator,
                            is_second_turned,
                            middle_float,
                            f64::from_bits(second_bits),
                        )
                    {
                        self.write_float(target_slot, float_result);
                        skip_steps!(1);
                    }
                    go_to_found!(self.run_first_step(block_index, find_next_index!()))
                }
                RunInstruction::FloatSlotsThen {
                    first_operator,
                    second_operator,
                    is_second_turned,
                    left_slot,
                    right_slot,
                    target_slot,
                    float_bits,
                } => {
                    let float_pair = match (
                        &self.slot_cells[left_slot as usize],
                        &self.slot_cells[right_slot as usize],
                    ) {
                        (
                            ScriptValue::FloatNumber(left_float),
                            ScriptValue::FloatNumber(right_float),
                        ) => Some((*left_float, *right_float)),
                        (
                            ScriptValue::FloatNumber(left_float),
                            ScriptValue::IntegerNumber(right_number),
                        ) => Some((*left_float, *right_number as f64)),
                        (
                            ScriptValue::IntegerNumber(left_number),
                            ScriptValue::FloatNumber(right_float),
                        ) => Some((*left_number as f64, *right_float)),
                        _ => None,
                    };
                    let middle_float = match float_pair {
                        Some((left_float, right_float)) => {
                            compute_float_step(first_operator, false, left_float, right_float)
                        }
                        // Two whole numbers, `true`, `false`, `null` and
                        // strings that are numbers, as the first step takes
                        // them with no message: its number, then a float.
                        None => compute_plain_middle(
                            first_operator,
                            &self.slot_cells[left_slot as usize],
                            &self.slot_cells[right_slot as usize],
                        ),
                    };
                    if let Some(middle_float) = middle_float
                        && let Some(float_result) = compute_float_step(
                            second_operator,
                            is_second_turned,
                            middle_float,
                            f64::from_bits(float_bits),
                        )
                    {
                        self.write_float(target_slot, float_result);
                        skip_steps!(1);
                    }
                    go_to_found!(self.run_first_step(block_index, find_next_index!()))
                }
                RunInstruction::FloatConstant {
                    arithmetic_operator,
                    is_turned,
                    target_slot,
                    left_slot,
                    float_bits,
                } => {
                    let slot_float = match self.slot_cells[left_slot as usize] {
                        ScriptValue::FloatNumber(float_value) => Some(float_value),
                        ScriptValue::IntegerNumber(integer_value) => Some(integer_value as f64),
                        _ => None,
                    };
                    if let Some(slot_float) = slot_float {
                        let constant_float = f64::from_bits(float_bits);
                        let (left_float, right_float) = if is_turned {
                            (constant_float, slot_float)
                        } else {
                            (slot_float, constant_float)
                        };
                        let float_result = match arithmetic_operator {
                            ArithmeticOperator::AddOperator => Some(left_float + right_float),
                            ArithmeticOperator::SubtractOperator => Some(left_float - right_float),
                            ArithmeticOperator::MultiplyOperator => Some(left_float * right_float),
                            ArithmeticOperator::DivideOperator if right_float != 0.0 => {
                                Some(left_float / right_float)
                            }
                            _ => None,
                        };
                        if let Some(float_result) = float_result {
                            self.write_float(target_slot, float_result);
                            go_next!()
                        }
                    }
                    go_to_found!(self.run_first_step(block_index, find_next_index!()))
                }
                RunInstruction::ArithmeticItem {
                    arithmetic_operator,
                    is_turned,
                    target_slot,
                    left_slot,
                    constant_index,
                } => {
                    let (slot_value, constant_value) = (
                        &self.slot_cells[left_slot as usize],
                        &self.constant_values[constant_index as usize],
                    );
                    let float_result = if is_turned {
                        compute_floats(arithmetic_operator, constant_value, slot_value)
                    } else {
                        compute_floats(arithmetic_operator, slot_value, constant_value)
                    };
                    if let Some(number_value) = float_result {
                        self.write_number(target_slot, number_value);
                        go_next!()
                    }
                    let (slot_operand, constant_operand) = (
                        ValueOperand::SlotValue(left_slot),
                        ValueOperand::ConstantItem(constant_index),
                    );
                    let (left_operand, right_operand) = if is_turned {
                        (constant_operand, slot_operand)
                    } else {
                        (slot_operand, constant_operand)
                    };
                    self.compute_general(
                        arithmetic_operator,
                        target_slot,
                        left_operand,
                        right_operand,
                    )
                }
                RunInstruction::ArithmeticConstant {
                    arithmetic_operator,
                    target_slot,
                    left_slot,
                    right_number,
                } => match self.read_integer(left_slot) {
                    Some(left_number)
                        if let Some(number_value) =
                            compute_integers(arithmetic_operator, left_number, right_number) =>
                    {
                        self.write_number(target_slot, number_value);
                        go_next!()
                    }
                    _ if let Some(number_value) = compute_floats(
                        arithmetic_operator,
                        &self.slot_cells[left_slot as usize],
                        &ScriptValue::IntegerNumber(right_number),
                    ) =>
                    {
                        self.write_number(target_slot, number_value);
                        go_next!()
                    }
                    _ => self.compute_general(
                        arithmetic_operator,
                        target_slot,
                        ValueOperand::SlotValue(left_slot),
                        ValueOperand::ConstantValue(right_number),
                    ),
                },
                RunInstruction::TurnedArithmetic {
                    arithmetic_operator,
                    target_slot,
                    left_number,
                    right_slot,
                } => {
                    let right_number = match self.slot_cells[right_slot as usize] {
                        ScriptValue::IntegerNumber(right_number) => Some(right_number),
                        // `<=>` compares with one as `true` and `false` do.
                        ScriptValue::BooleanValue(is_true)
                            if arithmetic_operator != ArithmeticOperator::OrderOperator =>
                        {
                            Some(i64::from(is_true))
                        }
                        _ => None,
                    };
                    match right_number.and_then(|right_number| {
                        compute_integers(arithmetic_operator, left_number, right_number)
                    }) {
                        Some(number_value) => {
                            self.write_number(target_slot, number_value);
                            go_next!()
                        }
                        None => self.compute_general(
                            arithmetic_operator,
                            target_slot,
                            ValueOperand::ConstantValue(left_number),
                            ValueOperand::SlotValue(right_slot),
                        ),
                    }
                }
                RunInstruction::IncrementJumpIfBelow {
                    variable_slot,
                    limit_value,
                    target_index,
                    compare_index,
                    turns_numbers,
                } => match self.read_integer(variable_slot) {
                    Some(old_number) if old_number < i64::MAX => {
                        self.write_slot(variable_slot, ScriptValue::IntegerNumber(old_number + 1));
                        // A branch, not a conditional move: the next
                        // step's index must not wait on this value.
                        if old_number + 1 < limit_value {
                            turn_loop!(target_index, turns_numbers);
                        }
                        core::hint::cold_path();
                        go_to!(compare_index + 1)
                    }
                    // Another type, no value, or a float to come: the
                    // increment as it is, then the jump.
                    _ => {
                        // Where the increment is, in a copy of this step too.
                        left_items = run_instruction_items[compare_index as usize..].iter();
                        self.step_variable(StepDirection::StepUp, variable_slot)
                            .and_then(|_| self.check_notices())
                    }
                },
                RunInstruction::JumpCompareNumber {
                    comparison_operator,
                    jump_when,
                    jump_mask,
                    variable_slot,
                    right_number,
                    target_index,
                } => match self.read_integer(variable_slot) {
                    Some(left_number) => {
                        go_to_if!(
                            is_jump_taken(jump_mask, left_number, right_number),
                            target_index
                        )
                    }
                    None => go_to_found!(self.run_general_step(
                        CodeInstruction::JumpIfCompare {
                            comparison_operator,
                            jump_when,
                            left_operand: ValueOperand::SlotValue(variable_slot),
                            right_operand: ValueOperand::ConstantValue(right_number),
                            target_index,
                        },
                        find_next_index!(),
                    )),
                },
                RunInstruction::JumpCompareLoopEnd {
                    comparison_operator,
                    jump_when,
                    jump_mask,
                    variable_slot,
                    right_number,
                    loop_end_index,
                    loop_slot,
                    limit_value,
                    loop_start_index,
                } => match self.read_integer(variable_slot) {
                    Some(left_number) => {
                        if is_jump_taken(jump_mask, left_number, right_number) {
                            match self.read_integer(loop_slot) {
                                // `old + 1 < limit`, with no overflow.
                                Some(old_number) if old_number < limit_value.saturating_sub(1) => {
                                    self.write_slot(
                                        loop_slot,
                                        ScriptValue::IntegerNumber(old_number + 1),
                                    );
                                    go_to!(loop_start_index);
                                }
                                // The last turn, another type or a float
                                // to come: the loop end on its own.
                                _ => {
                                    core::hint::cold_path();
                                    go_to!(loop_end_index);
                                }
                            }
                        }
                        go_next!()
                    }
                    None => go_to_found!(self.run_general_step(
                        CodeInstruction::JumpIfCompare {
                            comparison_operator,
                            jump_when,
                            left_operand: ValueOperand::SlotValue(variable_slot),
                            right_operand: ValueOperand::ConstantValue(right_number),
                            target_index: loop_end_index,
                        },
                        find_next_index!(),
                    )),
                },
                RunInstruction::JumpAlways { target_index } => {
                    go_to!(target_index)
                }
                RunInstruction::ModuloNumber {
                    target_slot,
                    left_slot,
                    divisor_number,
                    divisor_magic,
                } => match self.read_integer(left_slot) {
                    Some(left_number)
                        if let Some(remainder_number) =
                            take_remainder(left_number, divisor_number, divisor_magic) =>
                    {
                        self.write_slot(target_slot, ScriptValue::IntegerNumber(remainder_number));
                        go_next!()
                    }
                    _ => self.compute_modulo(target_slot, left_slot, divisor_number),
                },
                RunInstruction::DivideNumber {
                    target_slot,
                    left_slot,
                    divisor_number,
                    divisor_magic,
                } => match self.read_integer(left_slot) {
                    Some(left_number)
                        if let Some(number_value) =
                            divide_number(left_number, divisor_number, divisor_magic) =>
                    {
                        self.write_number(target_slot, number_value);
                        go_next!()
                    }
                    _ if let Some(number_value) = compute_floats(
                        ArithmeticOperator::DivideOperator,
                        &self.slot_cells[left_slot as usize],
                        &ScriptValue::IntegerNumber(i64::from(divisor_number)),
                    ) =>
                    {
                        self.write_number(target_slot, number_value);
                        go_next!()
                    }
                    _ => self.compute_general(
                        ArithmeticOperator::DivideOperator,
                        target_slot,
                        ValueOperand::SlotValue(left_slot),
                        ValueOperand::ConstantValue(i64::from(divisor_number)),
                    ),
                },
                RunInstruction::ModuloTwiceJump {
                    target_slot,
                    left_slot,
                    divisor_number,
                    divisor_magic,
                    second_divisor,
                    second_magic,
                    jump_mask,
                    right_number,
                    target_index,
                } => match self.read_integer(left_slot) {
                    Some(left_number)
                        if let Some(remainder_number) =
                            take_remainder(left_number, divisor_number, divisor_magic)
                            && let Some(second_remainder) =
                                take_remainder(remainder_number, second_divisor, second_magic) =>
                    {
                        self.write_slot(target_slot, ScriptValue::IntegerNumber(remainder_number));
                        // Past the second step and its jump.
                        go_to_if!(
                            is_jump_taken(jump_mask, second_remainder, right_number),
                            target_index,
                            2
                        )
                    }
                    // The first `%` as it is; the second step runs next.
                    _ => self.compute_modulo(target_slot, left_slot, divisor_number),
                },
                RunInstruction::ModuloCompareJump {
                    target_slot,
                    left_slot,
                    divisor_number,
                    divisor_magic,
                    jump_mask,
                    right_number,
                    target_index,
                    keeps_remainder,
                } => match self.read_integer(left_slot) {
                    Some(left_number)
                        if let Some(remainder_number) =
                            take_remainder(left_number, divisor_number, divisor_magic) =>
                    {
                        if keeps_remainder {
                            self.write_slot(
                                target_slot,
                                ScriptValue::IntegerNumber(remainder_number),
                            );
                        }
                        go_to_if!(
                            is_jump_taken(jump_mask, remainder_number, right_number),
                            target_index,
                            1
                        )
                    }
                    // The `%` as it is, then the jump after it.
                    _ => self.compute_modulo(target_slot, left_slot, divisor_number),
                },
                RunInstruction::CopyConstant {
                    target_slot,
                    constant_index,
                } => {
                    self.copy_constant(target_slot, constant_index);
                    go_next!()
                }
                RunInstruction::NotSlot {
                    target_slot,
                    source_slot,
                } => {
                    let is_false = match self.slot_cells[source_slot as usize] {
                        ScriptValue::BooleanValue(boolean_value) => Some(!boolean_value),
                        ScriptValue::NullValue => Some(true),
                        ScriptValue::IntegerNumber(integer_value) => Some(integer_value == 0),
                        _ => None,
                    };
                    match is_false {
                        Some(not_result) => {
                            self.write_slot(target_slot, ScriptValue::BooleanValue(not_result));
                            go_next!()
                        }
                        None => go_to_found!(self.run_general_step(
                            CodeInstruction::NotValue {
                                target_slot,
                                source_operand: ValueOperand::SlotValue(source_slot),
                            },
                            find_next_index!(),
                        )),
                    }
                }
                RunInstruction::CopySlot {
                    target_slot,
                    source_slot,
                } => match &self.slot_cells[source_slot as usize] {
                    ScriptValue::IntegerNumber(copied_number) => {
                        let copied_number = *copied_number;
                        self.write_slot(target_slot, ScriptValue::IntegerNumber(copied_number));
                        go_next!()
                    }
                    ScriptValue::NoValue => Err(InstructionFailure::UnsetOperand(0)),
                    source_value => {
                        let copied_value = source_value.clone();
                        self.write_slot(target_slot, copied_value);
                        go_next!()
                    }
                },
                RunInstruction::StepAlone {
                    step_direction,
                    variable_slot,
                } => match (self.read_integer(variable_slot), step_direction) {
                    (Some(old_number), StepDirection::StepUp) if old_number < i64::MAX => {
                        self.write_slot(variable_slot, ScriptValue::IntegerNumber(old_number + 1));
                        go_next!()
                    }
                    (Some(old_number), StepDirection::StepDown) if old_number > i64::MIN => {
                        self.write_slot(variable_slot, ScriptValue::IntegerNumber(old_number - 1));
                        go_next!()
                    }
                    _ if let ScriptValue::FloatNumber(old_number) =
                        self.slot_cells[variable_slot as usize] =>
                    {
                        let new_number = match step_direction {
                            StepDirection::StepUp => old_number + 1.0,
                            StepDirection::StepDown => old_number - 1.0,
                        };
                        self.slot_cells[variable_slot as usize] =
                            ScriptValue::FloatNumber(new_number);
                        go_next!()
                    }
                    _ => self
                        .step_variable(step_direction, variable_slot)
                        .and_then(|_| self.check_notices()),
                },
                RunInstruction::JumpIfBelow {
                    variable_slot,
                    limit_value,
                    target_index,
                } => match self.read_integer(variable_slot) {
                    Some(variable_number) => {
                        go_to_if!(variable_number < limit_value, target_index)
                    }
                    None => go_to_found!(self.jump_general(
                        ValueOperand::SlotValue(variable_slot),
                        ValueOperand::ConstantValue(limit_value),
                        target_index,
                        find_next_index!(),
                    )),
                },
                RunInstruction::CallDirect {
                    function_block,
                    frame_size,
                    argument_slots,
                    argument_kinds,
                    argument_count,
                    parameter_count,
                    kept_count_slot,
                    target_slot,
                    finish_index,
                } => {
                    if argument_count == parameter_count
                        && kept_count_slot == u32::MAX
                        && self.start_slot_call(
                            (
                                function_block,
                                frame_size,
                                &argument_slots,
                                argument_kinds,
                                argument_count,
                                target_slot,
                            ),
                            (
                                block_index,
                                run_instruction_items,
                                finish_index as usize + 1,
                            ),
                        )
                    {
                        go_into_block!(function_block as usize)
                    }
                    match self.start_direct_call(
                        (
                            function_block,
                            frame_size,
                            argument_slots,
                            argument_kinds,
                            (argument_count, parameter_count, kept_count_slot),
                            target_slot,
                        ),
                        (
                            block_index,
                            run_instruction_items,
                            finish_index as usize + 1,
                        ),
                    ) {
                        Ok(()) => go_into_block!(function_block as usize),
                        Err((instruction_failure, failure_index)) => {
                            left_items = run_instruction_items[failure_index + 1..].iter();
                            Err(instruction_failure)
                        }
                    }
                }
                RunInstruction::CallLight { finish_index, .. } => {
                    let return_index = finish_index as usize + 1;
                    match self.run_light_call(
                        run_instruction,
                        block_index,
                        run_instruction_items,
                        return_index,
                    ) {
                        LightExit::CallReturned => go_to!(return_index),
                        LightExit::HandedBack => {
                            let run_index;
                            (block_index, run_index) = self.handed_place;
                            run_instruction_items = &self.run_block_items[block_index];
                            left_items = run_instruction_items[run_index..].iter();
                            continue 'step_loop;
                        }
                        LightExit::NotStarted => {}
                    }
                    match self.start_unlit_call(
                        run_instruction,
                        block_index,
                        run_instruction_items,
                        return_index,
                    ) {
                        Ok(function_block) => go_into_block!(function_block),
                        Err((instruction_failure, failure_index)) => {
                            left_items = run_instruction_items[failure_index + 1..].iter();
                            Err(instruction_failure)
                        }
                    }
                }
                RunInstruction::ReadCached {
                    target_slot,
                    name_operand,
                    cache_index,
                } => match &self.constant_cache_items[cache_index as usize] {
                    Some(cached_value) => {
                        let constant_value = cached_value.clone();
                        self.write_slot(target_slot, constant_value);
                        go_next!()
                    }
                    None => go_to_found!(self.run_general_step(
                        CodeInstruction::ReadConstant {
                            target_slot,
                            name_operand,
                            cache_index,
                        },
                        find_next_index!(),
                    )),
                },
                RunInstruction::ReturnSlot { return_slot } => {
                    match core::mem::replace(
                        &mut self.slot_cells[return_slot as usize],
                        ScriptValue::NoValue,
                    ) {
                        ScriptValue::NoValue => Err(InstructionFailure::UnsetOperand(0)),
                        // The frame ends now: its value moves, and the
                        // caller goes on in the same loop.
                        return_value => {
                            let return_index;
                            (block_index, run_instruction_items, return_index) =
                                self.leave_function(return_value);
                            self.running_block = block_index;
                            left_items = run_instruction_items[return_index..].iter();
                            continue 'step_loop;
                        }
                    }
                }
                RunInstruction::ReturnConstant { return_operand } => {
                    let return_value = match return_operand {
                        ValueOperand::ConstantValue(integer_value) => {
                            ScriptValue::IntegerNumber(integer_value)
                        }
                        ValueOperand::ConstantItem(constant_index) => {
                            self.constant_values[constant_index as usize].clone()
                        }
                        ValueOperand::SlotValue(_) => unreachable!("a slot returns by ReturnSlot"),
                    };
                    let return_index;
                    (block_index, run_instruction_items, return_index) =
                        self.leave_function(return_value);
                    self.running_block = block_index;
                    left_items = run_instruction_items[return_index..].iter();
                    continue 'step_loop;
                }
                RunInstruction::CompareNumberInto {
                    comparison_operator,
                    true_mask,
                    target_slot,
                    left_slot,
                    right_number,
                } => match self.read_integer(left_slot) {
                    Some(left_number) => {
                        self.write_slot(
                            target_slot,
                            ScriptValue::BooleanValue(is_jump_taken(
                                true_mask,
                                left_number,
                                right_number,
                            )),
                        );
                        go_next!()
                    }
                    None => go_to_found!(self.run_general_step(
                        CodeInstruction::CompareValues {
                            comparison_operator,
                            target_slot,
                            left_operand: ValueOperand::SlotValue(left_slot),
                            right_operand: ValueOperand::ConstantValue(right_number),
                        },
                        find_next_index!(),
                    )),
                },
                RunInstruction::CopyNumber {
                    target_slot,
                    copied_number,
                    next_index,
                } => {
                    self.write_slot(target_slot, ScriptValue::IntegerNumber(copied_number));
                    go_to!(next_index)
                }
                RunInstruction::CopyConstantTo {
                    target_slot,
                    constant_index,
                    next_index,
                } => {
                    self.copy_constant(target_slot, constant_index);
                    go_to!(next_index)
                }
                RunInstruction::AddTwice {
                    first_slot,
                    first_number,
                    second_slot,
                    second_number,
                } => {
                    if add_to_slot(&mut self.slot_cells, first_slot, first_number) {
                        if add_to_slot(&mut self.slot_cells, second_slot, second_number) {
                            left_items.next();
                        }
                        // The second step as it is.
                        go_next!()
                    }
                    go_to_found!(self.run_first_step(block_index, find_next_index!()))
                }
                RunInstruction::EnterLoop {
                    compare_test,
                    left_slot,
                    right_value,
                    test_index,
                } => match right_value.test_numbers(
                    &self.slot_cells,
                    left_slot,
                    compare_test.jump_mask,
                ) {
                    Some(true) => go_next!(),
                    Some(false) => go_to!(test_index + 1),
                    None => go_to!(test_index),
                },
                RunInstruction::CopySlotJump {
                    target_slot,
                    source_slot,
                    target_index,
                } => match view_set_value(&self.slot_cells[source_slot as usize]) {
                    Some(copied_value) => {
                        self.write_slot(target_slot, copied_value);
                        go_to!(target_index)
                    }
                    // As a CopySlot: the warning, then the jump runs.
                    None => Err(InstructionFailure::UnsetOperand(0)),
                },
                RunInstruction::CopyIfMissing {
                    checked_slot,
                    target_slot,
                    source_slot,
                    present_index,
                    missing_index,
                } => {
                    if matches!(
                        self.slot_cells[checked_slot as usize],
                        ScriptValue::NoValue | ScriptValue::NullValue
                    ) {
                        // A value with none runs as its own step.
                        if let Some(copied_value) =
                            view_set_value(&self.slot_cells[source_slot as usize])
                        {
                            self.write_slot(target_slot, copied_value);
                            go_to!(missing_index);
                        }
                        go_next!();
                    }
                    go_to!(present_index)
                }
                RunInstruction::CopyIfTrue {
                    condition_slot,
                    target_slot,
                    true_index,
                    false_index,
                } => match self.read_integer(condition_slot) {
                    Some(0) => {
                        go_to!(false_index)
                    }
                    Some(condition_number) => {
                        self.write_slot(target_slot, ScriptValue::IntegerNumber(condition_number));
                        go_to!(true_index)
                    }
                    // The jump as it is; the copy runs next.
                    None => go_to_found!(self.run_first_step(block_index, find_next_index!())),
                },
                RunInstruction::JumpLoopEnd {
                    is_turning: true, ..
                } => {
                    let next_index = find_next_index!();
                    match turn_compare_loop(
                        &mut self.slot_cells,
                        self.constant_values,
                        run_instruction_items,
                        next_index - 1,
                    ) {
                        Some(found_index) => go_to!(found_index),
                        // Values of other types: the comparison alone.
                        None => go_to_found!(self.run_first_step(block_index, next_index)),
                    }
                }
                RunInstruction::JumpLoopEnd {
                    compare_test,
                    is_turning: false,
                    left_slot,
                    right_value,
                    then_step,
                    else_step,
                    else_index,
                    loop_end_index,
                } => {
                    let slot_cells = &mut self.slot_cells[..];
                    let is_taken = compare_test.test_jump(
                        slot_cells,
                        self.constant_values,
                        left_slot,
                        right_value,
                    );
                    if is_taken == Some(true) {
                        if !else_step.run_step(slot_cells) {
                            go_to!(else_index);
                        }
                    } else if is_taken == Some(false) {
                        core::hint::cold_path();
                        if !then_step.run_step(slot_cells) {
                            go_next!();
                        }
                    }
                    if is_taken.is_none() {
                        go_to_found!(self.run_first_step(block_index, find_next_index!()))
                    } else if let Some(loop_end) =
                        LoopEnd::find_loop_end(run_instruction_items.get(loop_end_index as usize))
                        && loop_end
                            .count_turn(slot_cells, loop_end.loop_limit.read_turn_limit(slot_cells))
                    {
                        turn_loop!(loop_end.start_index, loop_end.turns_numbers)
                    } else {
                        // The last turn: counted here, as the loop's end
                        // would, and on past it.
                        if let Some(&RunInstruction::IncrementJumpIfBelow {
                            variable_slot,
                            compare_index,
                            ..
                        }) = run_instruction_items.get(loop_end_index as usize)
                            && let ScriptValue::IntegerNumber(loop_number) =
                                &mut slot_cells[variable_slot as usize]
                            && *loop_number < i64::MAX
                        {
                            *loop_number += 1;
                            go_to!(compare_index + 1)
                        }
                        core::hint::cold_path();
                        go_to!(loop_end_index)
                    }
                }
                RunInstruction::JumpTwiceLoopEnd { .. } => {
                    let next_index = find_next_index!();
                    match turn_twice_loop(
                        &mut self.slot_cells,
                        self.constant_values,
                        run_instruction_items,
                        next_index - 1,
                    ) {
                        Some(found_index) => go_to!(found_index),
                        None => go_to_found!(self.run_first_step(block_index, next_index)),
                    }
                }
                RunInstruction::JumpTwice {
                    first_test,
                    second_test,
                    is_either,
                    first_left,
                    first_right,
                    second_left,
                    second_right,
                    target_index,
                } => {
                    match first_test.test_jump(
                        &self.slot_cells,
                        self.constant_values,
                        first_left,
                        first_right,
                    ) {
                        // Past the second comparison, into the `if`.
                        Some(true) if is_either => {
                            skip_steps!(1);
                        }
                        Some(true) => go_to!(target_index),
                        Some(false)
                            if let Some(is_taken) = second_test.test_jump(
                                &self.slot_cells,
                                self.constant_values,
                                second_left,
                                second_right,
                            ) =>
                        {
                            go_to_if!(is_taken, target_index, 1)
                        }
                        // The first comparison alone; the second runs next.
                        _ => go_to_found!(self.run_first_step(block_index, find_next_index!())),
                    }
                }
                RunInstruction::CountLoop {
                    variable_slot,
                    loop_limit,
                    end_index,
                } => match turn_empty_loop(&mut self.slot_cells, variable_slot, loop_limit) {
                    Some(true) => go_to!(end_index),
                    // The time limit is looked at before each step.
                    Some(false) => go_to!(find_next_index!() - 1),
                    None => {
                        left_items = run_instruction_items[end_index as usize - 1..].iter();
                        self.step_variable(StepDirection::StepUp, variable_slot)
                            .and_then(|_| self.check_notices())
                    }
                },
                RunInstruction::IncrementJumpSlots {
                    variable_slot,
                    limit_slot,
                    target_index,
                    compare_index,
                    turns_numbers,
                } => match (
                    self.read_integer(variable_slot),
                    self.read_integer(limit_slot),
                ) {
                    (Some(old_number), Some(limit_number))
                        if old_number < i64::MAX && variable_slot != limit_slot =>
                    {
                        self.write_slot(variable_slot, ScriptValue::IntegerNumber(old_number + 1));
                        if old_number + 1 < limit_number {
                            turn_loop!(target_index, turns_numbers);
                        }
                        core::hint::cold_path();
                        go_to!(compare_index + 1)
                    }
                    // The increment as it is, then the jump.
                    _ => {
                        // Where the increment is, in a copy of this step too.
                        left_items = run_instruction_items[compare_index as usize..].iter();
                        self.step_variable(StepDirection::StepUp, variable_slot)
                            .and_then(|_| self.check_notices())
                    }
                },
                RunInstruction::JumpJoinedText {
                    comparison_operator,
                    jump_when,
                    prefix_index,
                    right_slot,
                    compared_index,
                    target_index,
                } => {
                    if let Some(is_true) = compare_joined_text(
                        comparison_operator,
                        &self.constant_values[prefix_index as usize],
                        &self.slot_cells[right_slot as usize],
                        &self.constant_values[compared_index as usize],
                    ) {
                        go_to_if!(is_true == jump_when, target_index, 1)
                    }
                    // The join as it is, then the comparison after it.
                    go_to_found!(self.run_first_step(block_index, find_next_index!()))
                }
                RunInstruction::JumpCompareText {
                    comparison_operator,
                    jump_when,
                    left_slot,
                    constant_index,
                    target_index,
                } => match (
                    &self.slot_cells[left_slot as usize],
                    &self.constant_values[constant_index as usize],
                ) {
                    (ScriptValue::TextString(left_text), ScriptValue::TextString(right_text)) => {
                        go_to_if!(
                            compare_text_values::<false>(
                                comparison_operator,
                                left_text,
                                right_text
                            ) == jump_when,
                            target_index
                        )
                    }
                    (left_value, right_value)
                        if let Some(is_true) =
                            compare_present_cells(comparison_operator, left_value, right_value) =>
                    {
                        go_to_if!(is_true == jump_when, target_index)
                    }
                    _ => go_to_found!(self.run_first_step(block_index, find_next_index!())),
                },
                RunInstruction::JumpCompareSlots {
                    comparison_operator,
                    jump_when,
                    jump_mask,
                    left_slot,
                    right_slot,
                    target_index,
                } => match read_number_pair(
                    &self.slot_cells[left_slot as usize],
                    &self.slot_cells[right_slot as usize],
                ) {
                    Some((left_number, right_number)) => {
                        go_to_if!(
                            is_jump_taken(jump_mask, left_number, right_number),
                            target_index
                        )
                    }
                    None if let (
                        ScriptValue::TextString(left_text),
                        ScriptValue::TextString(right_text),
                    ) = (
                        &self.slot_cells[left_slot as usize],
                        &self.slot_cells[right_slot as usize],
                    ) =>
                    {
                        go_to_if!(
                            compare_text_values::<false>(
                                comparison_operator,
                                left_text,
                                right_text
                            ) == jump_when,
                            target_index
                        )
                    }
                    None if let Some(is_true) = compare_present_cells(
                        comparison_operator,
                        &self.slot_cells[left_slot as usize],
                        &self.slot_cells[right_slot as usize],
                    ) =>
                    {
                        go_to_if!(is_true == jump_when, target_index)
                    }
                    None => match self.compare_slots(comparison_operator, left_slot, right_slot) {
                        Ok(is_true) => go_to_if!(is_true == jump_when, target_index),
                        Err(instruction_failure) => Err(instruction_failure),
                    },
                },
                RunInstruction::OrderSlots {
                    target_slot,
                    left_slot,
                    right_slot,
                } => match read_number_pair(
                    &self.slot_cells[left_slot as usize],
                    &self.slot_cells[right_slot as usize],
                ) {
                    Some((left_number, right_number)) => {
                        let value_order = left_number.cmp(&right_number) as i64;
                        self.write_slot(target_slot, ScriptValue::IntegerNumber(value_order));
                        go_next!()
                    }
                    None => self.order_slots(target_slot, left_slot, right_slot),
                },
                RunInstruction::CompareSlotsInto {
                    comparison_operator,
                    true_mask,
                    target_slot,
                    left_slot,
                    right_slot,
                    ..
                } => match read_number_pair(
                    &self.slot_cells[left_slot as usize],
                    &self.slot_cells[right_slot as usize],
                ) {
                    Some((left_number, right_number)) => {
                        let is_true = is_jump_taken(true_mask, left_number, right_number);
                        self.write_slot(target_slot, ScriptValue::BooleanValue(is_true));
                        go_next!()
                    }
                    None if let Some(is_true) = compare_present_cells(
                        comparison_operator,
                        &self.slot_cells[left_slot as usize],
                        &self.slot_cells[right_slot as usize],
                    ) =>
                    {
                        self.write_slot(target_slot, ScriptValue::BooleanValue(is_true));
                        go_next!()
                    }
                    None => self
                        .compare_slots(comparison_operator, left_slot, right_slot)
                        .map(|is_true| {
                            self.write_slot(target_slot, ScriptValue::BooleanValue(is_true));
                        }),
                },
                RunInstruction::ChoosePresentItem {
                    container_slot,
                    offset_slot,
                    jump_when,
                    target_slot,
                    first_constant,
                    second_constant,
                    end_index,
                    ..
                } if let Some(is_present) =
                    check_number_item(&self.slot_cells, container_slot, offset_slot) =>
                {
                    let constant_index = if is_present == jump_when {
                        second_constant
                    } else {
                        first_constant
                    };
                    self.copy_constant(target_slot, constant_index);
                    go_to!(end_index)
                }
                // Any other container or key: the read as it was, then
                // the step after it.
                RunInstruction::ChoosePresentItem {
                    checked_slot,
                    container_slot,
                    offset_slot,
                    is_key_moved,
                    ..
                } => {
                    if matches!(
                        self.slot_cells[container_slot as usize],
                        ScriptValue::ArrayItems(_)
                    ) && read_slot_item(
                        &mut self.slot_cells,
                        [checked_slot, container_slot, offset_slot],
                        OffsetReadKind::PresentTest,
                    ) {
                        go_next!();
                    }
                    let read_instruction = RunInstruction::ReadCharacterSlot {
                        target_slot: checked_slot,
                        container_slot,
                        offset_slot,
                        read_kind: OffsetReadKind::PresentTest,
                        is_key_moved,
                    };
                    go_to_found!(self.run_text_step(&read_instruction, find_next_index!()))
                }
                RunInstruction::ChoosePresent {
                    checked_slot,
                    jump_when,
                    target_slot,
                    first_constant,
                    second_constant,
                    end_index,
                } => {
                    let is_present = !matches!(
                        self.slot_cells[checked_slot as usize],
                        ScriptValue::NoValue | ScriptValue::NullValue
                    );
                    // The jump is taken, to the second copy, when the
                    // answer is `jump_when`.
                    let constant_index = if is_present == jump_when {
                        second_constant
                    } else {
                        first_constant
                    };
                    self.copy_constant(target_slot, constant_index);
                    go_to!(end_index)
                }
                RunInstruction::JumpIfPresent {
                    checked_slot,
                    jump_when,
                    target_index,
                } => {
                    go_to_if!(
                        matches!(
                            self.slot_cells[checked_slot as usize],
                            ScriptValue::NoValue | ScriptValue::NullValue
                        ) != jump_when,
                        target_index
                    )
                }
                RunInstruction::XorSlots {
                    target_slot,
                    left_slot,
                    right_slot,
                } => match (
                    &self.slot_cells[left_slot as usize],
                    &self.slot_cells[right_slot as usize],
                ) {
                    (ScriptValue::BooleanValue(is_left), ScriptValue::BooleanValue(is_right)) => {
                        let xor_number = i64::from(is_left != is_right);
                        self.write_slot(target_slot, ScriptValue::IntegerNumber(xor_number));
                        go_next!()
                    }
                    _ => self.compute_general(
                        ArithmeticOperator::LogicXorOperator,
                        target_slot,
                        ValueOperand::SlotValue(left_slot),
                        ValueOperand::SlotValue(right_slot),
                    ),
                },
                RunInstruction::JumpIfSlot {
                    condition_slot,
                    jump_when,
                    target_index,
                } => match self.slot_cells[condition_slot as usize] {
                    ScriptValue::IntegerNumber(condition_number) => {
                        go_to_if!((condition_number != 0) == jump_when, target_index)
                    }
                    ScriptValue::BooleanValue(is_true) => {
                        go_to_if!(is_true == jump_when, target_index)
                    }
                    _ => go_to_found!(self.run_general_step(
                        CodeInstruction::JumpIfValue {
                            condition_operand: ValueOperand::SlotValue(condition_slot),
                            jump_when,
                            target_index,
                        },
                        find_next_index!(),
                    )),
                },
                RunInstruction::ModuloCopyJump {
                    target_slot,
                    left_slot,
                    divisor_number,
                    divisor_magic,
                    copy_slot,
                    second_divisor,
                    second_magic,
                    jump_mask,
                    right_number,
                    target_index,
                } => match self.read_integer(left_slot) {
                    Some(left_number)
                        if let Some(remainder_number) =
                            take_remainder(left_number, divisor_number, divisor_magic)
                            && let Some(second_remainder) =
                                take_remainder(remainder_number, second_divisor, second_magic) =>
                    {
                        self.write_slot(target_slot, ScriptValue::IntegerNumber(remainder_number));
                        self.write_slot(copy_slot, ScriptValue::IntegerNumber(remainder_number));
                        // Past the copy, the second step and its jump.
                        go_to_if!(
                            is_jump_taken(jump_mask, second_remainder, i64::from(right_number)),
                            target_index,
                            3
                        )
                    }
                    // The first `%` as it is; the copy runs next.
                    _ => self.compute_modulo(target_slot, left_slot, divisor_number),
                },
                RunInstruction::RandomAdd {
                    target_slot,
                    left_slot,
                    random_slot,
                    low_value,
                    range_size,
                } => {
                    let picked_number = self.random_source.pick_from(low_value, range_size);
                    self.write_slot(random_slot, ScriptValue::IntegerNumber(picked_number));
                    // The number is picked once: another value, or a sum
                    // past the whole numbers, goes on at the addition.
                    match self.slot_cells[left_slot as usize] {
                        ScriptValue::IntegerNumber(left_number)
                            if let Some(sum_number) = left_number.checked_add(picked_number) =>
                        {
                            self.write_slot(target_slot, ScriptValue::IntegerNumber(sum_number));
                            skip_steps!(1);
                        }
                        // A float and the whole number: a float, as PHP adds them.
                        ScriptValue::FloatNumber(left_float) => {
                            let float_sum = left_float + picked_number as f64;
                            self.write_slot(target_slot, ScriptValue::FloatNumber(float_sum));
                            skip_steps!(1);
                        }
                        _ => go_next!(),
                    }
                }
                RunInstruction::CopyTwoSlots {
                    first_target,
                    first_source,
                    second_target,
                    second_source,
                } => match &self.slot_cells[first_source as usize] {
                    // As a CopySlot: the warning, then the second runs.
                    ScriptValue::NoValue => Err(InstructionFailure::UnsetOperand(0)),
                    first_value => {
                        let first_copy = first_value.clone();
                        self.write_slot(first_target, first_copy);
                        // A second with no value runs as its own step.
                        if let Some(second_copy) =
                            view_set_value(&self.slot_cells[second_source as usize])
                        {
                            self.write_slot(second_target, second_copy);
                            left_items.next();
                        }
                        go_next!()
                    }
                },
                RunInstruction::ArithmeticCached {
                    arithmetic_operator,
                    target_slot,
                    left_slot,
                    cached_slot,
                    cache_index,
                } => match (
                    &self.constant_cache_items[cache_index as usize],
                    self.read_integer(left_slot),
                ) {
                    (Some(ScriptValue::IntegerNumber(right_number)), Some(left_number))
                        if let Some(number_value) =
                            compute_integers(arithmetic_operator, left_number, *right_number) =>
                    {
                        let right_number = *right_number;
                        self.write_slot(cached_slot, ScriptValue::IntegerNumber(right_number));
                        self.write_number(target_slot, number_value);
                        skip_steps!(1);
                    }
                    // The constant's read as it is; the arithmetic runs next.
                    _ => go_to_found!(self.run_first_step(block_index, find_next_index!())),
                },
                RunInstruction::StepThenLoop {
                    step_slot,
                    variable_slot,
                    limit_value,
                    target_index,
                    compare_index,
                    turns_numbers,
                } => match self
                    .slot_cells
                    .get_disjoint_mut([step_slot as usize, variable_slot as usize])
                {
                    // Both hold whole numbers: changed where they are, with
                    // nothing to drop.
                    Ok(
                        [
                            ScriptValue::IntegerNumber(step_number),
                            ScriptValue::IntegerNumber(loop_number),
                        ],
                    ) if *step_number < i64::MAX && *loop_number < i64::MAX => {
                        *step_number += 1;
                        *loop_number += 1;
                        if *loop_number < limit_value {
                            turn_loop!(target_index, turns_numbers);
                        }
                        core::hint::cold_path();
                        go_to!(compare_index + 1)
                    }
                    // The step as it is; the loop's end runs next.
                    _ => go_to_found!(self.run_first_step(block_index, find_next_index!())),
                },
                RunInstruction::AddTwiceLoop {
                    first_slot,
                    first_number,
                    second_slot,
                    second_number,
                    variable_slot,
                    loop_limit,
                    target_index,
                    end_index,
                    turns_numbers,
                } => {
                    let slot_cells = &mut self.slot_cells[..];
                    if !add_to_slot(slot_cells, first_slot, first_number) {
                        // The first step as it is; the second runs next.
                        go_to_found!(self.run_first_step(block_index, find_next_index!()))
                    } else if !add_to_slot(slot_cells, second_slot, second_number) {
                        core::hint::cold_path();
                        go_next!()
                    } else if let ScriptValue::IntegerNumber(loop_number) =
                        slot_cells[variable_slot as usize]
                        && let Some(limit_number) = loop_limit.read_limit(slot_cells)
                    {
                        if loop_number < limit_number {
                            turn_loop!(target_index, turns_numbers);
                        }
                        core::hint::cold_path();
                        go_to!(end_index)
                    } else {
                        // The loop's test on its own.
                        core::hint::cold_path();
                        go_to!(end_index - 1)
                    }
                }
                RunInstruction::AddConstant {
                    target_slot,
                    left_slot,
                    right_number,
                    is_turned,
                } => match &self.slot_cells[left_slot as usize] {
                    ScriptValue::IntegerNumber(left_number)
                        if let Some(sum_number) = left_number.checked_add(right_number) =>
                    {
                        self.write_slot(target_slot, ScriptValue::IntegerNumber(sum_number));
                        go_next!()
                    }
                    // A sum past 64 bits: a float, as PHP's
                    // `fast_long_add_function` gives it.
                    &ScriptValue::IntegerNumber(left_number) => {
                        let float_sum = left_number as f64 + right_number as f64;
                        self.write_slot(target_slot, ScriptValue::FloatNumber(float_sum));
                        go_next!()
                    }
                    left_value
                        if let Some(number_value) = compute_floats(
                            ArithmeticOperator::AddOperator,
                            left_value,
                            &ScriptValue::IntegerNumber(right_number),
                        ) =>
                    {
                        self.write_number(target_slot, number_value);
                        go_next!()
                    }
                    _ => {
                        let (slot_operand, number_operand) = (
                            ValueOperand::SlotValue(left_slot),
                            ValueOperand::ConstantValue(right_number),
                        );
                        let (left_operand, right_operand) = if is_turned {
                            (number_operand, slot_operand)
                        } else {
                            (slot_operand, number_operand)
                        };
                        self.compute_general(
                            ArithmeticOperator::AddOperator,
                            target_slot,
                            left_operand,
                            right_operand,
                        )
                    }
                },
                RunInstruction::AddTwiceTo {
                    left_slot,
                    target_slot,
                    first_number,
                    second_number,
                } => {
                    if let Some(left_number) = self.read_integer(left_slot)
                        && let Some(middle_number) = left_number.checked_add(first_number)
                        && let Some(sum_number) = middle_number.checked_add(second_number)
                    {
                        if let ScriptValue::IntegerNumber(target_number) =
                            &mut self.slot_cells[target_slot as usize]
                        {
                            *target_number = sum_number;
                        } else {
                            self.write_slot(target_slot, ScriptValue::IntegerNumber(sum_number));
                        }
                        // The second step is done too.
                        left_items.next();
                        go_next!();
                    }
                    go_to_found!(self.run_first_step(block_index, find_next_index!()))
                }
                RunInstruction::ArithmeticTwice {
                    first_operator,
                    second_operator,
                    left_slot,
                    target_slot,
                    first_number,
                    second_number,
                } => {
                    if let Some(left_number) = self.read_integer(left_slot)
                        && let Some(NumberValue::IntegerNumber(middle_number)) =
                            compute_integers(first_operator, left_number, first_number)
                        && let Some(number_value) =
                            compute_integers(second_operator, middle_number, second_number)
                    {
                        self.write_number(target_slot, number_value);
                        // The second step is done too.
                        left_items.next();
                        go_next!();
                    }
                    go_to_found!(self.run_first_step(block_index, find_next_index!()))
                }
                RunInstruction::AddChain {
                    target_slot,
                    first_target,
                    ref slot_items,
                    slot_count,
                } => {
                    if let Some(sum_value) =
                        add_slot_numbers(&self.slot_cells, &slot_items[..slot_count as usize])
                    {
                        self.write_number(target_slot, sum_value);
                        left_items = left_items.as_slice()[slot_count as usize - 2..].iter();
                        go_next!();
                    }
                    let [left_slot, right_slot, ..] = *slot_items;
                    self.compute_general(
                        ArithmeticOperator::AddOperator,
                        first_target,
                        ValueOperand::SlotValue(left_slot),
                        ValueOperand::SlotValue(right_slot),
                    )
                }
                RunInstruction::FindFunctionNamed {
                    target_slot,
                    name_operand,
                    find_kind,
                    place_index,
                } => match self.find_function_at(name_operand, find_kind, place_index) {
                    Ok(function_number) => {
                        self.write_slot(target_slot, ScriptValue::IntegerNumber(function_number));
                        go_next!()
                    }
                    Err(instruction_failure) => Err(instruction_failure),
                },
                RunInstruction::CheckFunctionNamed {
                    target_slot,
                    checked_operand,
                    find_kind,
                } => self.check_named_function(target_slot, checked_operand, find_kind),
                RunInstruction::CopyThenCallFound {
                    source_slot,
                    argument_slot,
                    target_slot,
                    callee_slot,
                    turns_numbers,
                } => {
                    match self.copy_then_call_found(
                        [source_slot, argument_slot, target_slot, callee_slot],
                        (block_index, run_instruction_items, find_next_index!() + 1),
                    ) {
                        Ok(LightExit::CallReturned) => {
                            turn_loop!((find_next_index!() + 1) as u32, turns_numbers)
                        }
                        Ok(LightExit::HandedBack) => {
                            let run_index;
                            (block_index, run_index) = self.handed_place;
                            run_instruction_items = &self.run_block_items[block_index];
                            left_items = run_instruction_items[run_index..].iter();
                            continue 'step_loop;
                        }
                        Ok(LightExit::NotStarted) => go_next!(),
                        Err(instruction_failure) => Err(instruction_failure),
                    }
                }
                RunInstruction::CallFoundSlots {
                    target_slot,
                    callee_slot,
                    argument_slot,
                    argument_count,
                    turns_numbers,
                } => {
                    match self.run_light_found_call(
                        (target_slot, callee_slot, argument_slot, argument_count),
                        (block_index, run_instruction_items, find_next_index!()),
                    ) {
                        LightExit::CallReturned => {
                            turn_loop!(find_next_index!() as u32, turns_numbers)
                        }
                        LightExit::HandedBack => {
                            let run_index;
                            (block_index, run_index) = self.handed_place;
                            run_instruction_items = &self.run_block_items[block_index];
                            left_items = run_instruction_items[run_index..].iter();
                            continue 'step_loop;
                        }
                        LightExit::NotStarted => {}
                    }
                    if let Some(function_block) = self.start_found_call(
                        (target_slot, callee_slot, argument_slot, argument_count),
                        (block_index, run_instruction_items, find_next_index!()),
                    ) {
                        go_into_block!(function_block);
                    }
                    if self.read_known_constant((
                        target_slot,
                        callee_slot,
                        argument_slot,
                        argument_count,
                    )) {
                        go_next!()
                    }
                    go_to_found!(self.run_general_step(
                        CodeInstruction::CallFound {
                            target_slot,
                            callee_slot,
                            argument_slot,
                            argument_count,
                        },
                        find_next_index!(),
                    ))
                }
                RunInstruction::CountArgumentsIn { .. }
                | RunInstruction::ReadArgumentAt { .. }
                | RunInstruction::FindFunctionJoined { .. } => {
                    go_to_found!(self.run_argument_step(run_instruction, find_next_index!()))
                }
                RunInstruction::ReadByJoinedName {
                    target_slot,
                    join_slot,
                    constant_index,
                    right_slot,
                    frame_index,
                    place_index,
                } => {
                    let next_index = find_next_index!();
                    go_to_found!(self.read_by_joined_name(
                        [
                            target_slot,
                            join_slot,
                            constant_index,
                            right_slot,
                            frame_index,
                            place_index,
                        ],
                        next_index,
                    ))
                }
                RunInstruction::ExtractSlot {
                    target_slot,
                    array_slot,
                    copy_slot,
                    prefix_index,
                    frame_index,
                    place_index,
                    after_index,
                    extract_flags,
                } => {
                    if self.extract_slot(
                        target_slot,
                        array_slot,
                        (extract_flags, prefix_index),
                        (frame_index, place_index),
                    ) {
                        go_to!(after_index as usize)
                    }
                    match &self.slot_cells[array_slot as usize] {
                        ScriptValue::NoValue => Err(InstructionFailure::UnsetOperand(0)),
                        source_value => {
                            let copied_value = source_value.clone();
                            self.write_slot(copy_slot, copied_value);
                            go_next!()
                        }
                    }
                }
                RunInstruction::CountVariables {
                    target_slot,
                    frame_index,
                    after_index,
                } => {
                    self.count_variables(target_slot, frame_index);
                    go_to!(after_index as usize)
                }
                RunInstruction::AddGlobalJoined {
                    join_slot,
                    constant_index,
                    right_slot,
                    added_slot,
                    after_index,
                } => {
                    if self.add_global_joined(constant_index, right_slot, added_slot) {
                        go_to!(after_index as usize)
                    }
                    let next_index = find_next_index!();
                    go_to_found!(self.run_text_step(
                        &RunInstruction::JoinTextSlot {
                            target_slot: join_slot,
                            constant_index,
                            right_slot,
                        },
                        next_index,
                    ))
                }
                RunInstruction::ReadConstantNamed {
                    target_slot,
                    callee_slot,
                    function_number,
                    constant_name,
                    place_index,
                } => {
                    let next_index = find_next_index!();
                    if self.read_constant_at(target_slot, constant_name, place_index)
                        || self.read_constant_by_name(
                            target_slot,
                            (function_number, constant_name),
                            place_index,
                        )
                    {
                        go_to_found!(self.check_messages().map(|()| next_index + 2))
                    } else {
                        self.write_slot(callee_slot, ScriptValue::IntegerNumber(function_number));
                        go_next!()
                    }
                }
                RunInstruction::CheckJoinedName {
                    target_slot,
                    join_slot,
                    constant_index,
                    right_slot,
                } => {
                    let next_index = find_next_index!();
                    go_to_found!(self.check_joined_name(
                        [target_slot, join_slot, constant_index, right_slot],
                        next_index,
                    ))
                }
                RunInstruction::JoinTextSlot {
                    target_slot,
                    constant_index,
                    right_slot,
                } if let ScriptValue::IntegerNumber(right_number) =
                    self.slot_cells[right_slot as usize]
                    && self.join_number_quickly(target_slot, constant_index, right_number) =>
                {
                    go_next!()
                }
                // Arrays: at once in the usual cases (`item_steps.rs`).
                RunInstruction::ReadCharacterSlot {
                    target_slot,
                    container_slot,
                    offset_slot,
                    read_kind,
                    ..
                } if matches!(
                    self.slot_cells[container_slot as usize],
                    ScriptValue::ArrayItems(_)
                ) && read_slot_item(
                    &mut self.slot_cells,
                    [target_slot, container_slot, offset_slot],
                    read_kind,
                ) =>
                {
                    go_next!()
                }
                RunInstruction::ReadCharacterAt { container_slot, .. }
                | RunInstruction::WriteCharacter { container_slot, .. }
                    if matches!(
                        self.slot_cells[container_slot as usize],
                        ScriptValue::ArrayItems(_)
                    ) && run_item_quickly(
                        &mut self.slot_cells,
                        self.constant_values,
                        run_instruction_items,
                        find_next_index!() - 1,
                    )
                    .is_some() =>
                {
                    go_next!()
                }
                RunInstruction::ReadKnownItem {
                    target_slot,
                    container_slot,
                    known_key,
                    read_kind,
                } => {
                    if read_known_item(
                        &mut self.slot_cells,
                        self.constant_values,
                        [target_slot, container_slot],
                        (known_key, read_kind),
                    ) {
                        go_next!()
                    }
                    go_to_found!(self.run_general_step(
                        known_key.create_read(target_slot, container_slot, read_kind),
                        find_next_index!(),
                    ))
                }
                RunInstruction::WriteKnownItem {
                    container_slot,
                    known_key,
                    stored_operand,
                    is_moved,
                } => {
                    if write_known_item(
                        &mut self.slot_cells,
                        self.constant_values,
                        (container_slot, known_key),
                        (stored_operand, is_moved),
                    ) {
                        go_next!()
                    }
                    go_to_found!(self.run_general_step(
                        known_key.create_write(container_slot, stored_operand, is_moved),
                        find_next_index!(),
                    ))
                }
                // The step before it reads it, and goes past it.
                RunInstruction::KnownPathKey(_) => Ok(()),
                RunInstruction::CountSlot {
                    target_slot,
                    source_slot,
                } => {
                    if count_slot_items(&mut self.slot_cells, [target_slot, source_slot]) {
                        go_next!()
                    }
                    go_to_found!(self.run_general_step(
                        self.find_code_step(find_next_index!() - 1),
                        find_next_index!(),
                    ))
                }
                RunInstruction::WalkNext {
                    list_slot,
                    value_slot,
                    key_slot,
                    target_index,
                    turns_numbers,
                } => match walk_to_next(&mut self.slot_cells, [list_slot, value_slot, key_slot]) {
                    Some(true) => turn_loop!(target_index, turns_numbers),
                    Some(false) => go_next!(),
                    None => Err(create_text_failure()),
                },
                RunInstruction::ItemStep(code_instruction) => {
                    let next_index = find_next_index!();
                    match run_item_quickly(
                        &mut self.slot_cells,
                        self.constant_values,
                        run_instruction_items,
                        next_index - 1,
                    ) {
                        Some(found_index) if found_index == next_index => go_next!(),
                        Some(found_index) => go_to!(found_index),
                        None => {
                            go_to_found!(self.run_general_step(code_instruction, next_index))
                        }
                    }
                }
                RunInstruction::JoinTextSlot { .. }
                | RunInstruction::ReadCharacterAt { .. }
                | RunInstruction::ReadCharacterSlot { .. }
                | RunInstruction::JumpIfCharacter { .. }
                | RunInstruction::WriteCharacter { .. }
                | RunInstruction::JoinParts { .. } => {
                    go_to_found!(self.run_text_step(run_instruction, find_next_index!()))
                }
                RunInstruction::JoinTwoParts {
                    target_slot,
                    left_part,
                    right_part,
                } => {
                    if self.join_two_parts(target_slot, left_part, right_part) {
                        Ok(())
                    } else {
                        go_to_found!(self.run_general_step(
                            CodeInstruction::JoinValues {
                                target_slot,
                                left_operand: left_part.find_operand().expect("a part"),
                                right_operand: right_part.find_operand().expect("a part"),
                            },
                            find_next_index!(),
                        ))
                    }
                }
                RunInstruction::EchoSlot { slot_index } => {
                    if let ScriptValue::IntegerNumber(echo_number) =
                        self.slot_cells[slot_index as usize]
                    {
                        self.echo_number(echo_number)
                    } else {
                        go_to_found!(self.run_general_step(
                            CodeInstruction::EchoValue {
                                echo_operand: ValueOperand::SlotValue(slot_index),
                            },
                            find_next_index!(),
                        ))
                    }
                }
                RunInstruction::PrintText { text_index } => self.print_text(text_index),
                RunInstruction::ReadByName {
                    target_slot,
                    name_operand,
                    frame_index,
                    is_quiet,
                    is_taken,
                    place_index,
                } => {
                    if let ValueOperand::SlotValue(name_slot) = name_operand
                        && !is_taken
                        && self.read_named_quickly(target_slot, name_slot, frame_index, place_index)
                    {
                        go_next!()
                    }
                    self.read_by_name(target_slot, name_operand, frame_index, (is_quiet, is_taken))
                }
                RunInstruction::WriteByName {
                    name_operand,
                    source_operand,
                    frame_index,
                    place_index,
                } => {
                    if let (
                        ValueOperand::SlotValue(name_slot),
                        ValueOperand::SlotValue(source_slot),
                    ) = (name_operand, source_operand)
                        && self.write_named_quickly([
                            name_slot,
                            source_slot,
                            frame_index,
                            place_index,
                        ])
                    {
                        go_next!()
                    }
                    self.write_by_name(name_operand, source_operand, frame_index)
                }
                RunInstruction::SkipStep => go_next!(),
                RunInstruction::CheckArgument { slot_index } => {
                    if matches!(self.slot_cells[slot_index as usize], ScriptValue::NoValue) {
                        let pass_index = find_next_index!() - 1;
                        self.warn_unset_operand(block_index, pass_index, 0)
                            .map_err(InstructionFailure::RunStopped)
                    } else {
                        go_next!()
                    }
                }
                RunInstruction::ReadHandlerInto { target_slot } => {
                    let handler_name = self.shared_world.borrow().read_handler_name();
                    self.write_slot(
                        target_slot,
                        handler_name.map_or(ScriptValue::NullValue, ScriptValue::TextString),
                    );
                    go_next!()
                }
                RunInstruction::RestoreHandlerInto { target_slot } => {
                    self.shared_world.borrow_mut().restore_error_handler();
                    self.write_slot(target_slot, ScriptValue::BooleanValue(true));
                    go_next!()
                }
                RunInstruction::ListFilesInto {
                    target_slot,
                    callee_slot,
                    function_number,
                } => {
                    let kept_list = self.shared_world.borrow().find_kept_files();
                    match kept_list {
                        Some(path_list) => {
                            self.write_slot(target_slot, ScriptValue::ArrayItems(path_list));
                            skip_steps!(1)
                        }
                        None => {
                            self.write_slot(
                                callee_slot,
                                ScriptValue::IntegerNumber(function_number),
                            );
                            go_next!()
                        }
                    }
                }
                RunInstruction::CallOwnSlots { .. } => {
                    go_to_found!(self.run_own_step(run_instruction, find_next_index!()))
                }
                RunInstruction::CallOwnNumber { .. } => {
                    let call_index = find_next_index!();
                    let found_index = self.run_own_step(run_instruction, call_index);
                    if found_index.is_err() {
                        // What fails is the call, the step that stays:
                        // its line is the one PHP names.
                        left_items = run_instruction_items[call_index + 1..].iter();
                    }
                    go_to_found!(found_index)
                }
                RunInstruction::FillSlot { .. } | RunInstruction::FillKeptSlot { .. } => {
                    let next_index = find_next_index!();
                    go_to!(self.run_default_step(run_instruction, next_index))
                }
                RunInstruction::CallNamedSlots {
                    target_slot,
                    callee_slot,
                    argument_slot,
                    named_index,
                    turns_numbers,
                } => {
                    match self.run_named_call(
                        (target_slot, callee_slot, argument_slot, named_index),
                        (block_index, run_instruction_items, find_next_index!()),
                    ) {
                        LightExit::CallReturned => {
                            turn_loop!(find_next_index!() as u32, turns_numbers)
                        }
                        LightExit::HandedBack => {
                            let run_index;
                            (block_index, run_index) = self.handed_place;
                            run_instruction_items = &self.run_block_items[block_index];
                            left_items = run_instruction_items[run_index..].iter();
                            continue 'step_loop;
                        }
                        LightExit::NotStarted => {}
                    }
                    self.call_named(target_slot, callee_slot, argument_slot, named_index)
                }
                // `$GLOBALS['name']` of a variable with a value, a value
                // put in one, and a temporary value let go of: done here,
                // with none of the general step's work.
                RunInstruction::GeneralStep(CodeInstruction::ReadGlobal {
                    target_slot,
                    global_slot,
                    is_taken,
                    ..
                }) if let Some(found_value) = copy_or_take(
                    &mut self.find_script_cells()[global_slot as usize],
                    is_taken,
                ) =>
                {
                    self.write_slot(target_slot, found_value);
                    go_next!()
                }
                RunInstruction::GeneralStep(CodeInstruction::WriteGlobal {
                    global_slot,
                    source_operand: ValueOperand::SlotValue(source_slot),
                }) if !matches!(self.slot_cells[source_slot as usize], ScriptValue::NoValue) => {
                    let source_value = self.slot_cells[source_slot as usize].clone();
                    self.find_script_cells()[global_slot as usize] = source_value;
                    go_next!()
                }
                // `$GLOBALS[$name]` of a variable the script names, by a
                // name worked out: its slot is found by the place kept
                // for the name.
                RunInstruction::GeneralStep(CodeInstruction::ReadByName {
                    target_slot,
                    name_operand: ValueOperand::SlotValue(name_slot),
                    frame_index: GLOBAL_FRAME,
                    is_taken,
                    ..
                }) if self.read_global_quickly(target_slot, name_slot, is_taken) => go_next!(),
                RunInstruction::GeneralStep(CodeInstruction::WriteByName {
                    name_operand: ValueOperand::SlotValue(name_slot),
                    source_operand: ValueOperand::SlotValue(source_slot),
                    frame_index: GLOBAL_FRAME,
                }) if self.write_global_quickly(name_slot, source_slot) => go_next!(),
                RunInstruction::GeneralStep(CodeInstruction::UnsetSlot {
                    variable_slot,
                    keeps_room,
                }) => {
                    unset_slot_value(&mut self.slot_cells[variable_slot as usize], keeps_room);
                    go_next!()
                }
                RunInstruction::GeneralStep(code_instruction) => {
                    go_to_found!(self.run_general_step(code_instruction, find_next_index!()))
                }
            };
            match step_result {
                Ok(()) => go_next!(),
                Err(instruction_failure) => match self.handle_failure(
                    (block_index, run_instruction_items, find_next_index!()),
                    instruction_failure,
                ) {
                    Ok(next_index) => go_to!(next_index.min(run_instruction_items.len())),
                    Err(block_exit) => return block_exit,
                },
            }
        }
        Ok(BlockExit::BlockEnded)
    }

    /// What follows a step that failed, out of the way of
    /// [`Self::run_instructions`]'s loop: the index it goes on at, or why
    /// it leaves the block (`Ok` for a call that enters a function).
    /// `instruction_index` is the next one's, as the loop has it.
    #[cold]
    #[inline(never)]
    fn handle_failure(
        &mut self,
        (block_index, run_instruction_items, instruction_index): (
            usize,
            &'run [RunInstruction],
            usize,
        ),
        instruction_failure: InstructionFailure,
    ) -> Result<usize, Result<BlockExit, RunStop>> {
        let instruction_failure = match instruction_failure {
            InstructionFailure::EnterFunction(_) => instruction_failure,
            other_failure => {
                match self.recover_failure(block_index, instruction_index, other_failure) {
                    Ok(next_index) => return Ok(next_index),
                    Err(next_failure) => next_failure,
                }
            }
        };
        if let InstructionFailure::EnterFunction(function_block) = instruction_failure {
            self.enter_function((block_index, run_instruction_items, instruction_index));
            return Err(Ok(BlockExit::FunctionEntered(function_block)));
        }
        Err(Err(self.create_failure(
            block_index,
            instruction_index - 1,
            instruction_failure,
        )))
    }

    /// `func_num_args()` and `func_get_arg(<number>)` in a function that
    /// keeps its call's values, without the long way's steps: the index
    /// the run goes on at. Anything else (no function, a position past
    /// the values) goes the long way, which gives PHP's messages. And a
    /// [`RunInstruction::FindFunctionJoined`], which is here because a
    /// step of its own in the loop laid the loop's code out anew:
    /// `while-loops`, which has none, took 5% longer.
    #[inline(never)]
    fn run_argument_step(
        &mut self,
        run_instruction: &RunInstruction,
        instruction_index: usize,
    ) -> Result<usize, InstructionFailure> {
        match *run_instruction {
            RunInstruction::CountArgumentsIn {
                target_slot,
                frame_index,
            } => {
                if let Some(count_slot) =
                    self.bytecode_program.frame_items[frame_index as usize].argument_list_slot
                {
                    let argument_count = self.slot_cells[count_slot as usize].clone();
                    self.write_slot(target_slot, argument_count);
                    return Ok(instruction_index);
                }
                self.run_general_step(
                    CodeInstruction::CountArguments {
                        target_slot,
                        frame_index,
                    },
                    instruction_index,
                )
            }
            RunInstruction::ReadArgumentAt {
                target_slot,
                argument_position,
                frame_index,
            } => {
                let frame_layout = self.bytecode_program.frame_items[frame_index as usize];
                if let Some(count_slot) = frame_layout.argument_list_slot
                    && let ScriptValue::IntegerNumber(argument_count) =
                        self.slot_cells[count_slot as usize]
                    && i64::from(argument_position) < argument_count
                    && let Some(function_index) = frame_layout.function_index
                {
                    let parameter_count = self
                        .bytecode_program
                        .find_parameter_count(self.script_program, function_index as u32);
                    // As the long way: a parameter's value now, or one
                    // past them, kept at the frame's end.
                    let argument_value = if argument_position < parameter_count {
                        match &self.slot_cells[argument_position as usize] {
                            ScriptValue::NoValue => ScriptValue::NullValue,
                            parameter_value => parameter_value.clone(),
                        }
                    } else {
                        self.slot_cells[(frame_layout.slot_count + argument_position
                            - parameter_count) as usize]
                            .clone()
                    };
                    self.write_slot(target_slot, argument_value);
                    return Ok(instruction_index);
                }
                self.run_general_step(
                    CodeInstruction::ReadArgument {
                        target_slot,
                        position_operand: ValueOperand::ConstantValue(i64::from(argument_position)),
                        frame_index,
                    },
                    instruction_index,
                )
            }
            RunInstruction::FindFunctionJoined {
                target_slot,
                join_slot,
                constant_index,
                right_slot,
                find_kind,
                place_index,
            } => self.find_joined_function(
                [
                    target_slot,
                    join_slot,
                    constant_index,
                    right_slot,
                    place_index,
                ],
                find_kind,
                instruction_index,
            ),
            _ => unreachable!("an argument step"),
        }
    }

    /// A step that makes or reads a string, and the index of the next one.
    /// Kept out of the loop, as [`Self::run_general_step`] is: in it, these
    /// steps made a loop that has none of them about 5% slower.
    #[inline(never)]
    fn run_text_step(
        &mut self,
        run_instruction: &RunInstruction,
        mut instruction_index: usize,
    ) -> Result<usize, InstructionFailure> {
        let step_result = match *run_instruction {
            RunInstruction::JoinTextSlot {
                target_slot,
                constant_index,
                right_slot,
            } if target_slot != right_slot
                && let ScriptValue::TextString(left_text) =
                    &self.constant_values[constant_index as usize] =>
            {
                // The target is built where it is: its string is used
                // again when nothing else holds it.
                let left_bytes = left_text.find_bytes();
                let mut integer_buffer = [0; 20];
                let right_number = match &self.slot_cells[right_slot as usize] {
                    ScriptValue::IntegerNumber(right_number) => Some(Some(*right_number)),
                    ScriptValue::TextString(_) => Some(None),
                    _ => None,
                };
                let join_result = match right_number {
                    Some(Some(right_number)) => {
                        let right_bytes = format_integer(right_number, &mut integer_buffer);
                        let joined_length = left_bytes.len() + right_bytes.len();
                        Some(write_joined_text(
                            &mut self.slot_cells[target_slot as usize],
                            &[left_bytes, right_bytes],
                            joined_length,
                        ))
                    }
                    Some(None) => {
                        let Ok([target_value, right_value]) = self
                            .slot_cells
                            .get_disjoint_mut([target_slot as usize, right_slot as usize])
                        else {
                            unreachable!("the target is not the right side")
                        };
                        let ScriptValue::TextString(right_text) = &*right_value else {
                            unreachable!("matched as a string")
                        };
                        let right_bytes = right_text.find_bytes();
                        let joined_length = left_bytes.len() + right_bytes.len();
                        Some(write_joined_text(
                            target_value,
                            &[left_bytes, right_bytes],
                            joined_length,
                        ))
                    }
                    None => None,
                };
                match join_result {
                    Some(true) => Ok(()),
                    Some(false) => Err(create_text_failure()),
                    None => self
                        .run_general_step(
                            CodeInstruction::JoinValues {
                                target_slot,
                                left_operand: ValueOperand::ConstantItem(constant_index),
                                right_operand: ValueOperand::SlotValue(right_slot),
                            },
                            instruction_index,
                        )
                        .map(|next_index| instruction_index = next_index),
                }
            }
            RunInstruction::JoinTextSlot {
                target_slot,
                constant_index,
                right_slot,
            } => {
                let mut integer_buffer = [0; 20];
                // As in join_parts.
                let mut target_value = if target_slot == right_slot {
                    ScriptValue::NullValue
                } else {
                    core::mem::take(&mut self.slot_cells[target_slot as usize])
                };
                let text_pair = match (
                    &self.constant_values[constant_index as usize],
                    &self.slot_cells[right_slot as usize],
                ) {
                    (
                        ScriptValue::TextString(left_text),
                        ScriptValue::IntegerNumber(right_number),
                    ) => Some([
                        left_text.find_bytes(),
                        format_integer(*right_number, &mut integer_buffer),
                    ]),
                    (ScriptValue::TextString(left_text), ScriptValue::TextString(right_text)) => {
                        Some([left_text.find_bytes(), right_text.find_bytes()])
                    }
                    _ => None,
                };
                let join_result = text_pair.map(|text_items| {
                    let joined_length = text_items[0].len() + text_items[1].len();
                    write_joined_text(&mut target_value, &text_items, joined_length)
                });
                if target_slot != right_slot || join_result == Some(true) {
                    self.write_slot(target_slot, target_value);
                }
                match join_result {
                    Some(true) => Ok(()),
                    Some(false) => Err(create_text_failure()),
                    None => self
                        .run_general_step(
                            CodeInstruction::JoinValues {
                                target_slot,
                                left_operand: ValueOperand::ConstantItem(constant_index),
                                right_operand: ValueOperand::SlotValue(right_slot),
                            },
                            instruction_index,
                        )
                        .map(|next_index| instruction_index = next_index),
                }
            }
            RunInstruction::ReadCharacterAt {
                target_slot,
                container_slot,
                offset_value,
                read_kind,
            } => match self.read_character(container_slot, offset_value) {
                Some(text_byte) => self.write_character(target_slot, text_byte),
                None => self
                    .run_general_step(
                        CodeInstruction::ReadOffset {
                            target_slot,
                            container_operand: ValueOperand::SlotValue(container_slot),
                            key_operand: ValueOperand::ConstantValue(offset_value),
                            read_kind,
                            is_compared: false,
                        },
                        instruction_index,
                    )
                    .map(|next_index| instruction_index = next_index),
            },
            RunInstruction::ReadCharacterSlot {
                target_slot,
                container_slot,
                offset_slot,
                read_kind,
                ..
            } => match self
                .read_integer(offset_slot)
                .and_then(|offset_value| self.read_character(container_slot, offset_value))
            {
                Some(text_byte) => self.write_character(target_slot, text_byte),
                None => self
                    .run_general_step(
                        CodeInstruction::ReadOffset {
                            target_slot,
                            container_operand: ValueOperand::SlotValue(container_slot),
                            key_operand: ValueOperand::SlotValue(offset_slot),
                            read_kind,
                            is_compared: false,
                        },
                        instruction_index,
                    )
                    .map(|next_index| instruction_index = next_index),
            },
            RunInstruction::JumpIfCharacter {
                target_slot,
                container_slot,
                character_key,
                text_byte,
                jumps_on_equal,
                read_kind,
                target_index,
            } => match self
                .read_character_key(character_key)
                .and_then(|offset_value| self.read_character(container_slot, offset_value))
            {
                Some(found_byte) => {
                    instruction_index = if (found_byte == text_byte) == jumps_on_equal {
                        target_index as usize
                    } else {
                        instruction_index + 1
                    };
                    Ok(())
                }
                None => self
                    .run_general_step(
                        CodeInstruction::ReadOffset {
                            target_slot,
                            container_operand: ValueOperand::SlotValue(container_slot),
                            key_operand: character_key.find_operand(),
                            read_kind,
                            is_compared: false,
                        },
                        instruction_index,
                    )
                    .map(|next_index| instruction_index = next_index),
            },
            RunInstruction::WriteCharacter {
                container_slot,
                character_key,
                stored_operand,
                is_moved,
            } => {
                if self.write_known_character(container_slot, character_key, stored_operand) {
                    Ok(())
                } else {
                    self.run_general_step(
                        CodeInstruction::WriteOffset {
                            result_slot: NO_RESULT_SLOT,
                            container_slot,
                            key_operand: character_key.find_operand(),
                            stored_operand,
                            is_moved,
                        },
                        instruction_index,
                    )
                    .map(|next_index| instruction_index = next_index)
                }
            }
            RunInstruction::JoinParts {
                target_slot,
                ref part_items,
                part_count,
                ..
            } => {
                let used_items = &part_items[..usize::from(part_count)];
                if join_known_parts(
                    &mut self.slot_cells,
                    self.constant_values,
                    target_slot,
                    used_items,
                ) {
                    Ok(())
                } else {
                    self.join_parts(target_slot, *part_items)
                }
            }
            _ => unreachable!("the loop runs the other steps"),
        };
        step_result.map(|()| instruction_index)
    }

    /// PHP's error for a `match` with no arm for its value.
    #[cold]
    #[inline(never)]
    fn describe_unmatched(&self, subject_operand: ValueOperand) -> InstructionFailure {
        let mut error_message = String::new();
        let subject_view = self
            .view_operand(subject_operand)
            .unwrap_or(ValueView::NullValue);
        let _ = write_unmatched_message(subject_view, &mut error_message);
        describe_failure(
            Some(Some(ThrownClass::UnhandledMatchError)),
            error_message,
            None,
        )
    }

    /// What `exit` with this value asks for.
    #[cold]
    #[inline(never)]
    fn request_exit(
        &self,
        own_name: &'static str,
        argument_view: Option<ValueView<'_>>,
    ) -> InstructionFailure {
        let mut value_buffer = ValueBuffer::default();
        let exit_request = convert_exit_argument(
            own_name,
            argument_view,
            &mut value_buffer,
            &self.notice_list,
        );
        InstructionFailure::ExitCalled(Box::new(match exit_request {
            ExitRequest::GiveStatus(exit_status) => (Some(exit_status), Vec::new()),
            ExitRequest::PrintText(text_bytes) => (None, text_bytes.to_vec()),
        }))
    }

    /// Runs an instruction with no faster form, and gives the index of the
    /// next one. Kept out of the loop, so the loop's own code stays small;
    /// the index goes in and out by value, so the loop keeps its own in a
    /// register instead of in memory.
    #[inline(never)]
    fn run_general_step(
        &mut self,
        code_instruction: CodeInstruction,
        mut next_index: usize,
    ) -> Result<usize, InstructionFailure> {
        let code_index = next_index - 1;
        let instruction_index = &mut next_index;
        let step_result = match code_instruction {
            CodeInstruction::SilenceStart { saved_slot } => {
                let mut shared_world = self.shared_world.borrow_mut();
                let error_level = shared_world.read_error_level();
                shared_world.write_error_level(error_level & SILENCE_MASK);
                drop(shared_world);
                self.write_slot(saved_slot, ScriptValue::IntegerNumber(error_level));
                Ok(())
            }
            CodeInstruction::SilenceEnd { saved_slot } => {
                // The level comes back unless the code inside set one
                // that reports more (PHP's `ZEND_END_SILENCE`).
                if let ScriptValue::IntegerNumber(saved_level) =
                    self.slot_cells[saved_slot as usize]
                {
                    let mut shared_world = self.shared_world.borrow_mut();
                    if shared_world.read_error_level() & !SILENCE_MASK == 0 {
                        shared_world.write_error_level(saved_level);
                    }
                }
                Ok(())
            }
            CodeInstruction::ArithmeticValue {
                arithmetic_operator,
                target_slot,
                left_operand,
                right_operand,
            } => self.compute_general(
                arithmetic_operator,
                target_slot,
                left_operand,
                right_operand,
            ),
            CodeInstruction::CompareValues {
                comparison_operator,
                target_slot,
                left_operand,
                right_operand,
            } => {
                let (left_view, right_view) =
                    self.view_operand_pair(left_operand, right_operand)?;
                let compare_result = compare_values(comparison_operator, left_view, right_view);
                self.write_slot(target_slot, ScriptValue::BooleanValue(compare_result));
                Ok(())
            }
            CodeInstruction::NotValue {
                target_slot,
                source_operand,
            } => {
                let Some(source_view) = self.view_operand(source_operand) else {
                    return Err(InstructionFailure::UnsetOperand(0));
                };
                let not_result = !test_condition(source_view, &self.notice_list);
                self.write_slot(target_slot, ScriptValue::BooleanValue(not_result));
                self.check_notices()
            }
            CodeInstruction::CastValue {
                cast_kind,
                target_slot,
                source_operand,
            } => {
                let cast_view = {
                    let Some(source_view) = self.view_operand(source_operand) else {
                        return Err(InstructionFailure::UnsetOperand(0));
                    };
                    cast_value(cast_kind, source_view, &self.notice_list)
                };
                let cast_result = match cast_view {
                    Some(ValueView::IntegerNumber(integer_value)) => {
                        ScriptValue::IntegerNumber(integer_value)
                    }
                    Some(ValueView::FloatNumber(float_value)) => {
                        ScriptValue::FloatNumber(float_value)
                    }
                    Some(ValueView::BooleanValue(boolean_value)) => {
                        ScriptValue::BooleanValue(boolean_value)
                    }
                    _ if cast_kind == CastKind::ArrayItems => {
                        match self.read_operand_value(source_operand)? {
                            array_value @ ScriptValue::ArrayItems(_) => array_value,
                            other_value => ScriptValue::ArrayItems(
                                create_item(other_value)
                                    .and_then(cast_to_array)
                                    .ok_or_else(create_text_failure)?,
                            ),
                        }
                    }
                    _ if cast_kind == CastKind::OwnKey => {
                        match self.read_operand_value(source_operand)? {
                            ScriptValue::BooleanValue(false) => {
                                ScriptValue::ArrayItems(ArrayValue::create_empty())
                            }
                            other_value => other_value,
                        }
                    }
                    // `(string)`: a string is shared, as it is.
                    _ => match self.read_operand_value(source_operand)? {
                        text_value @ ScriptValue::TextString(_) => text_value,
                        other_value => {
                            let mut value_buffer = ValueBuffer::default();
                            let value_text = format_value(
                                view_argument(&other_value),
                                &mut value_buffer,
                                &self.notice_list,
                            );
                            ScriptValue::TextString(
                                TextValue::create_joined(value_text, b"").ok_or_else(|| {
                                    InstructionFailure::OperationFailed(
                                        crate::script_memory::find_text_failure(),
                                    )
                                })?,
                            )
                        }
                    },
                };
                self.write_slot(target_slot, cast_result);
                self.check_notices()
            }
            CodeInstruction::UnsetSlot {
                variable_slot,
                keeps_room,
            } => {
                unset_slot_value(&mut self.slot_cells[variable_slot as usize], keeps_room);
                Ok(())
            }
            CodeInstruction::UnsetByName {
                name_operand,
                frame_index,
            } => self.unset_by_name(name_operand, frame_index),
            CodeInstruction::StopUnmatched { subject_operand } => {
                Err(self.describe_unmatched(subject_operand))
            }
            CodeInstruction::JumpIfCompare {
                comparison_operator,
                jump_when,
                left_operand,
                right_operand,
                target_index,
            } => {
                let (left_view, right_view) =
                    self.view_operand_pair(left_operand, right_operand)?;
                if compare_values(comparison_operator, left_view, right_view) == jump_when {
                    *instruction_index = target_index as usize;
                }
                Ok(())
            }
            CodeInstruction::JumpIfValue {
                condition_operand,
                jump_when,
                target_index,
            } => {
                let Some(condition_view) = self.view_operand(condition_operand) else {
                    return Err(InstructionFailure::UnsetOperand(0));
                };
                if test_condition(condition_view, &self.notice_list) == jump_when {
                    *instruction_index = target_index as usize;
                }
                self.check_notices()
            }
            CodeInstruction::JumpUnlessDeclared {
                function_index,
                target_index,
            } => {
                if !self.function_switch_items[function_index as usize] {
                    *instruction_index = target_index as usize;
                }
                Ok(())
            }
            CodeInstruction::JumpUnlessArray {
                checked_slot,
                target_index,
            } => {
                if !matches!(
                    self.slot_cells[checked_slot as usize],
                    ScriptValue::ArrayItems(_)
                ) {
                    *instruction_index = target_index as usize;
                }
                Ok(())
            }
            CodeInstruction::CheckDeclared { function_index } => {
                if self.function_switch_items[function_index as usize] {
                    Ok(())
                } else {
                    Err(InstructionFailure::CallFailed(
                        CallFailure::UndefinedFunction,
                    ))
                }
            }
            CodeInstruction::JumpIfPresent {
                checked_slot,
                jump_when,
                target_index,
            } => {
                if matches!(
                    view_value(&self.slot_cells[checked_slot as usize]),
                    None | Some(ValueView::NullValue)
                ) != jump_when
                {
                    *instruction_index = target_index as usize;
                }
                Ok(())
            }
            CodeInstruction::ReadOffset {
                target_slot,
                container_operand,
                key_operand,
                read_kind,
                ..
            } => {
                let container_view = match self.view_operand(container_operand) {
                    Some(container_view) => container_view,
                    None if read_kind.is_quiet() => ValueView::NullValue,
                    None => return Err(InstructionFailure::UnsetOperand(0)),
                };
                let Some(key_view) = self.view_operand(key_operand) else {
                    return Err(InstructionFailure::UnsetOperand(1));
                };
                if read_kind == OffsetReadKind::ListRead
                    && !matches!(container_view, ValueView::ArrayItems(_))
                {
                    warn_other_source(container_view, &self.notice_list);
                    self.write_slot(target_slot, ScriptValue::NullValue);
                    self.check_notices()?;
                    return Ok(next_index);
                }
                let ValueView::TextBytes(text_bytes) = container_view else {
                    let ValueView::ArrayItems(array_view) = container_view else {
                        warn_other_container(
                            container_view,
                            read_kind.is_quiet(),
                            &self.notice_list,
                        );
                        self.write_slot(target_slot, ScriptValue::NullValue);
                        self.check_notices()?;
                        return Ok(next_index);
                    };
                    let (array_key, found_item) =
                        find_read_item(array_view, key_view, read_kind, &self.notice_list)?;
                    let missing_message = (found_item.is_none() && !read_kind.is_quiet())
                        .then(|| describe_missing_key(array_key));
                    let found_view = found_item
                        .map_or(ValueView::NullValue, |found_item| found_item.view_value());
                    let found_value = give_read_value(found_view, found_item, read_kind)
                        .ok_or_else(create_text_failure)?;
                    if let Some(missing_message) = missing_message {
                        self.add_message(E_WARNING, missing_message);
                    }
                    self.write_slot(target_slot, found_value);
                    self.check_messages()?;
                    return Ok(next_index);
                };
                let Some(text_offset) = find_text_offset(key_view, read_kind, &self.notice_list)?
                else {
                    self.write_slot(target_slot, ScriptValue::NullValue);
                    return Ok(next_index);
                };
                let found_byte = text_offset
                    .find_position(text_bytes.len())
                    .and_then(|byte_offset| text_bytes.get(byte_offset))
                    .copied();
                let offset_value = text_offset.offset_value;
                let illegal_message = text_offset.illegal_key.map(describe_illegal_key);
                if let Some(illegal_message) = illegal_message {
                    self.add_message(E_WARNING, illegal_message);
                }
                match found_byte {
                    Some(text_byte) => self.write_character(target_slot, text_byte)?,
                    None if read_kind.is_quiet() => {
                        self.write_slot(target_slot, ScriptValue::NullValue)
                    }
                    None => {
                        self.notice_list
                            .add_notice(ValueNotice::UninitializedOffset(offset_value));
                        let empty_text =
                            TextValue::create_joined(b"", b"").expect("no byte is always allowed");
                        self.write_slot(target_slot, ScriptValue::TextString(empty_text));
                    }
                }
                self.check_messages()
            }
            CodeInstruction::WriteOffset {
                result_slot,
                container_slot,
                key_operand,
                stored_operand,
                is_moved,
            } => {
                let key_items = [CodeInstruction::PathKey {
                    key_operand: Some(key_operand),
                }];
                self.change_path(
                    &SlotChange {
                        container_slot,
                        path_action: PathAction::StoreValue,
                        stored_operand: Some(stored_operand.find_operand()),
                        takes_result: result_slot != NO_RESULT_SLOT,
                    },
                    &key_items,
                    (result_slot, is_moved),
                )
            }
            CodeInstruction::ChangePath {
                result_slot,
                container_slot,
                stored_operand,
                path_action,
                key_count,
                is_moved,
            } => {
                let key_items = self.find_path_keys(*instruction_index, key_count);
                *instruction_index += key_count as usize;
                self.change_path(
                    &SlotChange {
                        container_slot,
                        path_action,
                        stored_operand: (stored_operand != StoredOperand::NO_VALUE)
                            .then(|| stored_operand.find_operand()),
                        takes_result: result_slot != NO_RESULT_SLOT,
                    },
                    key_items,
                    (result_slot, is_moved),
                )
            }
            CodeInstruction::ReadPath {
                target_slot,
                container_operand,
                read_kind,
                key_count,
            } => {
                let key_items = self.find_path_keys(*instruction_index, key_count);
                *instruction_index += key_count as usize;
                let read_result = read_slot_path(
                    SlotSource {
                        slot_cells: &self.slot_cells,
                        constant_values: self.constant_values,
                        key_items,
                    },
                    container_operand,
                    read_kind,
                    (&self.notice_list, &mut self.pending_message_items),
                );
                self.write_slot(target_slot, read_result?);
                self.check_messages()
            }
            // The step before it reads it, and goes past it.
            CodeInstruction::PathKey { .. } => Ok(()),
            CodeInstruction::StartArray {
                target_slot,
                element_count,
                has_keys,
            } => {
                let array_value = ArrayValue::create_with_room(has_keys, element_count as usize)
                    .ok_or_else(create_text_failure)?;
                self.write_slot(target_slot, ScriptValue::ArrayItems(array_value));
                Ok(())
            }
            CodeInstruction::SetPlace {
                target_slot,
                source_operand,
                place_index,
                is_moved,
            } => {
                if self.view_operand(source_operand).is_none() {
                    return Err(InstructionFailure::UnsetOperand(0));
                }
                let element_item = create_item(self.read_operand_value(source_operand)?)
                    .ok_or_else(create_text_failure)?;
                if is_moved {
                    self.release_operand(source_operand);
                }
                let ScriptValue::ArrayItems(array_value) =
                    &mut self.slot_cells[target_slot as usize]
                else {
                    unreachable!("an array is being made")
                };
                array_value
                    .replace_item(place_index as usize, element_item)
                    .map_err(|array_failure| OperationFailure::from(array_failure).into())
            }
            CodeInstruction::AddElement {
                target_slot,
                source_operand,
                key_operand,
                is_moved,
            } => self.add_element(target_slot, (source_operand, is_moved), key_operand),
            CodeInstruction::SpreadArray {
                target_slot,
                source_operand,
                later_count,
                is_call,
            } => {
                if self.view_operand(source_operand).is_none() {
                    return Err(InstructionFailure::UnsetOperand(0));
                }
                let source_value = self.read_operand_value(source_operand)?;
                let ScriptValue::ArrayItems(source_array) = &source_value else {
                    return Err(OperationFailure::NotUnpacked(
                        find_given_name(view_argument(&source_value)),
                        is_call,
                    )
                    .into());
                };
                let ScriptValue::ArrayItems(array_value) =
                    &mut self.slot_cells[target_slot as usize]
                else {
                    unreachable!("an array is being made")
                };
                array_value
                    .add_spread(source_array.find_view(), later_count as usize)
                    .map_err(|array_failure| OperationFailure::from(array_failure).into())
            }
            CodeInstruction::MoveValue {
                target_slot,
                source_slot,
            } => {
                let moved_value = self.take_slot(source_slot);
                self.write_slot(target_slot, moved_value);
                Ok(())
            }
            CodeInstruction::WalkNext {
                list_slot,
                value_slot,
                key_slot,
                target_index,
            } => {
                return match walk_to_next(&mut self.slot_cells, [list_slot, value_slot, key_slot]) {
                    Some(true) => Ok(target_index as usize),
                    Some(false) => Ok(next_index),
                    None => Err(create_text_failure()),
                };
            }
            // An array is `use_array_pointer`'s, up to a memory limit.
            CodeInstruction::UsePointer {
                source_operand,
                pointer_use,
                ..
            } => {
                let given_value = match self.view_operand(source_operand) {
                    Some(ValueView::ArrayItems(_)) => return Err(create_text_failure()),
                    Some(_) => self.read_operand_value(source_operand)?,
                    None if pointer_use.is_moving() => ScriptValue::NullValue,
                    None => return Err(InstructionFailure::UnsetOperand(0)),
                };
                return Err(refuse_pointer_value(pointer_use, &given_value));
            }
            CodeInstruction::RefuseReference { pointer_use } => {
                return Err(OperationFailure::ValueByReference(pointer_use.find_spot()).into());
            }
            CodeInstruction::StartWalk {
                list_slot,
                source_operand,
                is_moved,
            } => {
                let walked_value = match self.view_operand(source_operand) {
                    Some(ValueView::ArrayItems(_)) => self.read_operand_value(source_operand)?,
                    Some(other_view) => {
                        let mut warning_text = String::new();
                        let _ = write_walk_warning(other_view, &mut warning_text);
                        self.add_message(E_WARNING, warning_text);
                        ScriptValue::ArrayItems(ArrayValue::create_empty())
                    }
                    None => return Err(InstructionFailure::UnsetOperand(0)),
                };
                if is_moved {
                    self.release_operand(source_operand);
                }
                self.write_slot(list_slot, walked_value);
                self.write_slot(list_slot + 1, ScriptValue::IntegerNumber(0));
                self.check_messages()
            }
            CodeInstruction::CountItems {
                target_slot,
                source_operand,
                is_size_name,
                is_moved,
            } => {
                let count_value = match self.view_operand(source_operand) {
                    Some(ValueView::ArrayItems(array_view)) => {
                        ScriptValue::IntegerNumber(array_view.count_elements() as i64)
                    }
                    Some(other_view) => {
                        let function_number = if is_size_name {
                            SIZE_FUNCTION
                        } else {
                            COUNT_FUNCTION
                        };
                        // PHP runs it with no call, so no trace shows one.
                        match count_items(function_number, other_view, None, &self.notice_list) {
                            Err(FunctionFailure::OperationFailed(operation_failure)) => {
                                return Err(operation_failure.into());
                            }
                            _ => unreachable!("only an array has a count"),
                        }
                    }
                    None => return Err(InstructionFailure::UnsetOperand(0)),
                };
                if is_moved {
                    self.release_operand(source_operand);
                }
                self.write_slot(target_slot, count_value);
                self.check_messages()
            }
            CodeInstruction::GiveNotice {
                error_level,
                text_index,
            } => {
                let message_text =
                    String::from_utf8_lossy(&self.bytecode_program.text_items[text_index as usize])
                        .into_owned();
                self.add_message(i64::from(error_level), message_text);
                self.check_messages()
            }
            CodeInstruction::JoinValues {
                target_slot,
                left_operand,
                right_operand,
            } => {
                if left_operand == ValueOperand::SlotValue(target_slot)
                    && self.append_to_slot(target_slot, right_operand)
                {
                    return Ok(next_index);
                }
                let (left_view, right_view) =
                    self.view_operand_pair(left_operand, right_operand)?;
                let (mut left_buffer, mut right_buffer) =
                    (ValueBuffer::default(), ValueBuffer::default());
                let left_text = format_value(left_view, &mut left_buffer, &self.notice_list);
                let right_text = format_value(right_view, &mut right_buffer, &self.notice_list);
                // `"$name"` shares the string it is.
                if left_text.is_empty()
                    && let ValueOperand::SlotValue(right_slot) = right_operand
                    && let ScriptValue::TextString(right_value) =
                        &self.slot_cells[right_slot as usize]
                {
                    let shared_value = right_value.clone();
                    self.write_slot(target_slot, ScriptValue::TextString(shared_value));
                    return self.check_notices().map(|_| next_index);
                }
                // The bytes are counted, and refused past the limit, before
                // any memory is taken for them.
                let text_value =
                    TextValue::create_joined(left_text, right_text).ok_or_else(|| {
                        InstructionFailure::OperationFailed(
                            crate::script_memory::find_text_failure(),
                        )
                    })?;
                self.write_slot(target_slot, ScriptValue::TextString(text_value));
                self.check_notices()
            }
            CodeInstruction::JoinParts {
                target_slot,
                part_items,
            } => self.join_parts(target_slot, part_items),
            CodeInstruction::RandomInto {
                target_slot,
                minimum_operand,
                maximum_operand,
            } => {
                let (minimum_view, maximum_view) =
                    self.view_operand_pair(minimum_operand, maximum_operand)?;
                let (minimum_number, maximum_number) =
                    convert_random_bounds(minimum_view, maximum_view, &self.notice_list)?;
                let picked_number = self
                    .random_source
                    .pick_number(minimum_number, maximum_number);
                self.write_slot(target_slot, ScriptValue::IntegerNumber(picked_number));
                self.check_notices()
            }
            CodeInstruction::StepSlot {
                variable_slot,
                step_direction,
            } => self
                .step_variable(step_direction, variable_slot)
                .and_then(|_| self.check_notices()),
            CodeInstruction::StepInto {
                target_slot,
                variable_slot,
                step_direction,
            } => {
                let old_value = self.step_variable(step_direction, variable_slot)?;
                self.write_slot(target_slot, old_value);
                self.check_notices()
            }
            CodeInstruction::JumpIfLess {
                left_operand,
                right_operand,
                target_index,
            } => self
                .jump_general(
                    left_operand,
                    right_operand,
                    target_index,
                    *instruction_index,
                )
                .map(|jump_index| *instruction_index = jump_index),
            CodeInstruction::JumpTo { target_index } => {
                *instruction_index = target_index as usize;
                Ok(())
            }
            CodeInstruction::CopyValue {
                target_slot,
                source_operand,
            } => {
                let copied_value = match source_operand {
                    ValueOperand::ConstantValue(integer_value) => {
                        ScriptValue::IntegerNumber(integer_value)
                    }
                    ValueOperand::ConstantItem(constant_index) => {
                        self.constant_values[constant_index as usize].clone()
                    }
                    ValueOperand::SlotValue(slot_index) => {
                        match &self.slot_cells[slot_index as usize] {
                            ScriptValue::NoValue => {
                                return Err(InstructionFailure::UnsetOperand(0));
                            }
                            slot_value => slot_value.clone(),
                        }
                    }
                };
                self.write_slot(target_slot, copied_value);
                Ok(())
            }
            CodeInstruction::EchoValue { echo_operand } => {
                // Borrows the values only, so the output can be written.
                let Some(echo_view) =
                    view_operand_in(&self.slot_cells, self.constant_values, echo_operand)
                else {
                    return Err(InstructionFailure::UnsetOperand(0));
                };
                let mut value_buffer = ValueBuffer::default();
                let echo_bytes = format_value(echo_view, &mut value_buffer, &self.notice_list);
                if self.notice_list.has_notices() {
                    // NAN: PHP's warning, then the text.
                    let echo_bytes = echo_bytes.to_vec();
                    self.report_notices(self.running_block, code_index)
                        .map_err(InstructionFailure::RunStopped)?;
                    return self
                        .write_output(&echo_bytes)
                        .map(|()| next_index)
                        .map_err(InstructionFailure::RunStopped);
                }
                match &mut self.output_target {
                    OutputTarget::OutputSink(output_sink) => {
                        output_sink.write_all_bytes(echo_bytes).map_err(|io_error| {
                            InstructionFailure::RunStopped(RunStop::OutputFailure(io_error))
                        })
                    }
                    OutputTarget::OutputBuffer(output_buffer) => {
                        output_buffer.extend_from_slice(echo_bytes);
                        Ok(())
                    }
                }
            }
            CodeInstruction::PrintText { text_index } => self.print_text(text_index),
            CodeInstruction::IncludeFile {
                file_index,
                target_slot,
                include_kind,
                checked_place,
            } => {
                let script_program = self.script_program;
                let script_file = &script_program.file_items[file_index as usize];
                let canonical_path = &script_file.canonical_path;
                if let Some(checked_place) = checked_place
                    && let Some(file_check) = &script_file.file_check
                    && !(include_kind.is_once()
                        && self
                            .shared_world
                            .borrow()
                            .included_store
                            .is_included(canonical_path))
                    && !file_check.borrow_mut().is_unchanged(&script_file.file_path)
                {
                    #[cfg(not(nphp_runtime))]
                    {
                        let mut shared_world = self.shared_world.borrow_mut();
                        if shared_world.included_store.is_included(canonical_path) {
                            shared_world
                                .path_store
                                .note_real_path(&script_file.file_path, canonical_path);
                        }
                    }
                    let name_value =
                        self.constant_values[checked_place.name_index as usize].clone();
                    let file_value = self.run_arriving_code(
                        CodeSource::IncludedFile(&name_value, include_kind),
                        (checked_place.frame_index, checked_place.file_index),
                        checked_place.line_number,
                    )?;
                    self.write_slot(target_slot, file_value);
                    return self.check_messages().map(|()| next_index);
                }
                let was_included = self
                    .shared_world
                    .borrow_mut()
                    .included_store
                    .mark_included(canonical_path);
                let file_value = if include_kind.is_once() && was_included {
                    ScriptValue::BooleanValue(true)
                } else {
                    self.include_record_items.push(IncludeRecord {
                        call_count: self.call_record_items.len(),
                        block_index: self.running_block,
                        instruction_index: code_index,
                        file_index: file_index as usize,
                        include_kind,
                    });
                    self.run_block(file_index as usize)
                        .map_err(InstructionFailure::RunStopped)?;
                    self.include_record_items.pop();
                    self.file_return_value
                        .take()
                        .unwrap_or(ScriptValue::IntegerNumber(1))
                };
                self.write_slot(target_slot, file_value);
                Ok(())
            }
            CodeInstruction::StartCall { function_index } => self.start_call(function_index),
            CodeInstruction::PassArgument {
                function_index,
                argument_index,
                argument_operand,
                is_moved,
            } => self.pass_argument(function_index, argument_index, (argument_operand, is_moved)),
            CodeInstruction::FinishCall {
                function_index,
                argument_count,
                target_slot,
            } => self.finish_call(function_index, argument_count, target_slot),
            CodeInstruction::ReadByName {
                target_slot,
                name_operand,
                frame_index,
                is_quiet,
                is_taken,
            } => self.read_by_name(target_slot, name_operand, frame_index, (is_quiet, is_taken)),
            CodeInstruction::WriteByName {
                name_operand,
                source_operand,
                frame_index,
            } => self.write_by_name(name_operand, source_operand, frame_index),
            CodeInstruction::ReadGlobal {
                target_slot,
                global_slot,
                is_quiet,
                is_taken,
            } => self.read_global(target_slot, global_slot, (is_quiet, is_taken)),
            CodeInstruction::WriteGlobal {
                global_slot,
                source_operand,
            } => self.write_global(global_slot, source_operand),
            CodeInstruction::UnsetGlobal { global_slot } => {
                self.find_script_cells()[global_slot as usize] = ScriptValue::NoValue;
                Ok(())
            }
            CodeInstruction::ListGlobals { target_slot } => self.list_globals(target_slot),
            CodeInstruction::UseScope {
                target_slot,
                scope_use,
                argument_slot,
                argument_count,
                frame_index,
            } => self.use_scope(
                scope_use,
                target_slot,
                (argument_slot, argument_count),
                frame_index,
            ),
            CodeInstruction::CompactSlot {
                target_slot,
                variable_slot,
                name_operand,
            } => self.compact_slot(target_slot, variable_slot, name_operand),
            CodeInstruction::FindFunction {
                target_slot,
                name_operand,
                find_kind,
            } => {
                let function_number = self.find_function(name_operand, find_kind)?;
                self.write_slot(target_slot, ScriptValue::IntegerNumber(function_number));
                Ok(())
            }
            CodeInstruction::CheckFunction {
                target_slot,
                checked_operand,
                find_kind,
            } => self.check_named_function(target_slot, checked_operand, find_kind),
            CodeInstruction::CallFound {
                target_slot,
                callee_slot,
                argument_slot,
                argument_count,
            } => self.call_found(target_slot, callee_slot, argument_slot, argument_count),
            CodeInstruction::ReadConstant {
                target_slot,
                name_operand,
                cache_index,
            } => {
                let constant_value = match &self.constant_cache_items[cache_index as usize] {
                    Some(cached_value) => cached_value.clone(),
                    None => {
                        let ValueOperand::ConstantItem(name_index) = name_operand else {
                            unreachable!("a constant's name is written in the script")
                        };
                        let ScriptValue::TextString(name_text) =
                            &self.constant_values[name_index as usize]
                        else {
                            unreachable!("a constant's name is a string")
                        };
                        let name_bytes = name_text.find_bytes();
                        let constant_value = self
                            .shared_world
                            .borrow()
                            .constant_store
                            .find_value(name_bytes)
                            .ok_or_else(|| {
                                describe_function_failure(FunctionFailure::UndefinedConstant(
                                    name_bytes,
                                ))
                            })?;
                        self.constant_cache_items[cache_index as usize] =
                            Some(constant_value.clone());
                        constant_value
                    }
                };
                self.write_slot(target_slot, constant_value);
                Ok(())
            }
            CodeInstruction::FillParameter {
                parameter_slot,
                default_operand,
            } => {
                self.fill_parameter(parameter_slot, default_operand);
                Ok(())
            }
            CodeInstruction::StartDefault {
                parameter_slot,
                cache_index,
                is_left_out,
                target_index,
            } => {
                if self.fill_kept_default(parameter_slot, cache_index, is_left_out) {
                    *instruction_index = target_index as usize;
                }
                Ok(())
            }
            CodeInstruction::KeepDefault {
                parameter_slot,
                cache_index,
            } => {
                let default_value = &self.slot_cells[parameter_slot as usize];
                if !matches!(
                    default_value,
                    ScriptValue::TextString(_) | ScriptValue::ArrayItems(_)
                ) {
                    self.constant_cache_items[cache_index as usize] = Some(default_value.clone());
                }
                Ok(())
            }
            CodeInstruction::CheckName {
                callee_slot,
                named_index,
                name_index,
            } => {
                let ScriptValue::IntegerNumber(function_number) =
                    self.slot_cells[callee_slot as usize]
                else {
                    unreachable!("a call by name has found its function")
                };
                self.place_named_argument(function_number, named_index, name_index)
                    .map_err(describe_function_failure)?;
                Ok(())
            }
            CodeInstruction::CallNamed {
                target_slot,
                callee_slot,
                argument_slot,
                named_index,
            } => self.call_named(target_slot, callee_slot, argument_slot, named_index),
            CodeInstruction::StopName {
                name_index,
                is_repeated,
            } => {
                let ScriptValue::TextString(name_text) = &self.constant_values[name_index as usize]
                else {
                    unreachable!("a parameter's name is a string")
                };
                let name_bytes = name_text.find_bytes();
                Err(describe_function_failure(if is_repeated {
                    FunctionFailure::RepeatedParameter(name_bytes)
                } else {
                    FunctionFailure::UnknownParameter(name_bytes)
                }))
            }
            CodeInstruction::StopMissing {
                function_index,
                argument_count,
                ..
            } => {
                let pending_call = self
                    .pending_call_items
                    .pop()
                    .expect("a call that started is run");
                Err(self.describe_few_arguments(
                    function_index,
                    &pending_call.slot_cells,
                    argument_count,
                ))
            }
            CodeInstruction::LoadPlacePath {
                target_slot,
                place_index,
            } => {
                // The paths come after the written values, before the last.
                let place_count = self.bytecode_program.place_path_items.len();
                let first_place = self.constant_values.len() - 1 - place_count;
                let place_value = self.constant_values[first_place + place_index as usize].clone();
                self.write_slot(target_slot, place_value);
                Ok(())
            }
            CodeInstruction::CountArguments {
                target_slot,
                frame_index,
            } => {
                let count_slot = self.bytecode_program.frame_items[frame_index as usize]
                    .argument_list_slot
                    .ok_or_else(|| {
                        fail_function_call(
                            FunctionFailure::NoFunctionContext("func_num_args"),
                            "func_num_args",
                            &[],
                        )
                    })?;
                let argument_count = self.slot_cells[count_slot as usize].clone();
                self.write_slot(target_slot, argument_count);
                Ok(())
            }
            CodeInstruction::ListArguments {
                target_slot,
                frame_index,
                first_position,
            } => self.list_arguments(target_slot, frame_index, first_position),
            CodeInstruction::ReadArgument {
                target_slot,
                position_operand,
                frame_index,
            } => {
                let frame_layout = self.bytecode_program.frame_items[frame_index as usize];
                let position_value = self.read_operand_value(position_operand)?;
                let count_slot = frame_layout.argument_list_slot.ok_or_else(|| {
                    fail_function_call(
                        FunctionFailure::NoFunctionContext("func_get_arg"),
                        "func_get_arg",
                        core::slice::from_ref(&position_value),
                    )
                })?;
                let ScriptValue::IntegerNumber(argument_count) =
                    self.slot_cells[count_slot as usize]
                else {
                    unreachable!("a call keeps how many values it got")
                };
                let argument_position = check_argument_position(
                    view_argument(&position_value),
                    argument_count as u64,
                    &self.notice_list,
                )
                .map_err(|function_failure| {
                    fail_function_call(
                        function_failure,
                        "func_get_arg",
                        core::slice::from_ref(&position_value),
                    )
                })?;
                let parameter_count = self.bytecode_program.find_parameter_count(
                    self.script_program,
                    frame_layout
                        .function_index
                        .expect("a frame that keeps its values is a function's")
                        as u32,
                ) as u64;
                // A parameter gives its value now; a value past them is
                // kept at the frame's end.
                let argument_value = if argument_position < parameter_count {
                    match &self.slot_cells[argument_position as usize] {
                        // The function took its value away.
                        ScriptValue::NoValue => ScriptValue::NullValue,
                        parameter_value => parameter_value.clone(),
                    }
                } else {
                    self.slot_cells[(u64::from(frame_layout.slot_count) + argument_position
                        - parameter_count) as usize]
                        .clone()
                };
                self.write_slot(target_slot, argument_value);
                self.check_notices()
            }
            CodeInstruction::EvalCode {
                target_slot,
                code_operand,
                frame_index,
                file_index,
                line_number,
            } => {
                let code_value = self.read_operand_value(code_operand)?;
                let eval_value = self.run_arriving_code(
                    CodeSource::EvalCode(&code_value),
                    (frame_index, file_index),
                    line_number,
                )?;
                self.write_slot(target_slot, eval_value);
                Ok(())
            }
            CodeInstruction::IncludePath {
                target_slot,
                path_operand,
                frame_index,
                file_index,
                line_number,
                include_kind,
            } => {
                let path_value = self.read_operand_value(path_operand)?;
                let file_value = self.run_arriving_code(
                    CodeSource::IncludedFile(&path_value, include_kind),
                    (frame_index, file_index),
                    line_number,
                )?;
                self.write_slot(target_slot, file_value);
                self.check_messages()
            }
            CodeInstruction::DeclareFunction { function_index } => {
                self.declare_function(function_index as usize)
            }
            CodeInstruction::ReturnFromFile { return_operand } => {
                // The file's variables stay: its value is copied.
                self.file_return_value = Some(match self.read_operand_value(return_operand)? {
                    // Written where it goes at once.
                    ScriptValue::IntegerNumber(integer_value) => {
                        ScriptValue::IntegerNumber(integer_value)
                    }
                    return_value => return_value,
                });
                // Past every block's end: the file's block ends here.
                *instruction_index = usize::MAX;
                Ok(())
            }
            CodeInstruction::ReturnValue { return_operand } => {
                self.return_value = match return_operand {
                    ValueOperand::ConstantValue(integer_value) => {
                        ScriptValue::IntegerNumber(integer_value)
                    }
                    ValueOperand::ConstantItem(constant_index) => {
                        self.constant_values[constant_index as usize].clone()
                    }
                    ValueOperand::SlotValue(slot_index) => {
                        match &mut self.slot_cells[slot_index as usize] {
                            ScriptValue::NoValue => {
                                return Err(InstructionFailure::UnsetOperand(0));
                            }
                            // The frame ends now: its value moves.
                            slot_value => core::mem::replace(slot_value, ScriptValue::NoValue),
                        }
                    }
                };
                // Past every block's end: the function's block ends here.
                *instruction_index = usize::MAX;
                Ok(())
            }
        };
        match step_result {
            Ok(()) => Ok(next_index),
            Err(InstructionFailure::Noticed(_)) => {
                self.report_notices(self.running_block, code_index)
                    .map_err(InstructionFailure::RunStopped)?;
                Ok(next_index)
            }
            Err(instruction_failure) => Err(instruction_failure),
        }
    }

    /// Done: [`InstructionFailure::Noticed`] when PHP's warnings for the
    /// operation wait.
    #[inline(always)]
    fn check_notices(&self) -> Result<(), InstructionFailure> {
        if self.notice_list.has_notices() {
            return Err(InstructionFailure::Noticed(usize::MAX));
        }
        Ok(())
    }

    /// Done: [`InstructionFailure::Noticed`] when any warnings wait.
    fn check_messages(&self) -> Result<(), InstructionFailure> {
        if !self.pending_message_items.is_empty() {
            return Err(InstructionFailure::Noticed(usize::MAX));
        }
        self.check_notices()
    }

    /// The instruction the step at an index of the block that runs is.
    fn find_code_step(&self, step_index: usize) -> CodeInstruction {
        self.bytecode_program.block_items[self.running_block].instruction_items[step_index]
    }

    /// The keys of a path whose first is at `key_index` in the block that
    /// runs.
    fn find_path_keys(&self, key_index: usize, key_count: u32) -> &'run [CodeInstruction] {
        let bytecode_program = self.bytecode_program;
        let instruction_items = &bytecode_program.block_items[self.running_block].instruction_items;
        &instruction_items[key_index..key_index + key_count as usize]
    }

    /// Changes what is at the end of a path, and puts the value it has in
    /// `result_slot`, when it is asked for.
    fn change_path(
        &mut self,
        slot_change: &SlotChange,
        key_items: &[CodeInstruction],
        (result_slot, is_moved): (u32, bool),
    ) -> Result<(), InstructionFailure> {
        self.take_notices();
        let result_value = change_slot_path(
            &mut self.slot_cells,
            (self.constant_values, key_items),
            slot_change,
            (&self.notice_list, &mut self.pending_message_items),
        )
        .map_err(|slot_failure| match slot_failure {
            SlotFailure::FailedOperation(operation_failure) => operation_failure.into(),
            SlotFailure::RefusedPointer(pointer_use, given_value) => {
                refuse_pointer_value(pointer_use, &given_value)
            }
        })?;
        if is_moved && let Some(stored_operand) = slot_change.stored_operand {
            self.release_operand(stored_operand);
        }
        if let Some(result_value) = result_value {
            self.write_slot(result_slot, result_value);
        }
        self.check_messages()
    }

    /// `[..., <key> => <source>]`: one more element.
    fn add_element(
        &mut self,
        target_slot: u32,
        (source_operand, is_moved): (ValueOperand, bool),
        key_operand: Option<ValueOperand>,
    ) -> Result<(), InstructionFailure> {
        // PHP reads the value first.
        if self.view_operand(source_operand).is_none() {
            return Err(InstructionFailure::UnsetOperand(0));
        }
        if let Some(key_operand) = key_operand
            && self.view_operand(key_operand).is_none()
        {
            return Err(InstructionFailure::UnsetOperand(1));
        }
        let element_value = match source_operand {
            ValueOperand::SlotValue(slot_index) if is_moved => self.take_slot(slot_index),
            _ => self.read_operand_value(source_operand)?,
        };
        let element_item = create_item(element_value).ok_or_else(create_text_failure)?;
        // Out of its slot while it grows: the key may be in another.
        let ScriptValue::ArrayItems(mut array_value) = self.take_slot(target_slot) else {
            unreachable!("an array is being made")
        };
        let add_result = match key_operand {
            None => array_value
                .append_item(element_item)
                .map_err(OperationFailure::from),
            Some(key_operand) => {
                // A variable with no value, which warned already, is `''`
                // with no other message.
                let key_view = if key_operand == self.null_operand {
                    ValueView::TextBytes(b"")
                } else {
                    self.view_operand(key_operand)
                        .unwrap_or(ValueView::NullValue)
                };
                find_array_key(key_view, KeyUse::PlainKey, &self.notice_list).and_then(
                    |array_key| {
                        let create_text = || match (array_key, key_operand) {
                            (ArrayKey::WholeNumber(_), _) => None,
                            (ArrayKey::TextKey(key_bytes), _) => {
                                self.create_kept_key(key_operand, key_bytes)
                            }
                        };
                        array_value
                            .set_item(array_key, create_text, element_item)
                            .map_err(OperationFailure::from)
                    },
                )
            }
        };
        self.write_slot(target_slot, ScriptValue::ArrayItems(array_value));
        add_result?;
        self.check_notices()
    }

    /// The string an array keeps of the key an operand is: the operand's
    /// own, when it is one.
    fn create_kept_key(&self, key_operand: ValueOperand, key_bytes: &[u8]) -> Option<KeyText> {
        let key_value = match key_operand {
            ValueOperand::SlotValue(slot_index) => &self.slot_cells[slot_index as usize],
            ValueOperand::ConstantItem(constant_index) => {
                &self.constant_values[constant_index as usize]
            }
            ValueOperand::ConstantValue(_) => return None,
        };
        match key_value {
            ScriptValue::TextString(text_value) => create_key_text(text_value),
            _ => create_text_key(key_bytes),
        }
    }

    /// The value of a slot, which has none after.
    #[inline(always)]
    fn take_slot(&mut self, slot_index: u32) -> ScriptValue {
        core::mem::replace(
            &mut self.slot_cells[slot_index as usize],
            ScriptValue::NoValue,
        )
    }

    /// Lets go of a temporary value that was read for the last time.
    #[inline(always)]
    fn release_operand(&mut self, value_operand: ValueOperand) {
        if let ValueOperand::SlotValue(slot_index) = value_operand {
            self.take_slot(slot_index);
        }
    }

    /// The names of the variables of the frames laid out as `frame_index`
    /// says.
    fn find_frame_names(&self, frame_index: u32) -> &'run Rc<ScopeNames> {
        self.bytecode_program
            .find_variable_names(self.script_program, frame_index as usize)
    }

    /// Where the variable named `name_bytes` is in the frame that runs, for
    /// a name that is no superglobal's: one of its slots, or one it made by
    /// name in a short list. `None` sends the step the long way, which
    /// makes the variable or gives PHP's messages.
    #[inline(always)]
    fn find_variable_place(&self, name_bytes: &[u8], frame_index: u32) -> Option<VariablePlace> {
        // Every superglobal's name starts with `_` but `GLOBALS`.
        if matches!(name_bytes.first(), Some(b'_' | b'G') | None) {
            return None;
        }
        let name_key = find_name_key(name_bytes);
        if let Some(variable_slot) = self
            .find_frame_names(frame_index)
            .find_slot_by_key(name_bytes, name_key)
        {
            return Some(VariablePlace::FrameSlot(variable_slot));
        }
        let named_scope = self.named_scope_items.last()?;
        if named_scope.call_depth != self.call_depth {
            return None;
        }
        let item_index = named_scope
            .variable_map
            .find_index_by_key(name_bytes, name_key)?;
        Some(VariablePlace::NamedItem(item_index as u32))
    }

    /// The place a step kept for this key, if the variables made by name
    /// have not changed since and the call is as deep.
    #[inline(always)]
    fn find_kept_place(&self, place_index: u32, place_key: PlaceKey) -> Option<VariablePlace> {
        self.kept_places.as_ref()?.named_place_items[place_index as usize].find_place(
            place_key,
            self.named_shape,
            self.call_depth,
        )
    }

    /// Keeps the place a step found, for its next run.
    #[inline(always)]
    fn keep_place(&mut self, place_index: u32, place_key: PlaceKey, variable_place: VariablePlace) {
        let (named_shape, call_depth) = (self.named_shape, self.call_depth);
        let Some(kept_places) = &mut self.kept_places else {
            return;
        };
        kept_places.named_place_items[place_index as usize].keep_place(
            place_key,
            named_shape,
            call_depth,
            variable_place,
        );
    }

    /// The variable at a place; `None` for one that has no value, which
    /// the long way gives PHP's warning for.
    #[inline(always)]
    fn read_variable_place(&self, variable_place: VariablePlace) -> Option<&ScriptValue> {
        let found_value = match variable_place {
            VariablePlace::FrameSlot(variable_slot) => &self.slot_cells[variable_slot as usize],
            VariablePlace::NamedItem(item_index) => self
                .named_scope_items
                .last()
                .filter(|named_scope| named_scope.call_depth == self.call_depth)?
                .variable_map
                .get_at(item_index as usize)?,
        };
        (!matches!(found_value, ScriptValue::NoValue)).then_some(found_value)
    }

    /// The place of the variable named `name_bytes`: the one the step kept,
    /// or found and kept.
    #[inline(always)]
    fn find_named_place(
        &mut self,
        name_bytes: &[u8],
        frame_index: u32,
        place_index: u32,
    ) -> Option<VariablePlace> {
        let place_key = PlaceKey::create_key(name_bytes);
        if let Some(place_key) = place_key
            && let Some(variable_place) = self.find_kept_place(place_index, place_key)
        {
            return Some(variable_place);
        }
        let variable_place = self.find_variable_place(name_bytes, frame_index)?;
        if let Some(place_key) = place_key {
            self.keep_place(place_index, place_key, variable_place);
        }
        Some(variable_place)
    }

    /// `$$name` read the quick way, with the name in `name_slot`: `false`,
    /// with nothing done, for the long way.
    #[inline(never)]
    fn read_named_quickly(
        &mut self,
        target_slot: u32,
        name_slot: u32,
        frame_index: u32,
        place_index: u32,
    ) -> bool {
        let ScriptValue::TextString(name_text) = &self.slot_cells[name_slot as usize] else {
            return false;
        };
        let kept_place = PlaceKey::create_key(name_text.find_bytes())
            .and_then(|place_key| self.find_kept_place(place_index, place_key));
        let variable_place = match kept_place {
            Some(variable_place) => variable_place,
            None => {
                // The name's string is shared, not copied: the slot keeps
                // it while the place is kept.
                let name_text = name_text.clone();
                let Some(variable_place) =
                    self.find_named_place(name_text.find_bytes(), frame_index, place_index)
                else {
                    return false;
                };
                variable_place
            }
        };
        let Some(found_value) = self.read_variable_place(variable_place) else {
            return false;
        };
        let found_value = found_value.clone();
        self.write_slot(target_slot, found_value);
        true
    }

    /// `$$name = $value` the quick way, when the name in `name_slot` is a
    /// string that is no superglobal's and not `this`, of a variable the
    /// frame that runs has: `false`, with nothing done, when not, for the
    /// long way, which makes the variable or gives PHP's messages. The
    /// slots are the name's, the value's, the frame's layout and the
    /// step's [`NamedPlaceList`].
    #[inline(never)]
    fn write_named_quickly(
        &mut self,
        [name_slot, source_slot, frame_index, place_index]: [u32; 4],
    ) -> bool {
        let ScriptValue::TextString(name_text) = &self.slot_cells[name_slot as usize] else {
            return false;
        };
        // `this` is never kept: only the long way finds it.
        let kept_place = PlaceKey::create_key(name_text.find_bytes())
            .and_then(|place_key| self.find_kept_place(place_index, place_key));
        let variable_place = match kept_place {
            Some(variable_place) => variable_place,
            None => {
                let name_text = name_text.clone();
                let name_bytes = name_text.find_bytes();
                if name_bytes == b"this" {
                    return false;
                }
                let Some(variable_place) =
                    self.find_named_place(name_bytes, frame_index, place_index)
                else {
                    return false;
                };
                variable_place
            }
        };
        let source_value = self.slot_cells[source_slot as usize].clone();
        match variable_place {
            VariablePlace::FrameSlot(variable_slot) => self.write_slot(variable_slot, source_value),
            VariablePlace::NamedItem(item_index) => {
                let call_depth = self.call_depth;
                let Some(named_value) = self
                    .named_scope_items
                    .last_mut()
                    .filter(|named_scope| named_scope.call_depth == call_depth)
                    .and_then(|named_scope| {
                        named_scope.variable_map.get_at_mut(item_index as usize)
                    })
                else {
                    return false;
                };
                *named_value = source_value;
            }
        }
        true
    }

    /// A new number for the shape of the variables made by name: a place
    /// kept before is not used again.
    fn change_named_shape(&mut self) {
        self.named_shape += 1;
    }

    /// The value of the variable named `name_bytes` in the frame that
    /// runs (whose layout is `frame_index`): one of its slots, or one it
    /// made by name.
    fn find_named_value(
        &self,
        name_bytes: &[u8],
        frame_index: u32,
    ) -> Result<Option<ScriptValue>, InstructionFailure> {
        check_special_name(name_bytes, false).map_err(describe_name_failure)?;
        // Worked out once, for both places a variable can be.
        let name_key = find_name_key(name_bytes);
        let found_value = match self
            .find_frame_names(frame_index)
            .find_slot_by_key(name_bytes, name_key)
        {
            Some(variable_slot) => Some(&self.slot_cells[variable_slot as usize]),
            None => self
                .named_scope_items
                .last()
                .filter(|named_scope| named_scope.call_depth == self.call_depth)
                .and_then(|named_scope| named_scope.variable_map.get_by_key(name_bytes, name_key)),
        };
        match found_value {
            Some(ScriptValue::NoValue) | None => Ok(None),
            Some(found_value) => Ok(Some(found_value.clone())),
        }
    }

    /// [`RunInstruction::ReadByJoinedName`]: the index after the read when
    /// the variable was found, or `next_index` when the join was done as
    /// written for the read to run. `step_slots` are the target, the
    /// join's target, the constant, the right side and the frame's layout.
    #[inline(never)]
    fn read_by_joined_name(
        &mut self,
        step_slots: [u32; 6],
        next_index: usize,
    ) -> Result<usize, InstructionFailure> {
        let [
            target_slot,
            join_slot,
            constant_index,
            right_slot,
            frame_index,
            place_index,
        ] = step_slots;
        // A whole number on the right is the whole name: the place kept
        // for it is found with no name put together.
        let number_key = match self.slot_cells[right_slot as usize] {
            ScriptValue::IntegerNumber(right_number) => {
                Some(PlaceKey::create_number_key(right_number))
            }
            _ => None,
        };
        let mut variable_place =
            number_key.and_then(|number_key| self.find_kept_place(place_index, number_key));
        if variable_place.is_none() {
            let mut name_buffer = [0u8; JOINED_NAME_SIZE];
            if let Some(name_length) =
                self.join_short_name(constant_index, right_slot, &mut name_buffer)
            {
                variable_place = self.find_variable_place(&name_buffer[..name_length], frame_index);
                if let (Some(number_key), Some(found_place)) = (number_key, variable_place) {
                    self.keep_place(place_index, number_key, found_place);
                }
            }
        }
        if let Some(variable_place) = variable_place
            && let Some(found_value) = self.read_variable_place(variable_place)
        {
            let found_value = found_value.clone();
            self.write_slot(target_slot, found_value);
            self.check_messages()?;
            return Ok(next_index + 1);
        }
        // As written: the join, then the read, which gives PHP's messages.
        self.run_text_step(
            &RunInstruction::JoinTextSlot {
                target_slot: join_slot,
                constant_index,
                right_slot,
            },
            next_index,
        )
    }

    /// [`join_known_parts`] for two, for this frame, as
    /// [`Self::join_number_quickly`] does.
    #[inline(never)]
    fn join_two_parts(
        &mut self,
        target_slot: u32,
        left_part: PartOperand,
        right_part: PartOperand,
    ) -> bool {
        join_known_parts(
            &mut self.slot_cells,
            self.constant_values,
            target_slot,
            &[left_part, right_part],
        )
    }

    /// [`join_shown_number`], for this frame. A function of its own
    /// with little to pass: the loop of steps keeps its state in registers.
    #[inline(never)]
    fn join_number_quickly(
        &mut self,
        target_slot: u32,
        constant_index: u32,
        right_number: i64,
    ) -> bool {
        join_shown_number(
            &mut self.slot_cells,
            self.constant_values,
            (target_slot, constant_index),
            right_number,
        )
    }

    /// `<constant> . $right` put together in `name_buffer`, when the
    /// constant is a string, `$right` a whole number or a string, and both
    /// fit: the name's length.
    fn join_short_name(
        &self,
        constant_index: u32,
        right_slot: u32,
        name_buffer: &mut [u8; JOINED_NAME_SIZE],
    ) -> Option<usize> {
        let mut integer_buffer = [0; 20];
        match (
            &self.constant_values[constant_index as usize],
            &self.slot_cells[right_slot as usize],
        ) {
            (ScriptValue::TextString(left_text), right_value) => {
                let right_bytes = match right_value {
                    ScriptValue::IntegerNumber(right_number) => {
                        Some(format_integer(*right_number, &mut integer_buffer))
                    }
                    ScriptValue::TextString(right_text) => Some(right_text.find_bytes()),
                    _ => None,
                };
                let left_bytes = left_text.find_bytes();
                match right_bytes {
                    Some(right_bytes)
                        if left_bytes.len() + right_bytes.len() <= JOINED_NAME_SIZE =>
                    {
                        let name_length = left_bytes.len() + right_bytes.len();
                        copy_short_part(name_buffer, 0, left_bytes);
                        copy_short_part(name_buffer, left_bytes.len(), right_bytes);
                        Some(name_length)
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// [`RunInstruction::ReadConstantNamed`]'s constant, written as
    /// [`ScriptInterpreter::read_known_constant`] does: `false`, with
    /// nothing written, for a name that needs the long way.
    #[inline(never)]
    fn read_constant_by_name(
        &mut self,
        target_slot: u32,
        (function_number, constant_name): (i64, ConstantName),
        place_index: u32,
    ) -> bool {
        let mut name_buffer = [0u8; JOINED_NAME_SIZE];
        let name_bytes = match constant_name {
            ConstantName::SlotName(name_slot) => match &self.slot_cells[name_slot as usize] {
                ScriptValue::TextString(name_text) => name_text.find_bytes(),
                _ => return false,
            },
            ConstantName::JoinedName {
                constant_index,
                right_slot,
            } => match self.join_short_name(constant_index, right_slot, &mut name_buffer) {
                Some(name_length) => &name_buffer[..name_length],
                None => return false,
            },
        };
        if name_bytes.first() == Some(&b'\\') {
            return false;
        }
        let Some(found_value) = self
            .shared_world
            .borrow()
            .constant_store
            .find_value(name_bytes)
        else {
            return false;
        };
        let known_value = if function_number == DEFINED_FUNCTION {
            ScriptValue::BooleanValue(true)
        } else {
            found_value
        };
        // A constant made stays as it is, so the step keeps what it found;
        // a name with `::`, a class's constant, is not kept.
        let place_key = match constant_name {
            ConstantName::SlotName(_) => PlaceKey::create_key(name_bytes),
            ConstantName::JoinedName { right_slot, .. } => {
                match self.slot_cells[right_slot as usize] {
                    ScriptValue::IntegerNumber(right_number) => {
                        Some(PlaceKey::create_number_key(right_number))
                    }
                    _ => None,
                }
            }
        };
        if let Some(place_key) = place_key
            && !name_bytes.contains(&b':')
            && let Some(kept_places) = &mut self.kept_places
        {
            kept_places.constant_place_items[place_index as usize]
                .keep_value(place_key, known_value.clone());
        }
        self.write_slot(target_slot, known_value);
        true
    }

    /// The value the step with the [`ConstantPlaceList`] at `place_index`
    /// found for the same name before, written in `target_slot`: `false`,
    /// with nothing done, when it has none. Out of the loop: inlined, it
    /// made the loop keep its own place on the stack.
    #[inline(never)]
    fn read_constant_at(
        &mut self,
        target_slot: u32,
        constant_name: ConstantName,
        place_index: u32,
    ) -> bool {
        let place_key = match constant_name {
            ConstantName::SlotName(name_slot) => match &self.slot_cells[name_slot as usize] {
                ScriptValue::TextString(name_text) => PlaceKey::create_key(name_text.find_bytes()),
                _ => None,
            },
            ConstantName::JoinedName { right_slot, .. } => {
                match self.slot_cells[right_slot as usize] {
                    ScriptValue::IntegerNumber(right_number) => {
                        Some(PlaceKey::create_number_key(right_number))
                    }
                    _ => None,
                }
            }
        };
        let Some(known_value) = place_key.and_then(|place_key| {
            self.kept_places.as_ref()?.constant_place_items[place_index as usize]
                .find_value(place_key)
        }) else {
            return false;
        };
        let known_value = known_value.clone();
        self.write_slot(target_slot, known_value);
        true
    }

    /// [`RunInstruction::CheckJoinedName`]: the index after the check when
    /// it is done here, else the join's, as written.
    fn check_joined_name(
        &mut self,
        [target_slot, join_slot, constant_index, right_slot]: [u32; 4],
        next_index: usize,
    ) -> Result<usize, InstructionFailure> {
        let mut name_buffer = [0u8; JOINED_NAME_SIZE];
        if let Some(name_length) =
            self.join_short_name(constant_index, right_slot, &mut name_buffer)
            && let Some(is_found) = self.check_short_bytes(&mut name_buffer[..name_length])
        {
            self.write_slot(target_slot, ScriptValue::BooleanValue(is_found));
            return Ok(next_index + 1);
        }
        self.run_text_step(
            &RunInstruction::JoinTextSlot {
                target_slot: join_slot,
                constant_index,
                right_slot,
            },
            next_index,
        )
    }

    /// `$$name` read: the value of the variable named by `name_operand`.
    #[inline(never)]
    fn read_by_name(
        &mut self,
        target_slot: u32,
        name_operand: ValueOperand,
        frame_index: u32,
        (is_quiet, is_taken): (bool, bool),
    ) -> Result<(), InstructionFailure> {
        let Some(name_view) = self.view_operand(name_operand) else {
            return Err(InstructionFailure::UnsetOperand(0));
        };
        // Read only: the name is used where it is, with no copy.
        let mut value_buffer = ValueBuffer::default();
        let name_bytes = format_value(name_view, &mut value_buffer, &self.notice_list);
        if frame_index == GLOBAL_FRAME {
            let name_text = Vec::from(name_bytes);
            return self.read_global_named(target_slot, &name_text, (is_quiet, is_taken));
        }
        let found_value = match self.find_named_value(name_bytes, frame_index)? {
            Some(ScriptValue::ArrayItems(array_value)) if is_taken => {
                // The variable's own use goes, and this one is left.
                let name_text = Vec::from(name_bytes);
                let empty_value = ScriptValue::ArrayItems(ArrayValue::create_empty());
                self.write_named_value(&name_text, frame_index, empty_value)?;
                ScriptValue::ArrayItems(array_value)
            }
            Some(found_value) => found_value,
            None if is_quiet => ScriptValue::NullValue,
            None => {
                let mut error_message = String::new();
                let _ = NameFailure::UnsetName(name_bytes).write_message(&mut error_message);
                self.add_message(E_WARNING, error_message);
                ScriptValue::NullValue
            }
        };
        self.write_slot(target_slot, found_value);
        self.check_messages()
    }

    /// `$$name = ...`: gives the variable named by `name_operand` a value.
    #[inline(never)]
    fn write_by_name(
        &mut self,
        name_operand: ValueOperand,
        source_operand: ValueOperand,
        frame_index: u32,
    ) -> Result<(), InstructionFailure> {
        let source_value = match source_operand {
            ValueOperand::ConstantValue(integer_value) => ScriptValue::IntegerNumber(integer_value),
            ValueOperand::ConstantItem(constant_index) => {
                self.constant_values[constant_index as usize].clone()
            }
            ValueOperand::SlotValue(slot_index) => self.slot_cells[slot_index as usize].clone(),
        };
        // The name's value, not a copy of its bytes: a string's is shared.
        let name_value = match name_operand {
            ValueOperand::ConstantValue(integer_value) => ScriptValue::IntegerNumber(integer_value),
            ValueOperand::ConstantItem(constant_index) => {
                self.constant_values[constant_index as usize].clone()
            }
            ValueOperand::SlotValue(slot_index) => self.slot_cells[slot_index as usize].clone(),
        };
        let Some(name_view) = view_value(&name_value) else {
            return Err(InstructionFailure::UnsetOperand(0));
        };
        let mut value_buffer = ValueBuffer::default();
        let name_bytes = format_value(name_view, &mut value_buffer, &self.notice_list);
        if frame_index == GLOBAL_FRAME {
            self.write_global_value(name_bytes, source_value)?;
        } else {
            self.write_named_value(name_bytes, frame_index, source_value)?;
        }
        self.check_notices()
    }

    /// `unset($$name)`. Kept out of the general step, whose every other
    /// step, `echo` first, would make room for the copied name.
    #[inline(never)]
    fn unset_by_name(
        &mut self,
        name_operand: ValueOperand,
        frame_index: u32,
    ) -> Result<(), InstructionFailure> {
        let Some(name_view) = self.view_operand(name_operand) else {
            return Err(InstructionFailure::UnsetOperand(0));
        };
        let copied_name = find_name_bytes(name_view, &self.notice_list);
        if frame_index == GLOBAL_FRAME {
            self.write_global_value(copied_name.view_bytes(), ScriptValue::NoValue)?;
        } else {
            self.unset_named_value(copied_name.view_bytes(), frame_index)?;
        }
        self.check_notices()
    }

    /// The variables the frame that runs made by name, if it made any.
    fn find_named_scope(&mut self) -> Option<&mut NamedScope> {
        // What changes them may move them.
        self.change_named_shape();
        let call_depth = self.call_depth;
        self.named_scope_items
            .last_mut()
            .filter(|named_scope| named_scope.call_depth == call_depth)
    }

    /// `unset` of the variable named `name_bytes` in the frame that runs,
    /// if it has one.
    fn unset_named_value(
        &mut self,
        name_bytes: &[u8],
        frame_index: u32,
    ) -> Result<(), InstructionFailure> {
        check_special_name(name_bytes, false).map_err(describe_name_failure)?;
        if let Some(variable_slot) = self
            .find_frame_names(frame_index)
            .find_slot_by_bytes(name_bytes)
        {
            self.write_slot(variable_slot, ScriptValue::NoValue);
        } else if let Some(named_value) = self
            .named_scope_items
            .last_mut()
            .filter(|named_scope| named_scope.call_depth == self.call_depth)
            .and_then(|named_scope| named_scope.variable_map.get_mut(name_bytes))
        {
            *named_value = ScriptValue::NoValue;
        }
        Ok(())
    }

    /// Gives the variable named `name_bytes` in the frame that runs a
    /// value: one of its slots, or one it makes by name.
    fn write_named_value(
        &mut self,
        name_bytes: &[u8],
        frame_index: u32,
        source_value: ScriptValue,
    ) -> Result<(), InstructionFailure> {
        check_special_name(name_bytes, true).map_err(describe_name_failure)?;
        let name_key = find_name_key(name_bytes);
        if let Some(variable_slot) = self
            .find_frame_names(frame_index)
            .find_slot_by_key(name_bytes, name_key)
        {
            self.write_slot(variable_slot, source_value);
            return Ok(());
        }
        let call_depth = self.call_depth;
        if self
            .named_scope_items
            .last()
            .is_none_or(|named_scope| named_scope.call_depth != call_depth)
        {
            self.named_scope_items.push(NamedScope {
                call_depth,
                variable_map: NamedValues::default(),
            });
            self.change_named_shape();
        }
        let variable_map = &mut self
            .named_scope_items
            .last_mut()
            .expect("pushed just above")
            .variable_map;
        // A variable made before keeps its name: no memory is taken for it.
        if let Some(named_value) = variable_map.get_mut_by_key(name_bytes, name_key) {
            *named_value = source_value;
            return Ok(());
        }
        if variable_map.count_items() >= MAX_NAMED_VARIABLES {
            return Err(describe_name_failure(NameFailure::TooManyNames));
        }
        variable_map.insert(name_bytes.into(), source_value);
        self.change_named_shape();
        Ok(())
    }

    /// The slots of the script's own scope, in the interpreter that runs
    /// the script: the first frame's, wherever it is now.
    #[inline(always)]
    fn find_script_cells(&mut self) -> &mut Vec<ScriptValue> {
        match self.call_record_items.first_mut() {
            Some(call_record) => &mut call_record.caller_cells,
            None => &mut self.slot_cells,
        }
    }

    /// The script's own variables, once it ended, when a function that runs
    /// then may ask for them; the others are freed with the script.
    #[cfg(not(nphp_runtime))]
    fn leave_script_scope(&mut self) -> Option<LeftScope> {
        if !self.shared_world.borrow().reaches_globals {
            return None;
        }
        let script_cells = core::mem::take(self.find_script_cells());
        let named_scope = (!self.named_scope_items.is_empty())
            .then(|| self.named_scope_items.swap_remove(0))
            .filter(|named_scope| named_scope.call_depth == 0);
        Some((script_cells, named_scope))
    }

    /// `$GLOBALS['name']` read, a variable the script names.
    #[inline(never)]
    fn read_global(
        &mut self,
        target_slot: u32,
        global_slot: u32,
        (is_quiet, is_taken): (bool, bool),
    ) -> Result<(), InstructionFailure> {
        let global_cell = &mut self.find_script_cells()[global_slot as usize];
        let found_value = match copy_or_take(global_cell, is_taken) {
            Some(found_value) => found_value,
            None => {
                if !is_quiet {
                    let variable_name = self
                        .script_program
                        .variable_names
                        .find_name(global_slot as usize)
                        .unwrap_or_default();
                    self.warn_unset_global(variable_name.as_bytes());
                }
                ScriptValue::NullValue
            }
        };
        self.write_slot(target_slot, found_value);
        self.check_messages()
    }

    /// `$GLOBALS['name'] = ...`, a variable the script names.
    #[inline(never)]
    fn write_global(
        &mut self,
        global_slot: u32,
        source_operand: ValueOperand,
    ) -> Result<(), InstructionFailure> {
        let source_value = self.read_operand_value(source_operand)?;
        self.find_script_cells()[global_slot as usize] = source_value;
        Ok(())
    }

    #[cold]
    fn warn_unset_global(&mut self, name_bytes: &[u8]) {
        let mut error_message = String::new();
        let _ = NameFailure::UnsetGlobal(name_bytes).write_message(&mut error_message);
        self.add_message(E_WARNING, error_message);
    }

    /// `$GLOBALS[<name>]` read, by the name.
    fn read_global_named(
        &mut self,
        target_slot: u32,
        name_bytes: &[u8],
        (is_quiet, is_taken): (bool, bool),
    ) -> Result<(), InstructionFailure> {
        check_special_name(name_bytes, false).map_err(describe_name_failure)?;
        let found_value = match self.read_global_value(name_bytes, is_taken)? {
            Some(found_value) => found_value,
            None => {
                if !is_quiet {
                    self.warn_unset_global(name_bytes);
                }
                ScriptValue::NullValue
            }
        };
        self.write_slot(target_slot, found_value);
        self.check_messages()
    }

    /// The slot of the script's own variable with the plain name
    /// `name_bytes`, when this interpreter holds the script's variables
    /// and all of them are its own: `None` for any other name or scope,
    /// which the long way finds. The slot found for a name is kept among
    /// the places of the arrays' own hints (`find_number_hints`), by the
    /// name's key; a kept slot is only tried, its name compared.
    #[inline(always)]
    fn find_global_slot(&self, name_bytes: &[u8]) -> Option<usize> {
        let script_program = self.script_program;
        if !self.is_script_scope || script_program.shared_slot_items.is_some() {
            return None;
        }
        let variable_names = &script_program.variable_names;
        let place_hints = crate::array_items::find_number_hints();
        let mixed_word = (crate::scope_names::find_text_key(name_bytes)
            ^ (Rc::as_ptr(variable_names) as u64).rotate_left(29))
        .wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let place_hint =
            &place_hints[(mixed_word >> (64 - place_hints.len().trailing_zeros())) as usize];
        let hinted_slot = usize::from(place_hint.load(core::sync::atomic::Ordering::Relaxed));
        if variable_names.has_plain_name(hinted_slot, [&[], &[], name_bytes]) {
            return Some(hinted_slot);
        }
        let variable_slot = variable_names.find_slot_by_bytes(name_bytes)? as usize;
        if !variable_names.has_plain_name(variable_slot, [&[], &[], name_bytes]) {
            return None;
        }
        place_hint.store(
            variable_slot.min(usize::from(u16::MAX)) as u16,
            core::sync::atomic::Ordering::Relaxed,
        );
        Some(variable_slot)
    }

    /// `$GLOBALS[$name]` read the quick way, the name a string in
    /// `name_slot` of a variable with a value: `false`, with nothing
    /// done, for the long way, which gives PHP's messages.
    #[inline(never)]
    fn read_global_quickly(&mut self, target_slot: u32, name_slot: u32, is_taken: bool) -> bool {
        let ScriptValue::TextString(name_text) = &self.slot_cells[name_slot as usize] else {
            return false;
        };
        let Some(global_slot) = self.find_global_slot(name_text.find_bytes()) else {
            return false;
        };
        let Some(found_value) = copy_or_take(&mut self.find_script_cells()[global_slot], is_taken)
        else {
            return false;
        };
        self.write_slot(target_slot, found_value);
        true
    }

    /// `$GLOBALS[$name] = $value` the quick way, as
    /// [`Self::read_global_quickly`].
    #[inline(never)]
    fn write_global_quickly(&mut self, name_slot: u32, source_slot: u32) -> bool {
        let ScriptValue::TextString(name_text) = &self.slot_cells[name_slot as usize] else {
            return false;
        };
        let Some(global_slot) = self.find_global_slot(name_text.find_bytes()) else {
            return false;
        };
        let source_value = match &self.slot_cells[source_slot as usize] {
            ScriptValue::NoValue => return false,
            source_value => source_value.clone(),
        };
        self.find_script_cells()[global_slot] = source_value;
        true
    }

    /// [`RunInstruction::AddGlobalJoined`] the quick way
    /// ([`add_joined_number`]): `false`, with nothing done, for the steps
    /// as written.
    #[inline(never)]
    fn add_global_joined(&mut self, constant_index: u32, right_slot: u32, added_slot: u32) -> bool {
        let script_program = self.script_program;
        if !self.is_script_scope || script_program.shared_slot_items.is_some() {
            return false;
        }
        let (ScriptValue::IntegerNumber(right_number), ScriptValue::IntegerNumber(added_number)) = (
            &self.slot_cells[right_slot as usize],
            &self.slot_cells[added_slot as usize],
        ) else {
            return false;
        };
        let (right_number, added_number) = (*right_number, *added_number);
        let left_value = &self.constant_values[constant_index as usize];
        add_joined_number(
            self.find_script_cells(),
            &script_program.variable_names,
            left_value,
            (right_number, added_number),
        )
        .is_some()
    }

    /// Where the script's own variable named `name_bytes` is, as this
    /// interpreter knows it.
    fn find_global_place(&mut self, name_bytes: &[u8]) -> GlobalPlace<'_> {
        if !self.is_script_scope {
            return GlobalPlace::HostScope;
        }
        let script_program = self.script_program;
        let variable_names = &script_program.variable_names;
        let shared_slot_items = script_program.shared_slot_items.as_deref();
        if let Some(variable_slot) = variable_names.find_slot_by_bytes(name_bytes) {
            let is_left_there = (variable_slot as usize) < variable_names.count_shared()
                && shared_slot_items
                    .is_some_and(|shared_slots| !shared_slots.contains(&variable_slot));
            return match is_left_there {
                true => GlobalPlace::HostScope,
                false => {
                    GlobalPlace::FoundCell(&mut self.find_script_cells()[variable_slot as usize])
                }
            };
        }
        if let Some(named_scope) = self.named_scope_items.first_mut()
            && named_scope.call_depth == 0
            && let Some(named_value) = named_scope.variable_map.get_mut(name_bytes)
        {
            return GlobalPlace::FoundCell(named_value);
        }
        match shared_slot_items {
            Some(_) => GlobalPlace::HostScope,
            None => GlobalPlace::MissingName,
        }
    }

    /// `$GLOBALS`: a new array of the script's own variables, their names
    /// its keys.
    #[inline(never)]
    fn list_globals(&mut self, target_slot: u32) -> Result<(), InstructionFailure> {
        let global_items = self.list_global_values()?;
        let mut globals_array = ArrayValue::create_with_room(true, global_items.len())
            .ok_or_else(create_text_failure)?;
        for (variable_name, variable_value) in global_items {
            let item_value = create_item(variable_value).ok_or_else(create_text_failure)?;
            globals_array
                .set_item(
                    crate::value_rules::find_text_key(&variable_name),
                    || create_text_key(&variable_name),
                    item_value,
                )
                .map_err(|_| create_text_failure())?;
        }
        self.write_slot(target_slot, ScriptValue::ArrayItems(globals_array));
        Ok(())
    }

    /// The variables with a value of a frame whose names are
    /// `variable_names`: those in its slots, then those made by name.
    fn list_frame_values(
        variable_names: &ScopeNames,
        frame_cells: &[ScriptValue],
        named_scope: Option<&NamedScope>,
    ) -> NamedPairs {
        let mut variable_items = Vec::new();
        let _ = Self::visit_frame_values(
            variable_names,
            frame_cells,
            named_scope,
            |variable_name, variable_value| {
                variable_items.push((variable_name.into(), variable_value.clone()));
                Ok(())
            },
        );
        variable_items
    }

    /// Shows `visit_value` what [`Self::list_frame_values`] lists.
    fn visit_frame_values(
        variable_names: &ScopeNames,
        frame_cells: &[ScriptValue],
        named_scope: Option<&NamedScope>,
        mut visit_value: impl FnMut(&[u8], &ScriptValue) -> Result<(), InstructionFailure>,
    ) -> Result<(), InstructionFailure> {
        for (variable_name, slot_value) in variable_names.list_names().zip(frame_cells) {
            if !matches!(slot_value, ScriptValue::NoValue) {
                visit_value(variable_name.as_bytes(), slot_value)?;
            }
        }
        for (name_bytes, named_value) in named_scope
            .into_iter()
            .flat_map(|named_scope| named_scope.variable_map.iter())
        {
            if !matches!(named_value, ScriptValue::NoValue) {
                visit_value(name_bytes, named_value)?;
            }
        }
        Ok(())
    }

    /// `compact('name')` of a variable that has no value, or `null`.
    #[inline(never)]
    fn compact_slot(
        &mut self,
        target_slot: u32,
        variable_slot: u32,
        name_operand: ValueOperand,
    ) -> Result<(), InstructionFailure> {
        let ValueOperand::ConstantItem(name_index) = name_operand else {
            unreachable!("the name is written in the script");
        };
        let ValueView::TextBytes(name_bytes) =
            view_argument(&self.constant_values[name_index as usize])
        else {
            unreachable!("a name is a string");
        };
        let variable_value = self.slot_cells[variable_slot as usize].clone();
        if matches!(variable_value, ScriptValue::NoValue) {
            self.warn_compact(CompactNotice::UndefinedName(name_bytes));
            return self.check_messages();
        }
        let item_value = create_item(variable_value).ok_or_else(create_text_failure)?;
        let ScriptValue::ArrayItems(result_array) = &mut self.slot_cells[target_slot as usize]
        else {
            unreachable!("the array being made is there");
        };
        add_named_item(result_array, name_bytes, item_value).map_err(|_| create_text_failure())
    }

    #[cold]
    fn warn_compact(&mut self, compact_notice: CompactNotice<'_>) {
        let mut error_message = String::new();
        let _ = compact_notice.write_message(&mut error_message);
        self.add_message(E_WARNING, error_message);
    }

    /// [`RunInstruction::ExtractSlot`] the quick way: whether it was done.
    /// An array whose every key is the one the step's
    /// [`ExtractPlaceList`] kept for its order has each element written
    /// where the list says; any other goes the rules' quick way, which
    /// looks for each variable, and the list keeps what that finds.
    #[inline(never)]
    fn extract_slot(
        &mut self,
        target_slot: u32,
        array_slot: u32,
        (extract_flags, prefix_index): (u8, u32),
        (frame_index, place_index): (u32, u32),
    ) -> bool {
        let ScriptValue::ArrayItems(extract_array) = &self.slot_cells[array_slot as usize] else {
            return false;
        };
        // The array stays this step's while the variables are written.
        let extract_array = extract_array.clone();
        let array_view = extract_array.find_view();
        let kept_items = self
            .kept_places
            .as_ref()
            .and_then(|kept_places| kept_places.extract_place_items.get(place_index as usize))
            .and_then(|place_list| place_list.find_places(array_view, array_slot));
        if let Some(slot_items) = kept_items {
            let mut variable_count = 0;
            for (place_index, &variable_slot) in slot_items
                .iter()
                .enumerate()
                .take(array_view.count_places())
            {
                let Some((item_value, _)) = array_view.find_keyed_value(place_index) else {
                    continue;
                };
                let variable_cell = &mut self.slot_cells[usize::from(variable_slot)];
                let has_value = !matches!(variable_cell, ScriptValue::NoValue);
                // `EXTR_SKIP` and `EXTR_IF_EXISTS`; the other flags write.
                let is_written = match extract_flags {
                    1 => !has_value,
                    6 => has_value,
                    _ => true,
                };
                if is_written && let Some(new_value) = read_item(item_value) {
                    *variable_cell = new_value;
                    variable_count += 1;
                }
            }
            self.write_slot(target_slot, ScriptValue::IntegerNumber(variable_count));
            return true;
        }
        self.extract_and_keep(
            &extract_array,
            (target_slot, array_slot),
            (extract_flags, prefix_index),
            (frame_index, place_index),
        )
    }

    /// [`Self::extract_slot`] for an array whose keys the step has not
    /// kept: the rules' quick way, which looks for each variable; the
    /// step keeps what that finds.
    #[cold]
    #[inline(never)]
    fn extract_and_keep(
        &mut self,
        extract_array: &ArrayValue,
        (target_slot, array_slot): (u32, u32),
        (extract_flags, prefix_index): (u8, u32),
        (frame_index, place_index): (u32, u32),
    ) -> bool {
        let array_view = extract_array.find_view();
        let constant_values = self.constant_values;
        let prefix_bytes = match constant_values.get(prefix_index as usize) {
            Some(ScriptValue::TextString(prefix_text)) => Some(prefix_text.find_bytes()),
            Some(_) => return false,
            None => None,
        };
        let mut found_items = [const { None }; EXTRACT_PLACE_COUNT];
        let mut place_total = 0;
        let mut frame_scope = FrameScope::find_scope(self, frame_index);
        let Some(variable_count) = extract_named_places(
            array_view,
            i64::from(extract_flags),
            prefix_bytes,
            array_slot as usize,
            &mut frame_scope,
            // A key no other place uses is a string made as the script
            // ran, which the next array won't have.
            |element_index, key_text, variable_place| {
                place_total = element_index + 1;
                if let (Some(found_item), true, Ok(variable_place)) = (
                    found_items.get_mut(element_index),
                    is_shared_key(key_text),
                    u16::try_from(variable_place),
                ) {
                    *found_item = Some((key_text.clone(), variable_place));
                }
            },
        ) else {
            return false;
        };
        // Kept only when every element's key is: an array with a hole is
        // told apart by its count of places, which then is not the
        // elements'.
        let is_whole = place_total != 0
            && place_total == array_view.count_places()
            && found_items[..place_total].iter().all(Option::is_some);
        if is_whole
            && let Some(place_list) = self.kept_places.as_mut().and_then(|kept_places| {
                kept_places
                    .extract_place_items
                    .get_mut(place_index as usize)
            })
        {
            *place_list = ExtractPlaceList {
                entry_items: found_items,
            };
        }
        self.write_slot(target_slot, ScriptValue::IntegerNumber(variable_count));
        true
    }

    /// [`RunInstruction::CountVariables`].
    #[inline(never)]
    fn count_variables(&mut self, target_slot: u32, frame_index: u32) {
        let name_count = self.find_frame_names(frame_index).count_names();
        let mut variable_count = self
            .slot_cells
            .iter()
            .take(name_count)
            .filter(|slot_value| !matches!(slot_value, ScriptValue::NoValue))
            .count();
        let call_depth = self.call_depth;
        if let Some(named_scope) = self
            .named_scope_items
            .last()
            .filter(|named_scope| named_scope.call_depth == call_depth)
        {
            variable_count += named_scope
                .variable_map
                .iter()
                .filter(|(_, named_value)| !matches!(named_value, ScriptValue::NoValue))
                .count();
        }
        self.write_slot(
            target_slot,
            ScriptValue::IntegerNumber(variable_count as i64),
        );
    }

    /// `compact(...)`, `extract(...)` or `get_defined_vars()`, on the
    /// variables of the frame that runs.
    #[inline(never)]
    fn use_scope(
        &mut self,
        scope_use: ScopeUse,
        target_slot: u32,
        (argument_slot, argument_count): (u32, u32),
        frame_index: u32,
    ) -> Result<(), InstructionFailure> {
        // `count(get_defined_vars())`: the step is given a number, and
        // gives how many variables have a value.
        if scope_use == ScopeUse::ListVariables
            && argument_count == 1
            && matches!(
                self.slot_cells[argument_slot as usize],
                ScriptValue::IntegerNumber(_)
            )
        {
            let frame_names = Rc::clone(self.find_frame_names(frame_index));
            let call_depth = self.call_depth;
            let named_scope = self
                .named_scope_items
                .last()
                .filter(|named_scope| named_scope.call_depth == call_depth);
            let mut variable_count = 0;
            Self::visit_frame_values(&frame_names, &self.slot_cells, named_scope, |_, _| {
                variable_count += 1;
                Ok(())
            })?;
            self.write_slot(target_slot, ScriptValue::IntegerNumber(variable_count));
            return Ok(());
        }
        // `extract` of an array, with a whole number and a string where
        // it is given them: nothing changes into another type, and
        // nothing is said of a change.
        if scope_use == ScopeUse::ExtractArray
            && let given_cells = &mut self.slot_cells
                [argument_slot as usize..(argument_slot + argument_count) as usize]
            && let [ScriptValue::ArrayItems(_), other_cells @ ..] = &given_cells[..]
            && matches!(
                other_cells,
                [] | [ScriptValue::IntegerNumber(_)]
                    | [ScriptValue::IntegerNumber(_), ScriptValue::TextString(_)]
            )
        {
            let mut plain_values = [const { ScriptValue::NoValue }; 3];
            for (plain_value, given_cell) in plain_values.iter_mut().zip(given_cells) {
                *plain_value = core::mem::replace(given_cell, ScriptValue::NoValue);
            }
            let [
                ScriptValue::ArrayItems(extract_array),
                flags_value,
                prefix_value,
            ] = &plain_values
            else {
                unreachable!("the array was just looked at");
            };
            let extract_flags = match flags_value {
                ScriptValue::IntegerNumber(flags_number) => *flags_number,
                _ => 0,
            };
            let prefix_bytes = match prefix_value {
                ScriptValue::TextString(prefix_text) => Some(prefix_text.find_bytes()),
                _ => None,
            };
            let mut frame_scope = FrameScope::find_scope(self, frame_index);
            let variable_count = extract_checked(
                extract_array.find_view(),
                extract_flags,
                prefix_bytes,
                &mut frame_scope,
            )
            .map_err(|function_failure| {
                fail_function_call(
                    function_failure,
                    "extract",
                    &plain_values[..argument_count as usize],
                )
            })?;
            self.write_slot(target_slot, ScriptValue::IntegerNumber(variable_count));
            return Ok(());
        }
        // They are the call's own, read for the last time.
        let mut short_values = [const { ScriptValue::NoValue }; 3];
        let mut long_values = Vec::new();
        let given_cells =
            &mut self.slot_cells[argument_slot as usize..(argument_slot + argument_count) as usize];
        let argument_values: &[ScriptValue] = if given_cells.len() <= short_values.len() {
            for (argument_value, given_cell) in short_values.iter_mut().zip(&mut *given_cells) {
                *argument_value = core::mem::replace(given_cell, ScriptValue::NoValue);
            }
            &short_values[..given_cells.len()]
        } else {
            long_values.extend(
                given_cells
                    .iter_mut()
                    .map(|given_cell| core::mem::replace(given_cell, ScriptValue::NoValue)),
            );
            &long_values
        };
        let own_name = find_own_name(scope_use.find_function()).unwrap_or("?");
        let given_value = match scope_use {
            ScopeUse::ListVariables => {
                let frame_names = Rc::clone(self.find_frame_names(frame_index));
                let call_depth = self.call_depth;
                let named_scope = self
                    .named_scope_items
                    .last()
                    .filter(|named_scope| named_scope.call_depth == call_depth);
                // Every variable has a value and none was made by name:
                // a copy of the array of the names, each value in its
                // place.
                if let Some(ScriptValue::ArrayItems(name_template)) = argument_values.first()
                    && named_scope.is_none()
                    && let Some(listed_array) = fill_name_template(name_template, &self.slot_cells)
                {
                    self.write_slot(target_slot, ScriptValue::ArrayItems(listed_array));
                    return self.check_messages();
                }
                let mut result_array = ArrayValue::create_empty();
                Self::visit_frame_values(
                    &frame_names,
                    &self.slot_cells,
                    named_scope,
                    |variable_name, variable_value| {
                        let item_value =
                            create_item(variable_value.clone()).ok_or_else(create_text_failure)?;
                        add_named_item(&mut result_array, variable_name, item_value)
                            .map_err(|_| create_text_failure())
                    },
                )?;
                ScriptValue::ArrayItems(result_array)
            }
            ScopeUse::ExtractArray => {
                let notice_list = core::mem::take(&mut self.notice_list);
                let mut frame_scope = FrameScope::find_scope(self, frame_index);
                let extract_result = extract_variables(
                    &[0, 1, 2].map(|argument_index| {
                        argument_values.get(argument_index).map(view_argument)
                    }),
                    &notice_list,
                    &mut frame_scope,
                );
                self.notice_list = notice_list;
                ScriptValue::IntegerNumber(extract_result.map_err(|function_failure| {
                    fail_function_call(function_failure, own_name, argument_values)
                })?)
            }
            ScopeUse::CollectNames => {
                let mut result_array = ArrayValue::create_empty();
                let mut message_items = Vec::new();
                let mut frame_scope = FrameScope::find_scope(self, frame_index);
                let collect_result = (1u32..).zip(argument_values).try_for_each(
                    |(argument_number, argument_value)| {
                        collect_names(
                            view_argument(argument_value),
                            argument_number,
                            &mut frame_scope,
                            &mut result_array,
                            &mut |compact_notice| {
                                let mut error_message = String::new();
                                let _ = compact_notice.write_message(&mut error_message);
                                message_items.push(error_message);
                            },
                        )
                    },
                );
                for error_message in message_items {
                    self.add_message(E_WARNING, error_message);
                }
                collect_result.map_err(|scope_failure| {
                    fail_function_call(
                        scope_failure.create_call_failure(),
                        own_name,
                        argument_values,
                    )
                })?;
                ScriptValue::ArrayItems(result_array)
            }
        };
        self.write_slot(target_slot, given_value);
        self.check_messages()
    }

    /// Gives the scope that runs this code, the script's own, its variables
    /// back while one of the functions it has runs: that may look at them
    /// through `$GLOBALS`, and change them. [`Self::take_script_scope`]
    /// takes them again.
    fn lend_script_scope(&mut self) -> Result<(), InstructionFailure> {
        let script_program = self.script_program;
        let mut script_cells = core::mem::take(self.find_script_cells());
        let left_scope = match self.named_scope_items.first() {
            Some(named_scope) if named_scope.call_depth == 0 => {
                self.change_named_shape();
                self.named_scope_items.remove(0).variable_map
            }
            _ => NamedValues::default(),
        };
        let given_slots = core::mem::take(&mut self.given_slot_items);
        let lend_result = self.eval_host.as_deref_mut().map_or(Ok(()), |eval_host| {
            let (left_values, made_values) =
                split_left_values(script_program, &mut script_cells, left_scope, &given_slots);
            let shared_count = script_program.variable_names.count_shared();
            eval_host.give_scope_slots(
                script_program.shared_slot_items.as_deref(),
                &mut script_cells[..shared_count],
            )?;
            eval_host.give_script_names(left_values, made_values)
        });
        // What it gave is there only, not here too. The slots after the
        // variables hold what the code is working out.
        let variable_count = script_program.variable_names.count_names();
        script_cells[..variable_count].fill_with(|| ScriptValue::NoValue);
        *self.find_script_cells() = script_cells;
        lend_result
    }

    fn take_script_scope(&mut self) -> Result<(), InstructionFailure> {
        let script_program = self.script_program;
        let mut script_cells = core::mem::take(self.find_script_cells());
        let mut given_slots = Vec::new();
        let take_result = self.eval_host.as_deref_mut().map_or(Ok(None), |eval_host| {
            take_scope_values(
                eval_host,
                script_program,
                &mut script_cells,
                &mut given_slots,
            )
        });
        *self.find_script_cells() = script_cells;
        let named_values = take_result?;
        self.given_slot_items = given_slots;
        if let Some(variable_map) = named_values
            && !variable_map.is_empty()
        {
            self.named_scope_items.insert(
                0,
                NamedScope {
                    call_depth: 0,
                    variable_map,
                },
            );
            self.change_named_shape();
        }
        Ok(())
    }

    /// The number of the function the value of `name_operand` names,
    /// for a call by name.
    fn find_function(
        &mut self,
        name_operand: ValueOperand,
        find_kind: FindKind,
    ) -> Result<i64, InstructionFailure> {
        if let Some(ValueView::TextBytes(name_bytes)) = self.view_operand(name_operand)
            && let Some(function_number) = self.find_kept_function(name_bytes, find_kind)
        {
            return Ok(function_number);
        }
        let name_value = self.read_operand_value(name_operand)?;
        let function_number = self.find_function_by_view(view_argument(&name_value), find_kind)?;
        self.keep_found_function(name_value, find_kind, function_number);
        Ok(function_number)
    }

    /// [`Self::find_function`] for the step with the [`FoundPlaceList`] at
    /// `place_index`: the function it found for the same name before, with
    /// no search, when the name is in a slot.
    #[inline(always)]
    fn find_function_at(
        &mut self,
        name_operand: ValueOperand,
        find_kind: FindKind,
        place_index: u32,
    ) -> Result<i64, InstructionFailure> {
        let ValueOperand::SlotValue(name_slot) = name_operand else {
            return self.find_function(name_operand, find_kind);
        };
        let place_key = match &self.slot_cells[name_slot as usize] {
            ScriptValue::TextString(name_text) => PlaceKey::create_key(name_text.find_bytes()),
            _ => None,
        };
        let Some(place_key) = place_key else {
            return self.find_function(name_operand, find_kind);
        };
        if let Some(kept_places) = &self.kept_places
            && let Some(function_number) =
                kept_places.found_place_items[place_index as usize].find_function(place_key)
        {
            return Ok(function_number);
        }
        let function_number = self.find_function(name_operand, find_kind)?;
        if let Some(kept_places) = &mut self.kept_places {
            kept_places.found_place_items[place_index as usize]
                .keep_function(place_key, function_number);
        }
        Ok(function_number)
    }

    /// [`RunInstruction::FindFunctionJoined`]: the index after the find
    /// when the function was found, or `next_index` when the join was done
    /// as written for the find to run, which gives PHP's errors with its
    /// own place. `step_slots` are the target, the join's target, the
    /// constant, the right side and the step's list.
    #[inline(never)]
    fn find_joined_function(
        &mut self,
        step_slots: [u32; 5],
        find_kind: FindKind,
        next_index: usize,
    ) -> Result<usize, InstructionFailure> {
        let [
            target_slot,
            join_slot,
            constant_index,
            right_slot,
            place_index,
        ] = step_slots;
        let number_key = match self.slot_cells[right_slot as usize] {
            ScriptValue::IntegerNumber(right_number) => {
                Some(PlaceKey::create_number_key(right_number))
            }
            _ => None,
        };
        if let Some(number_key) = number_key
            && let Some(kept_places) = &self.kept_places
            && let Some(function_number) =
                kept_places.found_place_items[place_index as usize].find_function(number_key)
        {
            self.write_slot(target_slot, ScriptValue::IntegerNumber(function_number));
            return Ok(next_index + 1);
        }
        let next_index = self.run_text_step(
            &RunInstruction::JoinTextSlot {
                target_slot: join_slot,
                constant_index,
                right_slot,
            },
            next_index,
        )?;
        if let Some(number_key) = number_key
            && let Ok(function_number) =
                self.find_function(ValueOperand::SlotValue(join_slot), find_kind)
            && let Some(kept_places) = &mut self.kept_places
        {
            kept_places.found_place_items[place_index as usize]
                .keep_function(number_key, function_number);
        }
        Ok(next_index)
    }

    /// The number of the function a call by name found by these bytes
    /// before, if it is kept.
    #[inline]
    fn find_kept_function(&self, name_bytes: &[u8], find_kind: FindKind) -> Option<i64> {
        let name_tail = read_name_tail(name_bytes);
        self.found_name_items
            .iter()
            .find(|found_name| {
                found_name.name_tail == name_tail
                    && found_name.name_length == name_bytes.len()
                    && found_name.find_kind == find_kind
                    // The last 8 bytes are all of a short name.
                    && (name_bytes.len() <= 8
                        || matches!(&found_name.name_value, ScriptValue::TextString(found_text)
                            if crate::scope_names::is_same_bytes(
                                found_text.find_bytes(),
                                name_bytes,
                            )))
            })
            .map(|found_name| found_name.function_number)
    }

    /// Keeps the function a call by name found by a string, for the next
    /// call by the same name: in place of the oldest when
    /// [`FOUND_NAME_COUNT`] are kept.
    fn keep_found_function(
        &mut self,
        name_value: ScriptValue,
        find_kind: FindKind,
        function_number: i64,
    ) {
        let ScriptValue::TextString(name_text) = &name_value else {
            return;
        };
        let name_bytes = name_text.find_bytes();
        let found_item = FoundName {
            name_tail: read_name_tail(name_bytes),
            name_length: name_bytes.len(),
            find_kind,
            function_number,
            name_value,
        };
        if self.found_name_items.len() < FOUND_NAME_COUNT {
            self.found_name_items.push(found_item);
            return;
        }
        self.found_name_items[self.next_found_index] = found_item;
        self.next_found_index = (self.next_found_index + 1) % FOUND_NAME_COUNT;
    }

    /// A copy of an operand's value; a variable with no value fails.
    fn read_operand_value(
        &self,
        value_operand: ValueOperand,
    ) -> Result<ScriptValue, InstructionFailure> {
        match value_operand {
            ValueOperand::ConstantValue(integer_value) => {
                Ok(ScriptValue::IntegerNumber(integer_value))
            }
            ValueOperand::ConstantItem(constant_index) => {
                Ok(self.constant_values[constant_index as usize].clone())
            }
            ValueOperand::SlotValue(slot_index) => match &self.slot_cells[slot_index as usize] {
                ScriptValue::NoValue => Err(InstructionFailure::UnsetOperand(0)),
                slot_value => Ok(slot_value.clone()),
            },
        }
    }

    /// The number of the function a value names, for a call by name.
    fn find_function_by_view(
        &mut self,
        name_view: ValueView<'_>,
        find_kind: FindKind,
    ) -> Result<i64, InstructionFailure> {
        let found_number = self.find_any_function(name_view, find_kind)?;
        if find_kind == FindKind::VariableCall
            && let Some(pointer_use) = found_number.and_then(PointerUse::find_use)
            && pointer_use.is_moving()
        {
            return Err(describe_function_failure(pointer_use.refuse_dynamic_call()));
        }
        Ok(found_number.expect("a call finds a function, or fails"))
    }

    /// The number of the function a value names, by PHP's rules: the
    /// program's, nphp's own, or one outside the program (declared by code
    /// from `eval`, or of the program that runs this one's `eval`).
    fn find_any_function(
        &mut self,
        name_view: ValueView<'_>,
        find_kind: FindKind,
    ) -> Result<Option<i64>, InstructionFailure> {
        let function_name_map = self.function_name_map.take().unwrap_or_else(|| {
            Box::new(create_function_name_map(
                self.script_program,
                &self.function_switch_items,
            ))
        });
        let mut value_buffer = ValueBuffer::default();
        let notice_list = NoticeList::default();
        let found_number = find_named_function(
            name_view,
            find_kind,
            &mut value_buffer,
            |bare_name| {
                find_switched_function(&function_name_map, &self.function_switch_items, bare_name)
                    .or_else(|| self.find_outside_function(bare_name))
                    .or_else(|| find_missing_function(bare_name))
            },
            &notice_list,
        );
        self.function_name_map = Some(function_name_map);
        if notice_list.has_notices() {
            for value_notice in notice_list.take_notices() {
                self.notice_list.add_notice(value_notice);
            }
        }
        found_number.map_err(|function_failure| match function_failure {
            // `$name()` of these is PHP's error inside their own frame.
            FunctionFailure::DynamicCall(function_name) => {
                fail_function_call(function_failure, function_name, &[])
            }
            _ => describe_function_failure(function_failure),
        })
    }

    /// Switches on a function when its declaration runs; one whose name
    /// is taken stops the script.
    #[inline(never)]
    fn declare_function(&mut self, function_index: usize) -> Result<(), InstructionFailure> {
        let script_function = &self.script_program.function_items[function_index];
        let function_name = &script_function.function_name;
        let is_on = self.function_switch_items[function_index];
        if script_function.is_contested || is_on || self.arrived_program.is_some() {
            let lower_name = function_name.to_ascii_lowercase();
            let shared_world = Rc::clone(&self.shared_world);
            if let Some(earlier_place) = find_taken_name(self, &shared_world, &lower_name) {
                return Err(describe_failure(
                    CallFailure::FunctionRedeclared.find_stop_kind(),
                    describe_taken_name(function_name, earlier_place),
                    None,
                ));
            }
            let lower_name: Box<[u8]> = lower_name.into_bytes().into();
            // Of several declarations of a name, this is the one now.
            if let Some(function_name_map) = &mut self.function_name_map {
                function_name_map.insert(lower_name.clone(), function_index as i64);
            }
            if let Some(arrived_program) = self.arrived_program {
                let function_map = &mut shared_world.borrow_mut().eval_function_map;
                // A name declared again keeps its place among the others.
                let declared_order = function_map
                    .get(&lower_name)
                    .map_or(function_map.len() as u32, |eval_function| {
                        eval_function.declared_order
                    });
                function_map.insert(
                    lower_name,
                    EvalFunction {
                        prepared_program: Rc::clone(arrived_program),
                        function_index: function_index as u32,
                        declared_order,
                    },
                );
            }
        }
        self.function_switch_items[function_index] = true;
        Ok(())
    }

    /// The index of a function this program declared in another run of
    /// it, by its name in lower case: it is called as this one's own.
    fn find_arrived_function(&self, lower_name: &[u8]) -> Option<usize> {
        let arrived_program = self.arrived_program?;
        let shared_world = self.shared_world.borrow();
        let eval_function = shared_world.eval_function_map.get(lower_name)?;
        Rc::ptr_eq(&eval_function.prepared_program, arrived_program)
            .then_some(eval_function.function_index as usize)
    }

    /// The number of a function the program doesn't have, by its name
    /// (any case), when one can be called: declared by code from `eval`,
    /// or of the program that runs this one's `eval`.
    fn find_outside_function(&mut self, bare_name: &[u8]) -> Option<i64> {
        // Most scripts have none: no name is worked out for nothing.
        if self.outside_function_map.is_empty()
            && self.eval_host.is_none()
            && !self.shared_world.borrow().has_any_eval_function()
        {
            return None;
        }
        let mut lower_store = [0; SHORT_NAME_LENGTH];
        let lower_name = create_lower_name(bare_name, &mut lower_store);
        if let Some(&function_number) = self.outside_function_map.get(&*lower_name) {
            return Some(function_number);
        }
        if let Some(function_index) = self.find_arrived_function(&lower_name) {
            self.function_switch_items[function_index] = true;
            if let Some(function_name_map) = &mut self.function_name_map {
                function_name_map.insert((&*lower_name).into(), function_index as i64);
            }
            return Some(function_index as i64);
        }
        let is_found = self.shared_world.borrow().has_eval_function(&lower_name)
            || self
                .eval_host
                .as_mut()
                .is_some_and(|eval_host| eval_host.find_host_function(&lower_name));
        if !is_found {
            return None;
        }
        let function_number = OUTSIDE_FUNCTION_BASE + self.outside_name_items.len() as i64;
        self.outside_name_items.push((&*lower_name).into());
        self.outside_function_map
            .insert((&*lower_name).into(), function_number);
        Some(function_number)
    }

    /// Calls a function the program doesn't have, by its name in lower
    /// case: one code from `eval` declared runs in an interpreter of its
    /// own; another is the host's.
    fn call_outside_function(
        &mut self,
        lower_name: &[u8],
        argument_values: Vec<ScriptValue>,
    ) -> Result<ScriptValue, InstructionFailure> {
        let eval_function = self
            .shared_world
            .borrow()
            .eval_function_map
            .contains_key(lower_name);
        if eval_function {
            let shared_world = Rc::clone(&self.shared_world);
            let random_seed = self.random_source.pick_number(0, i64::MAX) as u64;
            return call_eval_function(
                self,
                &shared_world,
                random_seed,
                lower_name,
                argument_values,
            );
        }
        self.flush_to_host()
            .map_err(InstructionFailure::RunStopped)?;
        let is_script_scope = self.is_script_scope && self.shared_world.borrow().reaches_globals;
        if is_script_scope {
            self.lend_script_scope()?;
        }
        let eval_host = self
            .eval_host
            .as_mut()
            .expect("a function outside the program was found");
        let call_result = eval_host.call_host_function(lower_name, argument_values);
        // After a failure too: a stack trace may show them.
        if is_script_scope {
            self.take_script_scope()?;
        }
        call_result
    }

    /// Calls the program's function `function_index` now, with these
    /// values, and gives what it gives: for a call from code that another
    /// interpreter runs.
    fn call_function_now(
        &mut self,
        function_index: u32,
        argument_values: Vec<ScriptValue>,
    ) -> Result<ScriptValue, InstructionFailure> {
        let argument_count = argument_values.len() as u32;
        // An error handler's call shows the frames below it, where the
        // warning is.
        let keeps_trace = self.shown_call_place.is_some();
        // The value goes in a slot added to the frame that runs, for the
        // time of the call.
        let target_slot = self.slot_cells.len() as u32;
        self.slot_cells.push(ScriptValue::NoValue);
        let call_result = self.start_call(function_index).and_then(|()| {
            for (argument_index, argument_value) in argument_values.into_iter().enumerate() {
                self.pass_value(function_index, argument_index as u32, argument_value);
            }
            self.finish_call(function_index, argument_count, target_slot)
        });
        let function_block = match call_result {
            Err(InstructionFailure::EnterFunction(function_block)) => function_block,
            Err(InstructionFailure::CallFailed(call_failure)) => {
                self.slot_cells.pop();
                return Err(self.describe_call_failure(
                    CodeInstruction::StartCall { function_index },
                    call_failure,
                ));
            }
            Err(instruction_failure) => {
                self.slot_cells.pop();
                return Err(instruction_failure);
            }
            Ok(()) => unreachable!("a call that is ready enters its function"),
        };
        self.run_entered_call(function_block, keeps_trace)
    }

    /// Runs the function whose call [`Self::call_function_now`] made
    /// ready (its record on top, its value going in the slot added last
    /// to the caller's frame) until it ends, and gives what it gives.
    fn run_entered_call(
        &mut self,
        function_block: usize,
        keeps_trace: bool,
    ) -> Result<ScriptValue, InstructionFailure> {
        let call_base = self.call_record_items.len() - 1;
        // The calls and includes below are the place of another
        // interpreter's frames, in a stack trace.
        let trace_base = self.trace_base;
        let include_count = self.include_record_items.len();
        if !keeps_trace {
            self.trace_base = (call_base, include_count);
        }
        let run_result = self.run_block_above(function_block, call_base);
        self.trace_base = trace_base;
        if let Err(run_stop) = run_result {
            // Each call that failed gives its caller's variables back: the
            // code that called from another interpreter still holds some.
            while self.call_record_items.len() > call_base {
                self.leave_function(ScriptValue::NullValue);
            }
            self.slot_cells.pop();
            self.include_record_items.truncate(include_count);
            return Err(InstructionFailure::RunStopped(run_stop));
        }
        Ok(self.slot_cells.pop().expect("the slot added for the call"))
    }

    /// `eval(code)` (or an include with a worked-out path) in the frame
    /// `frame_index`, on `line_number` of the file `file_index`
    /// ([`run_eval_in`]): the frame's variables get the
    /// values the code leaves.
    fn run_arriving_code(
        &mut self,
        code_source: CodeSource<'_>,
        (frame_index, file_index): (u32, u32),
        line_number: u32,
    ) -> Result<ScriptValue, InstructionFailure> {
        let running_file = &self.script_program.file_items[file_index as usize];
        let variable_names = Rc::clone(self.find_frame_names(frame_index));
        let shared_world = Rc::clone(&self.shared_world);
        let random_seed = self.random_source.pick_number(0, i64::MAX) as u64;
        let eval_place = EvalPlace {
            file_name: &running_file.file_name,
            file_path: &running_file.canonical_path,
            line_number,
        };
        let eval_outcome = run_eval_in(
            self,
            &shared_world,
            random_seed,
            code_source,
            &eval_place,
            &variable_names,
        )?;
        for (error_level, error_message) in eval_outcome.message_items {
            self.add_message(error_level, error_message);
        }
        if let Some(left_values) = eval_outcome.left_values {
            self.give_named_values(left_values);
        }
        for (variable_name, made_value) in eval_outcome.made_values {
            self.write_named_value(&variable_name, frame_index, made_value)?;
        }
        Ok(eval_outcome.eval_value)
    }

    /// The variables the frame that runs made by name are these now.
    fn give_named_values(&mut self, left_values: NamedValues) {
        match self.find_named_scope() {
            Some(named_scope) => named_scope.variable_map = left_values,
            None if left_values.is_empty() => {}
            None => {
                self.named_scope_items.push(NamedScope {
                    call_depth: self.call_depth,
                    variable_map: left_values,
                });
                self.change_named_shape();
            }
        }
    }

    /// `function_exists(<value>)` or `is_callable(<value>)`.
    fn check_function(
        &mut self,
        checked_view: ValueView<'_>,
        find_kind: FindKind,
    ) -> Result<bool, InstructionFailure> {
        Ok(self.find_any_function(checked_view, find_kind)?.is_some())
    }

    /// `function_exists` and `is_callable` of the value of
    /// `checked_operand` ([`CodeInstruction::CheckFunction`]).
    #[inline(never)]
    fn check_named_function(
        &mut self,
        target_slot: u32,
        checked_operand: ValueOperand,
        find_kind: FindKind,
    ) -> Result<(), InstructionFailure> {
        if let Some(is_found) = self.check_short_name(checked_operand) {
            self.write_slot(target_slot, ScriptValue::BooleanValue(is_found));
            return Ok(());
        }
        let checked_value = self.read_operand_value(checked_operand)?;
        if find_kind == FindKind::ExistsCheck
            && let ScriptValue::ArrayItems(_) = checked_value
        {
            // It is no string: PHP's error, with the call's frame.
            self.call_own_function(EXISTS_FUNCTION, &[checked_value])?;
            return Ok(());
        }
        let is_found = self.check_function(view_argument(&checked_value), find_kind)?;
        self.write_slot(target_slot, ScriptValue::BooleanValue(is_found));
        Ok(())
    }

    /// [`ScriptInterpreter::check_named_function`] of a string of at most
    /// [`SHORT_NAME_LENGTH`] bytes with no `\\` first and no `:`, while
    /// no function can come from outside the program: the name put in
    /// lower case once, on the stack, and looked for in the program's
    /// functions, then nphp's own. `None` for any other value, and for a
    /// function of PHP's that nphp doesn't have, which go the long way
    /// with its messages.
    #[inline]
    fn check_short_name(&mut self, checked_operand: ValueOperand) -> Option<bool> {
        let checked_value = match checked_operand {
            ValueOperand::SlotValue(slot_index) => &self.slot_cells[slot_index as usize],
            ValueOperand::ConstantItem(constant_index) => {
                &self.constant_values[constant_index as usize]
            }
            ValueOperand::ConstantValue(_) => return None,
        };
        let ScriptValue::TextString(name_text) = checked_value else {
            return None;
        };
        let name_bytes = name_text.find_bytes();
        let mut lower_store = [0; SHORT_NAME_LENGTH];
        let lower_name = lower_store.get_mut(..name_bytes.len())?;
        lower_name.copy_from_slice(name_bytes);
        self.check_short_bytes(lower_name)
    }

    /// [`ScriptInterpreter::check_short_name`] of a name in a buffer of
    /// its own, which is put in lower case there.
    fn check_short_bytes(&mut self, name_bytes: &mut [u8]) -> Option<bool> {
        if name_bytes.len() > SHORT_NAME_LENGTH
            || name_bytes.first() == Some(&b'\\')
            || crate::value_rules::has_matching_byte(
                name_bytes,
                crate::value_rules::match_colon_bytes,
            )
            || !self.outside_function_map.is_empty()
            || self.eval_host.is_some()
            || self.shared_world.borrow().has_any_eval_function()
        {
            return None;
        }
        name_bytes.make_ascii_lowercase();
        let function_name_map = self.function_name_map.get_or_insert_with(|| {
            Box::new(create_function_name_map(
                self.script_program,
                &self.function_switch_items,
            ))
        });
        if let Some(&function_number) = function_name_map.get(name_bytes)
            && self.function_switch_items[function_number as usize]
        {
            return Some(true);
        }
        // As [`find_lower_function`], with one hash for both filters.
        let name_bit = crate::value_rules::NameFilter::find_name_bit(name_bytes);
        if OWN_NAME_FILTER.has_bit(name_bit)
            && OWN_FUNCTION_ITEMS
                .iter()
                .any(|(function_name, _)| function_name.as_bytes() == name_bytes)
        {
            return Some(true);
        }
        Some(is_php_bit_function(name_bytes, name_bit))
    }

    /// `defined(name)` or `constant(name)` of a constant the script made,
    /// its name a text as written (no `\\` first): the answer is written
    /// in a few steps, and `true` given. Any other call is left for the
    /// long way, which gives PHP's warnings and errors.
    #[inline(never)]
    fn read_known_constant(
        &mut self,
        (target_slot, callee_slot, argument_slot, argument_count): (u32, u32, u32, u32),
    ) -> bool {
        let ScriptValue::IntegerNumber(function_number) = self.slot_cells[callee_slot as usize]
        else {
            return false;
        };
        if argument_count != 1 || !matches!(function_number, DEFINED_FUNCTION | CONSTANT_FUNCTION) {
            return false;
        }
        let ScriptValue::TextString(name_text) = &self.slot_cells[argument_slot as usize] else {
            return false;
        };
        let name_bytes = name_text.find_bytes();
        if name_bytes.first() == Some(&b'\\') {
            return false;
        }
        let Some(found_value) = self
            .shared_world
            .borrow()
            .constant_store
            .find_value(name_bytes)
        else {
            return false;
        };
        let known_value = if function_number == DEFINED_FUNCTION {
            ScriptValue::BooleanValue(true)
        } else {
            found_value
        };
        self.write_slot(target_slot, known_value);
        true
    }

    /// [`RunInstruction::CallOwnSlots`], out of the loop of steps, which
    /// keeps its registers: the index the run goes on at.
    #[inline(never)]
    fn run_own_step(
        &mut self,
        run_instruction: &RunInstruction,
        next_index: usize,
    ) -> Result<usize, InstructionFailure> {
        match *run_instruction {
            RunInstruction::CallOwnSlots {
                target_slot,
                callee_slot,
                argument_slot,
                argument_count,
            } => self.run_own_call(
                (target_slot, callee_slot, argument_slot, argument_count),
                next_index,
            ),
            // The number's copy, and the call past the step that stays.
            RunInstruction::CallOwnNumber {
                target_slot,
                callee_slot,
                argument_slot,
                argument_count,
                function_number,
            } => {
                self.write_slot(callee_slot, ScriptValue::IntegerNumber(function_number));
                self.run_own_call(
                    (target_slot, callee_slot, argument_slot, argument_count),
                    next_index + 1,
                )
            }
            _ => unreachable!("a call of one of nphp's own functions"),
        }
    }

    /// A [`RunInstruction::CallOwnSlots`]: `defined`, `constant` and the
    /// handlers' functions in a few steps when they can be; else the call
    /// of [`Self::call_found`]. Gives the index the run goes on at.
    fn run_own_call(
        &mut self,
        call_slots: (u32, u32, u32, u32),
        next_index: usize,
    ) -> Result<usize, InstructionFailure> {
        let (target_slot, callee_slot, argument_slot, argument_count) = call_slots;
        let is_done = match self.slot_cells[callee_slot as usize] {
            ScriptValue::IntegerNumber(DEFINED_FUNCTION | CONSTANT_FUNCTION) => {
                self.read_known_constant(call_slots)
            }
            ScriptValue::IntegerNumber(
                SET_HANDLER_FUNCTION
                | GET_HANDLER_FUNCTION
                | RESTORE_HANDLER_FUNCTION
                | TRIGGER_ERROR_FUNCTION
                | USER_ERROR_FUNCTION
                | INI_GET_FUNCTION
                | INI_SET_FUNCTION
                | INI_ALTER_FUNCTION
                | INI_RESTORE_FUNCTION
                | TIME_LIMIT_FUNCTION
                | ERROR_REPORTING_FUNCTION
                | PARSE_QUANTITY_FUNCTION
                | MEMORY_USAGE_FUNCTION
                | PEAK_USAGE_FUNCTION,
            ) => self.run_handler_call(call_slots),
            // The list of the files is kept: a call with no value is
            // given it at once.
            ScriptValue::IntegerNumber(INCLUDED_FILES_FUNCTION | REQUIRED_FILES_FUNCTION)
                if argument_count == 0 =>
            {
                let kept_list = self.shared_world.borrow_mut().list_file_array();
                match kept_list {
                    Some(path_list) => {
                        self.write_slot(target_slot, ScriptValue::ArrayItems(path_list));
                        true
                    }
                    None => false,
                }
            }
            _ => false,
        };
        let call_result = if is_done {
            self.check_messages()
        } else {
            self.call_found(target_slot, callee_slot, argument_slot, argument_count)
        };
        match call_result {
            Ok(()) => {}
            // The messages it gave (`trigger_error`'s) are printed, or go
            // to the handler, at once.
            Err(InstructionFailure::Noticed(_)) => self
                .report_notices(self.running_block, next_index - 1)
                .map_err(InstructionFailure::RunStopped)?,
            Err(instruction_failure) => return Err(instruction_failure),
        }
        Ok(next_index)
    }

    /// `get_error_handler()`, `restore_error_handler()`,
    /// `set_error_handler(name)` or `set_error_handler(name, levels)` of
    /// a name found before, its levels a whole number, and
    /// `trigger_error(text)` or `trigger_error(text, level)` of a level
    /// that doesn't end the script: done in a few steps (the message
    /// waits to be printed), and `true` given. Any other call is left for
    /// the long way, which gives PHP's warnings and errors.
    #[inline(never)]
    fn run_handler_call(
        &mut self,
        (target_slot, callee_slot, argument_slot, argument_count): (u32, u32, u32, u32),
    ) -> bool {
        let ScriptValue::IntegerNumber(function_number) = self.slot_cells[callee_slot as usize]
        else {
            return false;
        };
        let handler_value = match (function_number, argument_count) {
            (GET_HANDLER_FUNCTION, 0) => {
                view_handler(self.shared_world.borrow().read_error_handler())
            }
            (RESTORE_HANDLER_FUNCTION, 0) => {
                self.shared_world.borrow_mut().restore_error_handler();
                ScriptValue::BooleanValue(true)
            }
            (TRIGGER_ERROR_FUNCTION | USER_ERROR_FUNCTION, 1 | 2) => {
                use crate::php_messages::{E_USER_DEPRECATED, E_USER_NOTICE, E_USER_WARNING};
                let error_level = match self.slot_cells.get(argument_slot as usize + 1) {
                    _ if argument_count == 1 => E_USER_NOTICE,
                    Some(&ScriptValue::IntegerNumber(
                        error_level @ (E_USER_WARNING | E_USER_NOTICE | E_USER_DEPRECATED),
                    )) => error_level,
                    _ => return false,
                };
                let ScriptValue::TextString(message_text) =
                    &self.slot_cells[argument_slot as usize]
                else {
                    return false;
                };
                if self.is_message_wanted(error_level) {
                    let message_text = message_text.clone();
                    self.add_user_message(error_level, message_text);
                }
                ScriptValue::BooleanValue(true)
            }
            (SET_HANDLER_FUNCTION, 1 | 2) => {
                let level_mask = match self.slot_cells.get(argument_slot as usize + 1) {
                    _ if argument_count == 1 => crate::php_messages::E_ALL,
                    Some(ScriptValue::IntegerNumber(level_mask)) => *level_mask,
                    _ => return false,
                };
                let ScriptValue::TextString(handler_name) =
                    &self.slot_cells[argument_slot as usize]
                else {
                    return false;
                };
                let Some(function_number) =
                    self.find_kept_function(handler_name.find_bytes(), FindKind::HandlerCheck)
                else {
                    return false;
                };
                let error_handler = ErrorHandler {
                    handler_name: handler_name.clone(),
                    // PHP keeps it in a C `int`.
                    level_mask: i64::from(level_mask as i32),
                    function_number,
                    program_key: self.find_program_key(),
                };
                let Some(old_handler) = self
                    .shared_world
                    .borrow_mut()
                    .push_error_handler(Some(error_handler))
                else {
                    return false;
                };
                view_handler(old_handler)
            }
            // The functions for settings.
            _ => {
                return self.run_setting_call((
                    target_slot,
                    callee_slot,
                    argument_slot,
                    argument_count,
                ));
            }
        };
        self.write_slot(target_slot, handler_value);
        true
    }

    /// A message of PHP's own for an error handler, as a string: the one
    /// kept when it is the same message, else a new one, kept.
    fn find_message_value(&mut self, error_message: &str) -> ScriptValue {
        if let Some(kept_text) = &self.handler_message_text
            && kept_text.find_bytes() == error_message.as_bytes()
        {
            return ScriptValue::TextString(kept_text.clone());
        }
        let message_value = create_text_value(error_message.as_bytes());
        if let ScriptValue::TextString(message_text) = &message_value {
            self.handler_message_text = Some(message_text.clone());
        }
        message_value
    }

    /// Calls the function whose number is in `callee_slot` with the
    /// values of the slots from `argument_slot`
    /// ([`CodeInstruction::CallFound`]).
    fn call_found(
        &mut self,
        target_slot: u32,
        callee_slot: u32,
        mut argument_slot: u32,
        mut argument_count: u32,
    ) -> Result<(), InstructionFailure> {
        let ScriptValue::IntegerNumber(mut function_number) = self.slot_cells[callee_slot as usize]
        else {
            unreachable!("a call by name has found its function")
        };
        if matches!(function_number, SPREAD_CALL | SPREAD_ARRAY_CALL) {
            return self.call_spread(
                target_slot,
                argument_slot,
                function_number == SPREAD_ARRAY_CALL,
            );
        }
        loop {
            if let Err(function_failure) = check_own_count(function_number, argument_count) {
                let argument_values = &self.slot_cells
                    [argument_slot as usize..(argument_slot + argument_count) as usize];
                return Err(fail_function_call(
                    function_failure,
                    find_own_name(function_number).unwrap_or("?"),
                    argument_values,
                ));
            }
            if function_number == ARRAY_CALL_FUNCTION {
                let argument_values = self.slot_cells
                    [argument_slot as usize..(argument_slot + argument_count) as usize]
                    .to_vec();
                return self.call_value_list(target_slot, function_number, argument_values);
            }
            if function_number != USER_CALL_FUNCTION {
                break;
            }
            // `call_user_func(name, ...)`: the function its first value
            // names, with the others.
            function_number = match &self.slot_cells[argument_slot as usize] {
                ScriptValue::TextString(name_text)
                    if let Some(kept_number) =
                        self.find_kept_function(name_text.find_bytes(), FindKind::UserCall) =>
                {
                    kept_number
                }
                name_cell => {
                    let name_cell = name_cell.clone();
                    let found_number =
                        self.find_function_by_view(view_argument(&name_cell), FindKind::UserCall)?;
                    self.keep_found_function(name_cell, FindKind::UserCall, found_number);
                    found_number
                }
            };
            argument_slot += 1;
            argument_count -= 1;
        }
        if function_number < 0 {
            let argument_range = argument_slot as usize..(argument_slot + argument_count) as usize;
            let own_value = if argument_range.len() <= MAX_MOVED_ARGUMENTS {
                // The values are in temporary slots of their own, which
                // nothing reads again: they are moved, with no list made.
                let mut moved_items: [ScriptValue; MAX_MOVED_ARGUMENTS] =
                    core::array::from_fn(|_| ScriptValue::NoValue);
                for (moved_item, argument_cell) in moved_items
                    .iter_mut()
                    .zip(&mut self.slot_cells[argument_range.clone()])
                {
                    core::mem::swap(moved_item, argument_cell);
                }
                self.call_own_function(function_number, &moved_items[..argument_range.len()])?
            } else {
                let argument_values = self.slot_cells[argument_range].to_vec();
                self.call_own_function(function_number, &argument_values)?
            };
            self.write_slot(target_slot, own_value);
            return self.check_messages();
        }
        if function_number >= OUTSIDE_FUNCTION_BASE {
            let lower_name =
                self.outside_name_items[(function_number - OUTSIDE_FUNCTION_BASE) as usize].clone();
            let argument_values = self.slot_cells
                [argument_slot as usize..(argument_slot + argument_count) as usize]
                .to_vec();
            let found_value = self.call_outside_function(&lower_name, argument_values)?;
            self.write_slot(target_slot, found_value);
            return Ok(());
        }
        let function_index = function_number as u32;
        self.start_call(function_index)?;
        for argument_index in 0..argument_count {
            let argument_value = self.slot_cells[(argument_slot + argument_index) as usize].clone();
            self.pass_value(function_index, argument_index, argument_value);
        }
        self.finish_call(function_index, argument_count, target_slot)
    }

    /// `name(...$values)`, or `call_user_func_array(name, $values)`: the
    /// number of the function is in `number_slot`, and the array of its
    /// values, which nothing reads again, in the slot after it.
    fn call_spread(
        &mut self,
        target_slot: u32,
        number_slot: u32,
        is_array_call: bool,
    ) -> Result<(), InstructionFailure> {
        let ScriptValue::IntegerNumber(function_number) = self.slot_cells[number_slot as usize]
        else {
            unreachable!("a call by name has found its function")
        };
        let values_value = self.take_slot(number_slot + 1);
        let ScriptValue::ArrayItems(value_array) = &values_value else {
            return Err(refuse_call_values(view_argument(&values_value), is_array_call).into());
        };
        let array_view = value_array.find_view();
        if array_view.has_text_keys() {
            return Err(describe_function_failure(NAMED_ARGUMENT_FAILURE));
        }
        if !(0..OUTSIDE_FUNCTION_BASE).contains(&function_number) {
            return self.call_value_list(target_slot, function_number, list_values(array_view));
        }
        let function_index = function_number as u32;
        self.start_call(function_index)?;
        let mut argument_count = 0;
        for place_index in 0..array_view.count_places() {
            if let Some(item_value) = array_view.find_place_value(place_index) {
                let argument_value = read_item(item_value).ok_or_else(create_text_failure)?;
                self.pass_value(function_index, argument_count, argument_value);
                argument_count += 1;
            }
        }
        self.finish_call(function_index, argument_count, target_slot)
    }

    /// Calls a function by its number with the values of a list.
    fn call_value_list(
        &mut self,
        target_slot: u32,
        function_number: i64,
        argument_values: Vec<ScriptValue>,
    ) -> Result<(), InstructionFailure> {
        let (function_number, argument_values) =
            self.find_listed_call(function_number, argument_values)?;
        if (0..OUTSIDE_FUNCTION_BASE).contains(&function_number) {
            let function_index = function_number as u32;
            self.start_call(function_index)?;
            let argument_count = argument_values.len() as u32;
            for (argument_index, argument_value) in argument_values.into_iter().enumerate() {
                self.pass_value(function_index, argument_index as u32, argument_value);
            }
            return self.finish_call(function_index, argument_count, target_slot);
        }
        let given_value = self.call_found_function(function_number, argument_values)?;
        self.write_slot(target_slot, given_value);
        self.check_messages()
    }

    /// The function that really runs, and its values, of a call by number:
    /// `call_user_func` and `call_user_func_array` call another.
    fn find_listed_call(
        &mut self,
        mut function_number: i64,
        mut argument_values: Vec<ScriptValue>,
    ) -> Result<(i64, Vec<ScriptValue>), InstructionFailure> {
        while matches!(function_number, USER_CALL_FUNCTION | ARRAY_CALL_FUNCTION) {
            if let Err(function_failure) =
                check_own_count(function_number, argument_values.len() as u32)
            {
                return Err(fail_function_call(
                    function_failure,
                    find_own_name(function_number).unwrap_or("?"),
                    &argument_values,
                ));
            }
            if function_number == USER_CALL_FUNCTION {
                let name_value = argument_values.remove(0);
                function_number =
                    self.find_function_by_view(view_argument(&name_value), FindKind::UserCall)?;
                continue;
            }
            function_number = self
                .find_function_by_view(view_argument(&argument_values[0]), FindKind::ArrayCall)
                .map_err(|call_failure| {
                    add_call_frame(call_failure, "call_user_func_array", &argument_values)
                })?;
            argument_values = match &argument_values[1] {
                ScriptValue::ArrayItems(value_array) if value_array.find_view().has_text_keys() => {
                    return Err(describe_function_failure(NAMED_ARGUMENT_FAILURE));
                }
                ScriptValue::ArrayItems(value_array) => list_values(value_array.find_view()),
                other_value => {
                    return Err(fail_function_call(
                        FunctionFailure::OperationFailed(refuse_call_values(
                            view_argument(other_value),
                            true,
                        )),
                        "call_user_func_array",
                        &argument_values,
                    ));
                }
            };
        }
        Ok((function_number, argument_values))
    }

    /// `func_get_args()`, or `...$rest` of a function's parameters: a list
    /// of the values of the call that runs, from `first_position` on.
    fn list_arguments(
        &mut self,
        target_slot: u32,
        frame_index: u32,
        first_position: u32,
    ) -> Result<(), InstructionFailure> {
        let frame_layout = self.bytecode_program.frame_items[frame_index as usize];
        let (Some(count_slot), Some(function_index)) =
            (frame_layout.argument_list_slot, frame_layout.function_index)
        else {
            return Err(fail_function_call(
                FunctionFailure::NoFunctionContext("func_get_args"),
                "func_get_args",
                &[],
            ));
        };
        let ScriptValue::IntegerNumber(argument_count) = self.slot_cells[count_slot as usize]
        else {
            unreachable!("a call keeps how many values it got")
        };
        let parameter_count = self
            .bytecode_program
            .find_parameter_count(self.script_program, function_index as u32);
        let argument_count = argument_count as u32;
        let value_count = argument_count.saturating_sub(first_position);
        // Past the memory limit.
        let mut is_short = false;
        let value_list = ArrayValue::create_list(value_count as usize, |place_index| {
            let argument_position = first_position + place_index as u32;
            // A parameter gives its value now; one past them is kept at the
            // frame's end.
            let value_slot = if argument_position < parameter_count {
                argument_position
            } else {
                frame_layout.slot_count + argument_position - parameter_count
            };
            match &self.slot_cells[value_slot as usize] {
                // The function took its value away.
                ScriptValue::NoValue => ItemValue::NULL_VALUE,
                slot_value => create_item(slot_value.clone()).unwrap_or_else(|| {
                    is_short = true;
                    ItemValue::NULL_VALUE
                }),
            }
        })
        .filter(|_| !is_short)
        .ok_or_else(create_text_failure)?;
        self.write_slot(target_slot, ScriptValue::ArrayItems(value_list));
        Ok(())
    }

    /// Where the value `name_index` of the call `named_index` goes, when it
    /// calls the function `function_number`: a parameter that has no value
    /// yet, or one of the values of `...$args`.
    fn place_named_argument(
        &mut self,
        function_number: i64,
        named_index: u32,
        name_index: u32,
    ) -> Result<ParameterPlace, FunctionFailure<'run>> {
        let named_arguments = &self.bytecode_program.named_call_items[named_index as usize];
        let argument_name = named_arguments.argument_names[name_index as usize].as_bytes();
        let named_place = self
            .find_parameter_place(function_number, argument_name)
            .ok_or(FunctionFailure::UnknownParameter(argument_name))?;
        let is_repeated = matches!(named_place, ParameterPlace::KnownParameter(parameter_index)
                if parameter_index < named_arguments.positional_count)
            || named_arguments.argument_names[..name_index as usize]
                .iter()
                .any(|earlier_name| earlier_name.as_bytes() == argument_name);
        if is_repeated {
            return Err(FunctionFailure::RepeatedParameter(argument_name));
        }
        Ok(named_place)
    }

    /// The parameter named `argument_name` of the function
    /// `function_number`, wherever it is declared.
    fn find_parameter_place(
        &mut self,
        function_number: i64,
        argument_name: &[u8],
    ) -> Option<ParameterPlace> {
        if function_number < 0 {
            return find_own_place(function_number, argument_name);
        }
        let known_place =
            |parameter_index: usize| ParameterPlace::KnownParameter(parameter_index as u32);
        if function_number < OUTSIDE_FUNCTION_BASE {
            return self.script_program.function_items[function_number as usize]
                .function_body
                .as_ref()?
                .find_parameter(argument_name)
                .map(known_place);
        }
        let lower_name =
            self.outside_name_items[(function_number - OUTSIDE_FUNCTION_BASE) as usize].clone();
        self.find_outside_parameter(&lower_name, argument_name)
            .map(known_place)
    }

    /// The parameter of a function outside the program, by its name in
    /// lower case: one code from `eval` declared, or the host's.
    fn find_outside_parameter(&mut self, lower_name: &[u8], argument_name: &[u8]) -> Option<usize> {
        if self
            .shared_world
            .borrow()
            .eval_function_map
            .contains_key(lower_name)
        {
            return find_eval_parameter(&self.shared_world, lower_name, argument_name);
        }
        self.eval_host
            .as_mut()?
            .find_host_parameter(lower_name, argument_name)
    }

    /// A call by name whose last values have names
    /// ([`CodeInstruction::CallNamed`]): each goes to the parameter with
    /// its name. `call_user_func` gives them to the function its first
    /// value names.
    #[inline(never)]
    fn call_named(
        &mut self,
        target_slot: u32,
        callee_slot: u32,
        argument_slot: u32,
        named_index: u32,
    ) -> Result<(), InstructionFailure> {
        let ScriptValue::IntegerNumber(mut function_number) = self.slot_cells[callee_slot as usize]
        else {
            unreachable!("a call by name has found its function")
        };
        let named_arguments = &self.bytecode_program.named_call_items[named_index as usize];
        let argument_names = &named_arguments.argument_names;
        let first_slot = argument_slot as usize;
        let first_named = first_slot + named_arguments.positional_count as usize;
        let mut positional_values = self.slot_cells[first_slot..first_named].to_vec();
        // The values with names, each with its place in the list of names.
        let mut named_values: Vec<(usize, ScriptValue)> = self.slot_cells
            [first_named..first_named + argument_names.len()]
            .iter()
            .cloned()
            .enumerate()
            .collect();
        let is_user_call = function_number == USER_CALL_FUNCTION;
        let fail_last = |instruction_failure| {
            if is_user_call {
                instruction_failure
            } else {
                InstructionFailure::FailedLast(Box::new(instruction_failure))
            }
        };
        while function_number == USER_CALL_FUNCTION {
            if positional_values.is_empty()
                && let Some(callback_index) = named_values
                    .iter()
                    .position(|(name_index, _)| argument_names[*name_index] == "callback")
            {
                positional_values.push(named_values.remove(callback_index).1);
            }
            let fail_user_call = |instruction_failure| match instruction_failure {
                InstructionFailure::ThrownError(mut thrown_error)
                    if thrown_error.call_frame.is_none() =>
                {
                    thrown_error.call_frame = Some(describe_named_call(
                        USER_CALL_FUNCTION,
                        &positional_values,
                        (&named_values, argument_names),
                    ));
                    InstructionFailure::ThrownError(thrown_error)
                }
                instruction_failure => instruction_failure,
            };
            if positional_values.is_empty() {
                return Err(fail_user_call(describe_function_failure(
                    FunctionFailure::WrongCount("call_user_func", "at least 1 argument", 0),
                )));
            }
            function_number = self
                .find_function_by_view(view_argument(&positional_values[0]), FindKind::UserCall)
                .map_err(fail_user_call)?;
            self.keep_found_function(
                positional_values[0].clone(),
                FindKind::UserCall,
                function_number,
            );
            // Each name is one of that function's parameters, before it is
            // called.
            for (name_index, _) in &named_values {
                let argument_name = argument_names[*name_index].as_bytes();
                let name_failure = match self.find_parameter_place(function_number, argument_name) {
                    None => FunctionFailure::UnknownParameter(argument_name),
                    Some(ParameterPlace::KnownParameter(parameter_index))
                        if (parameter_index as usize) + 1 < positional_values.len() =>
                    {
                        FunctionFailure::RepeatedParameter(argument_name)
                    }
                    Some(_) => continue,
                };
                return Err(fail_user_call(describe_function_failure(name_failure)));
            }
            positional_values.remove(0);
        }
        let mut argument_values = positional_values;
        let mut rest_values = Vec::new();
        for (name_index, named_value) in named_values {
            match self.find_parameter_place(function_number, argument_names[name_index].as_bytes())
            {
                Some(ParameterPlace::KnownParameter(parameter_index)) => {
                    let parameter_index = parameter_index as usize;
                    if argument_values.len() <= parameter_index {
                        argument_values.resize(parameter_index + 1, ScriptValue::NoValue);
                    }
                    argument_values[parameter_index] = named_value;
                }
                _ => rest_values.push((name_index, named_value)),
            }
        }
        if function_number >= 0 {
            if function_number >= OUTSIDE_FUNCTION_BASE {
                let lower_name = self.outside_name_items
                    [(function_number - OUTSIDE_FUNCTION_BASE) as usize]
                    .clone();
                let found_value = self.call_outside_function(&lower_name, argument_values)?;
                self.write_slot(target_slot, found_value);
                return Ok(());
            }
            let function_index = function_number as u32;
            let argument_count = argument_values.len() as u32;
            self.start_call(function_index)?;
            for (argument_index, argument_value) in argument_values.into_iter().enumerate() {
                self.pass_value(function_index, argument_index as u32, argument_value);
            }
            return self
                .finish_call(function_index, argument_count, target_slot)
                .map_err(|instruction_failure| match instruction_failure {
                    InstructionFailure::TooFewArguments(few_arguments)
                        if few_arguments.missing_parameter.is_some() =>
                    {
                        fail_last(InstructionFailure::TooFewArguments(few_arguments))
                    }
                    instruction_failure => instruction_failure,
                });
        }
        let own_name = find_own_name(function_number).unwrap_or("?");
        // Those left out before one that is given have PHP's own values.
        for argument_index in 0..argument_values.len() {
            if matches!(argument_values[argument_index], ScriptValue::NoValue) {
                match find_own_default(function_number, argument_index as u32) {
                    Ok(default_view) => {
                        argument_values[argument_index] = create_view_value(default_view);
                    }
                    Err(function_failure) => {
                        for argument_value in &mut argument_values {
                            if matches!(argument_value, ScriptValue::NoValue) {
                                *argument_value = ScriptValue::NullValue;
                            }
                        }
                        return Err(fail_last(fail_function_call(
                            function_failure,
                            own_name,
                            &argument_values,
                        )));
                    }
                }
            }
        }
        if !rest_values.is_empty() {
            let rest_failure = find_rest_failure(function_number, argument_values.len() as u32);
            let mut names_failure = describe_function_failure(rest_failure);
            if let InstructionFailure::ThrownError(thrown_error) = &mut names_failure {
                thrown_error.call_frame = Some(describe_named_call(
                    function_number,
                    &argument_values,
                    (&rest_values, argument_names),
                ));
            }
            return Err(names_failure);
        }
        check_own_count(function_number, argument_values.len() as u32).map_err(
            |function_failure| fail_function_call(function_failure, own_name, &argument_values),
        )?;
        if function_number == ARRAY_CALL_FUNCTION {
            // `call_user_func_array` with its two values given by name: as
            // any other call of it.
            return self.call_value_list(target_slot, function_number, argument_values);
        }
        if ScopeUse::find_use(function_number).is_some() {
            // One written with names is a step of its own
            // (`UseScope`), and PHP stops the others before this.
            return Err(fail_function_call(
                FunctionFailure::IndirectCall(own_name),
                own_name,
                &argument_values,
            ));
        }
        let own_value = self.call_own_function(function_number, &argument_values)?;
        self.write_slot(target_slot, own_value);
        self.check_messages()
    }

    /// A call of one of nphp's own functions (but `call_user_func`):
    /// what it gives. PHP's warnings for it wait in the list.
    fn call_own_function(
        &mut self,
        function_number: i64,
        argument_values: &[ScriptValue],
    ) -> Result<ScriptValue, InstructionFailure> {
        let own_name = find_own_name(function_number).unwrap_or("?");
        let fail_own = |function_failure: FunctionFailure<'_>| {
            fail_function_call(function_failure, own_name, argument_values)
        };
        let argument_view =
            |argument_index: usize| argument_values.get(argument_index).map(view_argument);
        let has_array = argument_values.iter().any(|argument_value| {
            matches!(view_argument(argument_value), ValueView::ArrayItems(_))
        });
        if has_array
            && let Err(operation_failure) = refuse_array_argument(
                function_number,
                argument_values.len(),
                |argument_index| view_argument(&argument_values[argument_index]),
                &self.notice_list,
            )
        {
            return Err(fail_own(FunctionFailure::OperationFailed(
                operation_failure,
            )));
        }
        if let Some(pointer_use) = PointerUse::find_use(function_number) {
            // A call of the script's own is `UsePointer`: this one is by
            // `call_user_func`, which gives a copy.
            if pointer_use.is_moving() {
                let mut warning_text = String::new();
                let _ = pointer_use.write_value_warning(&mut warning_text);
                self.add_message(E_WARNING, warning_text);
            }
            let ScriptValue::ArrayItems(given_array) = &argument_values[0] else {
                return Err(refuse_pointer_value(pointer_use, &argument_values[0]));
            };
            let mut own_array = given_array.clone();
            own_array
                .move_pointer(pointer_use)
                .map_err(|_| create_text_failure())?;
            let pointed_value = read_pointed_value(own_array.find_view(), pointer_use)
                .ok_or_else(create_text_failure)?;
            return Ok(
                pointed_value.map_or_else(|script_value| script_value, ScriptValue::IntegerNumber)
            );
        }
        match function_number {
            INCLUDED_FILES_FUNCTION | REQUIRED_FILES_FUNCTION => {
                let path_list = self
                    .shared_world
                    .borrow_mut()
                    .list_file_array()
                    .ok_or_else(create_text_failure)?;
                Ok(ScriptValue::ArrayItems(path_list))
            }
            DEFINED_FUNCTIONS_FUNCTION => {
                read_flag_argument(
                    own_name,
                    "exclude_disabled",
                    argument_view(0),
                    &self.notice_list,
                );
                if !argument_values.is_empty() {
                    self.add_message(
                        crate::php_messages::E_DEPRECATED,
                        FUNCTION_FLAG_MESSAGE.into(),
                    );
                }
                let mut function_names: Vec<Box<[u8]>> = Vec::new();
                self.list_host_functions(&mut |lower_name| function_names.push(lower_name.into()));
                function_names.extend(self.shared_world.borrow().list_eval_functions());
                let functions_array = list_functions(|own_list| {
                    function_names
                        .iter()
                        .try_for_each(|lower_name| add_listed_text(own_list, lower_name))
                })
                .map_err(|_| create_text_failure())?;
                Ok(ScriptValue::ArrayItems(functions_array))
            }
            DEFINED_CONSTANTS_FUNCTION => {
                let is_grouped =
                    read_flag_argument(own_name, "categorize", argument_view(0), &self.notice_list);
                let shared_world = self.shared_world.borrow();
                let constants_array = list_constants(is_grouped, |own_array| {
                    shared_world.constant_store.visit_constants(
                        &mut |name_bytes, constant_value| {
                            add_named_item(
                                own_array,
                                name_bytes,
                                create_item(constant_value).ok_or(ArrayFailure::MemoryShortage)?,
                            )
                        },
                    )
                })
                .map_err(|_| create_text_failure())?;
                Ok(ScriptValue::ArrayItems(constants_array))
            }
            COUNT_FUNCTION | SIZE_FUNCTION => {
                let element_count = count_items(
                    function_number,
                    view_argument(&argument_values[0]),
                    argument_view(1),
                    &self.notice_list,
                )
                .map_err(fail_own)?;
                Ok(ScriptValue::IntegerNumber(element_count))
            }
            RAND_FUNCTION => {
                let (minimum_number, maximum_number) = convert_random_bounds(
                    view_argument(&argument_values[0]),
                    view_argument(&argument_values[1]),
                    &self.notice_list,
                )?;
                let picked_number = self
                    .random_source
                    .pick_number(minimum_number, maximum_number);
                Ok(ScriptValue::IntegerNumber(picked_number))
            }
            DEFINE_FUNCTION => {
                let is_defined = self.define_constant(argument_values)?;
                Ok(ScriptValue::BooleanValue(is_defined))
            }
            DEFINED_FUNCTION => Ok(ScriptValue::BooleanValue(
                self.check_constant(argument_values)?,
            )),
            CONSTANT_FUNCTION => self.read_named_constant(argument_values),
            EXISTS_FUNCTION | CALLABLE_FUNCTION => {
                let find_kind = if function_number == EXISTS_FUNCTION {
                    FindKind::ExistsCheck
                } else {
                    FindKind::CallableCheck
                };
                let is_found =
                    self.check_function(view_argument(&argument_values[0]), find_kind)?;
                Ok(ScriptValue::BooleanValue(is_found))
            }
            EXIT_FUNCTION | DIE_FUNCTION => Err(self.request_exit(own_name, argument_view(0))),
            ERROR_REPORTING_FUNCTION => {
                let old_level = self.shared_world.borrow().read_error_level();
                if let Some(level_view) = argument_view(0)
                    && let Some(new_level) =
                        convert_error_level(level_view, &self.notice_list).map_err(fail_own)?
                    && new_level != old_level
                {
                    // The setting `error_reporting` takes the number.
                    let mut integer_buffer = [0; 20];
                    let level_text = format_integer(new_level, &mut integer_buffer);
                    self.shared_world
                        .borrow_mut()
                        .write_own_value(OwnSetting::ErrorReporting, level_text);
                }
                Ok(ScriptValue::IntegerNumber(old_level))
            }
            INI_GET_FUNCTION
            | INI_SET_FUNCTION
            | INI_ALTER_FUNCTION
            | INI_RESTORE_FUNCTION
            | CONFIG_VALUE_FUNCTION
            | LOADED_FILE_FUNCTION
            | SCANNED_FILES_FUNCTION
            | PARSE_QUANTITY_FUNCTION => {
                self.call_setting_function(function_number, argument_values)
            }
            MEMORY_USAGE_FUNCTION | PEAK_USAGE_FUNCTION => {
                Ok(ScriptValue::IntegerNumber(find_usage_value(
                    function_number,
                    argument_values.first().map(view_argument),
                    &self.notice_list,
                )))
            }
            RESET_PEAK_FUNCTION => {
                crate::script_memory::reset_peak_usage();
                Ok(ScriptValue::NullValue)
            }
            TIME_LIMIT_FUNCTION => {
                let limit_seconds =
                    convert_time_limit(view_argument(&argument_values[0]), &self.notice_list)
                        .map_err(fail_own)?;
                // The setting takes the number, and the count starts again.
                let mut integer_buffer = [0; 20];
                let seconds_text = format_integer(limit_seconds, &mut integer_buffer);
                self.shared_world
                    .borrow_mut()
                    .write_own_value(OwnSetting::MaxExecutionTime, seconds_text);
                Ok(ScriptValue::BooleanValue(true))
            }
            TRIGGER_ERROR_FUNCTION | USER_ERROR_FUNCTION => {
                let message_spot = ArgumentSpot {
                    function_name: own_name,
                    argument_number: 1,
                    parameter_name: "message",
                };
                let mut value_buffer = ValueBuffer::default();
                let message_view = convert_to_text_argument(
                    message_spot,
                    view_argument(&argument_values[0]),
                    &mut value_buffer,
                    &self.notice_list,
                );
                // The frame shows the message as the function took it:
                // made only for an error, which needs a frame.
                let find_shown_values = || {
                    let mut shown_values = argument_values.to_vec();
                    if matches!(shown_values[0], ScriptValue::NullValue) {
                        shown_values[0] = create_text_value(b"");
                    }
                    shown_values
                };
                let error_level = find_user_level(own_name, argument_view(1), &self.notice_list)
                    .map_err(|function_failure| {
                        fail_function_call(function_failure, own_name, &find_shown_values())
                    })?;
                // A message no handler takes and the level doesn't report
                // shows nothing: none is made.
                if error_level != E_USER_ERROR && !self.is_message_wanted(error_level) {
                    return Ok(ScriptValue::BooleanValue(true));
                }
                if error_level != E_USER_ERROR
                    && let Some(message_text) = match &argument_values[0] {
                        ScriptValue::TextString(message_text) => Some(message_text.clone()),
                        _ => TextValue::create_joined(message_view, b""),
                    }
                {
                    self.add_user_message(error_level, message_text);
                    return Ok(ScriptValue::BooleanValue(true));
                }
                // The bytes become the message with no second copy, when
                // they are UTF-8.
                let error_message =
                    String::from_utf8(message_view.to_vec()).unwrap_or_else(|utf8_failure| {
                        String::from_utf8_lossy(utf8_failure.as_bytes()).into_owned()
                    });
                if error_level == E_USER_ERROR {
                    let shown_values = find_shown_values();
                    self.add_message(
                        E_DEPRECATED,
                        String::from(
                            "Passing E_USER_ERROR to trigger_error() is deprecated since 8.4, throw an exception or call exit with a string message instead",
                        ),
                    );
                    return Err(InstructionFailure::UserFatal(Box::new(ThrownError {
                        thrown_class: None,
                        error_message,
                        call_frame: Some(create_call_frame(own_name, &shown_values)),
                        error_place: None,
                    })));
                }
                self.add_message(error_level, error_message);
                Ok(ScriptValue::BooleanValue(true))
            }
            SET_HANDLER_FUNCTION => {
                let function_number = match argument_values[0] {
                    ScriptValue::NullValue => None,
                    _ => self
                        .find_any_function(
                            view_argument(&argument_values[0]),
                            FindKind::HandlerCheck,
                        )
                        .map_err(|instruction_failure| {
                            add_call_frame(instruction_failure, own_name, argument_values)
                        })?,
                };
                // A function of the script, by a plain name: found at once
                // the next time ([`Self::run_handler_call`]).
                if let (Some(found_number), ScriptValue::TextString(handler_name)) =
                    (function_number, &argument_values[0])
                    && (0..OUTSIDE_FUNCTION_BASE).contains(&found_number)
                    && !handler_name.find_bytes().contains(&b':')
                    && self
                        .find_kept_function(handler_name.find_bytes(), FindKind::HandlerCheck)
                        .is_none()
                {
                    self.keep_found_function(
                        argument_values[0].clone(),
                        FindKind::HandlerCheck,
                        found_number,
                    );
                }
                // PHP reads the levels even for no handler, which keeps them.
                let level_mask = match argument_view(1) {
                    Some(mask_view) => convert_to_integer_argument(
                        ArgumentSpot {
                            function_name: own_name,
                            argument_number: 2,
                            parameter_name: "error_levels",
                        },
                        mask_view,
                        &self.notice_list,
                    )
                    .map_err(|operation_failure| {
                        fail_function_call(
                            FunctionFailure::OperationFailed(operation_failure),
                            own_name,
                            argument_values,
                        )
                    })?,
                    None => crate::php_messages::E_ALL,
                };
                let error_handler = match &argument_values[0] {
                    ScriptValue::TextString(handler_name) => Some(ErrorHandler {
                        handler_name: handler_name.clone(),
                        // PHP keeps it in a C `int`.
                        level_mask: i64::from(level_mask as i32),
                        function_number: function_number.expect("a handler is a function"),
                        program_key: self.find_program_key(),
                    }),
                    _ => None,
                };
                let old_handler = self
                    .shared_world
                    .borrow_mut()
                    .push_error_handler(error_handler)
                    .ok_or_else(|| {
                        add_call_frame(
                            InstructionFailure::OperationFailed(
                                crate::script_memory::find_text_failure(),
                            ),
                            own_name,
                            argument_values,
                        )
                    })?;
                Ok(view_handler(old_handler))
            }
            RESTORE_HANDLER_FUNCTION => {
                self.shared_world.borrow_mut().restore_error_handler();
                Ok(ScriptValue::BooleanValue(true))
            }
            GET_HANDLER_FUNCTION => Ok(view_handler(
                self.shared_world.borrow().read_error_handler(),
            )),
            REGISTER_SHUTDOWN_FUNCTION => {
                let function_value = &argument_values[0];
                self.find_any_function(view_argument(function_value), FindKind::ShutdownCheck)
                    .map_err(|instruction_failure| {
                        add_call_frame(instruction_failure, own_name, argument_values)
                    })?;
                let ScriptValue::TextString(function_name) = function_value else {
                    unreachable!("a function found is a name");
                };
                let is_added = self
                    .shared_world
                    .borrow_mut()
                    .add_shutdown_call(ShutdownCall {
                        function_name: function_name.find_bytes().into(),
                        argument_values: argument_values[1..].to_vec(),
                    });
                if !is_added {
                    return Err(add_call_frame(
                        InstructionFailure::OperationFailed(
                            crate::script_memory::find_text_failure(),
                        ),
                        own_name,
                        argument_values,
                    ));
                }
                Ok(ScriptValue::NullValue)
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
                    view_argument(&argument_values[0]),
                    &mut message_buffer,
                    &self.notice_list,
                )
                .to_vec();
                let mut path_buffer = ValueBuffer::default();
                let log_target = find_log_target(
                    argument_view(1),
                    argument_view(2),
                    &mut path_buffer,
                    &self.notice_list,
                )
                .map_err(fail_own)?;
                match write_log_message(log_target, &message_bytes) {
                    Ok(()) => Ok(ScriptValue::BooleanValue(true)),
                    Err(log_failure) => {
                        let mut message_text = String::new();
                        let _ = log_failure.write_message(
                            log_target,
                            &mut message_text,
                            |path_writer, path_bytes| {
                                path_writer.push_str(&String::from_utf8_lossy(path_bytes));
                                Ok(())
                            },
                        );
                        self.add_message(log_failure.find_level(), message_text);
                        Ok(ScriptValue::BooleanValue(false))
                    }
                }
            }
            _ => unreachable!("nphp's own functions are these"),
        }
    }

    /// A call of a function for settings with the values it usually
    /// takes: `ini_get`, `ini_set`, `ini_alter` and `ini_restore` of a
    /// string (but `ini_set` of `memory_limit` and of PHP's settings),
    /// `set_time_limit` and `error_reporting` of a whole number,
    /// `ini_parse_quantity` of a string well written, and
    /// `memory_get_usage()` and `memory_get_peak_usage()`: done in a few
    /// steps, a setting's value given as a string kept for it. Any other
    /// call is left for the long way, which gives PHP's warnings.
    #[cfg(not(nphp_runtime))]
    #[inline(never)]
    fn run_setting_call(
        &mut self,
        (target_slot, callee_slot, argument_slot, argument_count): (u32, u32, u32, u32),
    ) -> bool {
        let ScriptValue::IntegerNumber(function_number) = self.slot_cells[callee_slot as usize]
        else {
            return false;
        };
        let first_cell = self.slot_cells.get(argument_slot as usize);
        let setting_value = match (function_number, argument_count, first_cell) {
            (MEMORY_USAGE_FUNCTION | PEAK_USAGE_FUNCTION, 0, _) => ScriptValue::IntegerNumber(
                find_usage_value(function_number, None, &self.notice_list),
            ),
            (INI_GET_FUNCTION, 1, Some(ScriptValue::TextString(name_text))) => {
                let name_text = name_text.clone();
                let mut shared_world = self.shared_world.borrow_mut();
                match shared_world.find_named_setting(&name_text) {
                    Some(FoundSetting::FixedValue(fixed_value)) => fixed_value,
                    Some(FoundSetting::OwnValue(own_setting)) => {
                        match shared_world.read_own_text(own_setting) {
                            Some(own_text) => ScriptValue::TextString(own_text),
                            None => return false,
                        }
                    }
                    None => return false,
                }
            }
            (
                INI_SET_FUNCTION | INI_ALTER_FUNCTION,
                2,
                Some(ScriptValue::TextString(name_text)),
            ) => {
                let ScriptValue::TextString(value_text) =
                    &self.slot_cells[argument_slot as usize + 1]
                else {
                    return false;
                };
                let (name_text, value_text) = (name_text.clone(), value_text.clone());
                let mut shared_world = self.shared_world.borrow_mut();
                // `memory_limit` may be refused, with warnings; PHP's
                // settings stop nphp when they change.
                let Some(FoundSetting::OwnValue(own_setting)) =
                    shared_world.find_named_setting(&name_text)
                else {
                    return false;
                };
                if own_setting == OwnSetting::MemoryLimit {
                    return false;
                }
                let Some(old_text) = shared_world.read_own_text(own_setting) else {
                    return false;
                };
                shared_world.write_own_text(own_setting, &value_text);
                ScriptValue::TextString(old_text)
            }
            (INI_RESTORE_FUNCTION, 1, Some(ScriptValue::TextString(name_text))) => {
                let name_text = name_text.clone();
                let mut shared_world = self.shared_world.borrow_mut();
                match shared_world.find_named_setting(&name_text) {
                    Some(FoundSetting::OwnValue(own_setting)) => {
                        shared_world.restore_own_value(own_setting);
                    }
                    Some(FoundSetting::FixedValue(_)) => {}
                    None => return false,
                }
                ScriptValue::NullValue
            }
            (TIME_LIMIT_FUNCTION, 1, Some(&ScriptValue::IntegerNumber(limit_seconds))) => {
                // The setting takes the number, and the count starts again.
                let mut integer_buffer = [0; 20];
                let seconds_text = format_integer(limit_seconds, &mut integer_buffer);
                self.shared_world
                    .borrow_mut()
                    .write_own_value(OwnSetting::MaxExecutionTime, seconds_text);
                ScriptValue::BooleanValue(true)
            }
            (ERROR_REPORTING_FUNCTION, 0 | 1, first_cell) => {
                let new_level = match first_cell {
                    _ if argument_count == 0 => None,
                    // PHP keeps the level in a C `int`: its low 32 bits.
                    Some(&ScriptValue::IntegerNumber(new_level)) => {
                        Some(i64::from(new_level as i32))
                    }
                    _ => return false,
                };
                let mut shared_world = self.shared_world.borrow_mut();
                let old_level = shared_world.read_error_level();
                if let Some(new_level) = new_level
                    && new_level != old_level
                {
                    // The setting `error_reporting` takes the number.
                    let mut integer_buffer = [0; 20];
                    let level_text = format_integer(new_level, &mut integer_buffer);
                    shared_world.write_own_value(OwnSetting::ErrorReporting, level_text);
                }
                ScriptValue::IntegerNumber(old_level)
            }
            (PARSE_QUANTITY_FUNCTION, 1, Some(ScriptValue::TextString(quantity_text))) => {
                match read_quantity(quantity_text.find_bytes(), true) {
                    (quantity_number, None) => ScriptValue::IntegerNumber(quantity_number as i64),
                    (_, Some(_)) => return false,
                }
            }
            _ => return false,
        };
        self.write_slot(target_slot, setting_value);
        true
    }

    /// In a compiled program, code from `eval` calls the functions for
    /// settings the long way.
    #[cfg(nphp_runtime)]
    fn run_setting_call(&mut self, _call_slots: (u32, u32, u32, u32)) -> bool {
        false
    }

    /// The functions of the settings (epic 16, story 4): `ini_get`,
    /// `ini_set`, `ini_alter`, `ini_restore`, `get_cfg_var`,
    /// `php_ini_loaded_file`, `php_ini_scanned_files`,
    /// `ini_parse_quantity`.
    fn call_setting_function(
        &mut self,
        function_number: i64,
        argument_values: &[ScriptValue],
    ) -> Result<ScriptValue, InstructionFailure> {
        let own_name = find_own_name(function_number).unwrap_or("?");
        let mut name_buffer = ValueBuffer::default();
        // The name is read where it is, with no copy made.
        let first_text: &[u8] = match argument_values.first() {
            Some(first_value) => convert_to_text_argument(
                ArgumentSpot {
                    function_name: own_name,
                    argument_number: 1,
                    parameter_name: if function_number == PARSE_QUANTITY_FUNCTION {
                        "shorthand"
                    } else {
                        "option"
                    },
                },
                view_argument(first_value),
                &mut name_buffer,
                &self.notice_list,
            ),
            None => b"",
        };
        let give_text = |found_text: Option<Vec<u8>>| match found_text {
            Some(found_text) => create_text_value(&found_text),
            None => ScriptValue::BooleanValue(false),
        };
        match function_number {
            INI_GET_FUNCTION => {
                let shared_world = self.shared_world.borrow();
                Ok(match find_setting_value(&*shared_world, first_text) {
                    Some(found_value) => create_text_value(found_value.unwrap_or_default()),
                    None => ScriptValue::BooleanValue(false),
                })
            }
            INI_SET_FUNCTION | INI_ALTER_FUNCTION => {
                // `null` is "", with no deprecation: the parameter takes it.
                let mut value_buffer = ValueBuffer::default();
                let value_bytes = format_value(
                    view_argument(&argument_values[1]),
                    &mut value_buffer,
                    &self.notice_list,
                )
                .to_vec();
                let Some(old_value) = find_setting_value(&*self.shared_world.borrow(), first_text)
                    .map(|found_value| found_value.unwrap_or_default().to_vec())
                else {
                    return Ok(ScriptValue::BooleanValue(false));
                };
                let setting_change = change_setting(
                    &mut *self.shared_world.borrow_mut(),
                    first_text,
                    &value_bytes,
                );
                match setting_change {
                    SettingChange::Changed(quantity_warning) => {
                        if let Some(quantity_warning) = quantity_warning {
                            let mut warning_text = String::new();
                            let _ = write_limit_warning(
                                quantity_warning,
                                &value_bytes,
                                &mut warning_text,
                            );
                            self.add_message(E_WARNING, warning_text);
                        }
                        Ok(create_text_value(&old_value))
                    }
                    SettingChange::LimitRefused(quantity_warning, limit_bytes, usage_bytes) => {
                        if let Some(quantity_warning) = quantity_warning {
                            let mut warning_text = String::new();
                            let _ = write_limit_warning(
                                quantity_warning,
                                &value_bytes,
                                &mut warning_text,
                            );
                            self.add_message(E_WARNING, warning_text);
                        }
                        let mut warning_text = String::new();
                        let _ = write_failed_limit(limit_bytes, usage_bytes, &mut warning_text);
                        self.add_message(E_WARNING, warning_text);
                        Ok(ScriptValue::BooleanValue(false))
                    }
                    SettingChange::Refused | SettingChange::NoMemory => {
                        Ok(ScriptValue::BooleanValue(false))
                    }
                    SettingChange::FixedSetting => Err(fail_function_call(
                        FunctionFailure::FixedSetting(first_text),
                        own_name,
                        argument_values,
                    )),
                }
            }
            INI_RESTORE_FUNCTION => {
                restore_setting(&mut *self.shared_world.borrow_mut(), first_text);
                Ok(ScriptValue::NullValue)
            }
            CONFIG_VALUE_FUNCTION => Ok(give_text(
                self.shared_world.borrow().read_config_entry(first_text),
            )),
            LOADED_FILE_FUNCTION => {
                Ok(give_text(self.shared_world.borrow().read_setting_files().0))
            }
            SCANNED_FILES_FUNCTION => {
                Ok(give_text(self.shared_world.borrow().read_setting_files().1))
            }
            _ => {
                let (quantity_number, quantity_warning) = read_quantity(first_text, true);
                if let Some(quantity_warning) = quantity_warning {
                    let mut warning_text = String::new();
                    let _ = quantity_warning.write_message(first_text, &mut warning_text);
                    self.add_message(E_WARNING, warning_text);
                }
                Ok(ScriptValue::IntegerNumber(quantity_number as i64))
            }
        }
    }

    /// `define(name, value)`: `true` for a constant that doesn't exist
    /// yet; `false` and PHP's warning when it does.
    fn define_constant(
        &mut self,
        argument_values: &[ScriptValue],
    ) -> Result<bool, InstructionFailure> {
        let mut value_buffer = ValueBuffer::default();
        let named_constant = find_named_constant(
            view_argument(&argument_values[0]),
            ConstantKind::MakeConstant,
            &mut value_buffer,
            |name_bytes: &[u8]| self.is_own_constant(name_bytes),
            &self.notice_list,
        );
        let name_bytes = match named_constant {
            Ok(NamedConstant::ScriptConstant(name_bytes)) => name_bytes.to_vec(),
            Err(FunctionFailure::ConstantDefined(name_bytes)) => {
                let mut error_message = String::new();
                let _ =
                    FunctionFailure::ConstantDefined(name_bytes).write_message(&mut error_message);
                self.add_message(E_WARNING, error_message);
                return Ok(false);
            }
            Ok(_) => unreachable!("define names a constant of the script, or fails"),
            Err(function_failure) => {
                return Err(fail_function_call(
                    function_failure,
                    "define",
                    argument_values,
                ));
            }
        };
        let mut shared_world = self.shared_world.borrow_mut();
        if shared_world
            .constant_store
            .find_value(&name_bytes)
            .is_some()
        {
            drop(shared_world);
            let mut error_message = String::new();
            let _ = FunctionFailure::ConstantDefined(&name_bytes).write_message(&mut error_message);
            self.add_message(E_WARNING, error_message);
            return Ok(false);
        }
        shared_world
            .constant_store
            .add_value(&name_bytes, argument_values[1].clone())?;
        Ok(true)
    }

    /// `defined(name)`.
    /// Whether `name_bytes` is one of PHP's own constants: never one the
    /// script made (`define` refuses PHP's). PHP's names are looked at
    /// first, as most names are none of them, which their filter says at
    /// once; so a name the script made is looked for only once.
    fn is_own_constant(&self, name_bytes: &[u8]) -> bool {
        is_php_constant(name_bytes)
            && self
                .shared_world
                .borrow()
                .constant_store
                .find_value(name_bytes)
                .is_none()
    }

    fn check_constant(&self, argument_values: &[ScriptValue]) -> Result<bool, InstructionFailure> {
        let mut value_buffer = ValueBuffer::default();
        let named_constant = find_named_constant(
            view_argument(&argument_values[0]),
            ConstantKind::CheckExists,
            &mut value_buffer,
            |name_bytes: &[u8]| self.is_own_constant(name_bytes),
            &self.notice_list,
        )
        .map_err(|function_failure| {
            fail_function_call(function_failure, "defined", argument_values)
        })?;
        Ok(match named_constant {
            NamedConstant::ScriptConstant(name_bytes) => self
                .shared_world
                .borrow()
                .constant_store
                .find_value(name_bytes)
                .is_some(),
            NamedConstant::KnownValue(_) | NamedConstant::PhpConstant => true,
            NamedConstant::MissingConstant => false,
        })
    }

    /// `constant(name)`.
    fn read_named_constant(
        &self,
        argument_values: &[ScriptValue],
    ) -> Result<ScriptValue, InstructionFailure> {
        let fail_constant = |function_failure: FunctionFailure<'_>| {
            // A null name was passed as '', as the frame shows.
            let shown_values: Vec<ScriptValue> = argument_values
                .iter()
                .map(|argument_value| match argument_value {
                    ScriptValue::NullValue => create_text_value(b""),
                    argument_value => argument_value.clone(),
                })
                .collect();
            fail_function_call(function_failure, "constant", &shown_values)
        };
        let mut value_buffer = ValueBuffer::default();
        let named_constant = find_named_constant(
            view_argument(&argument_values[0]),
            ConstantKind::ReadValue,
            &mut value_buffer,
            |name_bytes: &[u8]| self.is_own_constant(name_bytes),
            &self.notice_list,
        )
        .map_err(fail_constant)?;
        match named_constant {
            NamedConstant::ScriptConstant(name_bytes) => {
                let constant_value = self
                    .shared_world
                    .borrow()
                    .constant_store
                    .find_value(name_bytes);
                constant_value
                    .ok_or_else(|| fail_constant(FunctionFailure::UndefinedConstant(name_bytes)))
            }
            NamedConstant::KnownValue(known_value) => Ok(create_view_value(known_value)),
            NamedConstant::PhpConstant | NamedConstant::MissingConstant => {
                unreachable!("reading one of PHP's own constants fails")
            }
        }
    }

    /// A new frame for a call of the function `function_index`.
    fn start_call(&mut self, function_index: u32) -> Result<(), InstructionFailure> {
        if !self.function_switch_items[function_index as usize] {
            return Err(InstructionFailure::CallFailed(
                CallFailure::UndefinedFunction,
            ));
        }
        let bytecode_program = self.bytecode_program;
        let block_index = bytecode_program.function_block_items[function_index as usize].ok_or(
            InstructionFailure::CallFailed(CallFailure::UndefinedFunction),
        )?;
        let frame_index = bytecode_program.block_items[block_index].frame_index;
        let slot_count = bytecode_program.frame_items[frame_index].slot_count as usize;
        let slot_cells = self.take_spare_frame(slot_count);
        self.pending_call_items.push(PendingCall {
            function_index,
            slot_cells,
        });
        Ok(())
    }

    /// Gives the call started last a value: its parameter
    /// `argument_index` gets a copy, if it has one.
    fn pass_argument(
        &mut self,
        function_index: u32,
        argument_index: u32,
        (argument_operand, is_moved): (ValueOperand, bool),
    ) -> Result<(), InstructionFailure> {
        let argument_value = match argument_operand {
            ValueOperand::SlotValue(slot_index) if is_moved => self.take_slot(slot_index),
            ValueOperand::ConstantValue(integer_value) => ScriptValue::IntegerNumber(integer_value),
            ValueOperand::ConstantItem(constant_index) => {
                self.constant_values[constant_index as usize].clone()
            }
            ValueOperand::SlotValue(slot_index) => match &self.slot_cells[slot_index as usize] {
                ScriptValue::NoValue => return Err(InstructionFailure::UnsetOperand(0)),
                slot_value => slot_value.clone(),
            },
        };
        self.pass_value(function_index, argument_index, argument_value);
        Ok(())
    }

    /// Gives the call started last a value: its parameter
    /// `argument_index` gets it; a value past the parameters is kept at
    /// the frame's end when the function asks for its call's values.
    fn pass_value(
        &mut self,
        function_index: u32,
        argument_index: u32,
        argument_value: ScriptValue,
    ) {
        let bytecode_program = self.bytecode_program;
        let parameter_count =
            bytecode_program.find_parameter_count(self.script_program, function_index);
        let pending_call = self
            .pending_call_items
            .last_mut()
            .expect("a value is passed to a call that started");
        debug_assert_eq!(pending_call.function_index, function_index);
        if argument_index < parameter_count {
            pending_call.slot_cells[argument_index as usize] = argument_value;
        } else if bytecode_program.keeps_argument_list(function_index) {
            pending_call.slot_cells.push(argument_value);
        }
    }

    /// Makes the call started last ready: its frame becomes the one that
    /// runs, and [`InstructionFailure::EnterFunction`] says which block
    /// runs next. What the function gives goes in `target_slot` when it
    /// ends.
    fn finish_call(
        &mut self,
        function_index: u32,
        argument_count: u32,
        target_slot: u32,
    ) -> Result<(), InstructionFailure> {
        let mut pending_call = self
            .pending_call_items
            .pop()
            .expect("a call that started is run");
        debug_assert_eq!(pending_call.function_index, function_index);
        let bytecode_program = self.bytecode_program;
        if let Some(count_slot) = bytecode_program.find_argument_list_slot(function_index) {
            pending_call.slot_cells[count_slot as usize] =
                ScriptValue::IntegerNumber(i64::from(argument_count));
        }
        let required_count =
            bytecode_program.find_required_count(self.script_program, function_index);
        let is_missing = pending_call.slot_cells[..required_count as usize]
            .iter()
            .any(|parameter_cell| matches!(parameter_cell, ScriptValue::NoValue));
        if is_missing {
            return Err(self.describe_few_arguments(
                function_index,
                &pending_call.slot_cells,
                argument_count,
            ));
        }
        // Described here: a call by name ends here too, from another
        // instruction.
        if self.call_depth >= MAX_CALL_DEPTH {
            return Err(self.describe_call_failure(
                CodeInstruction::StartCall { function_index },
                CallFailure::CallsTooDeep,
            ));
        }
        // Compiler mode keeps a 1 MiB margin of its stack for itself.
        let frame_slot_count = self.frame_slot_count + pending_call.slot_cells.len();
        if frame_slot_count as u64 * SLOT_SIZE > FRAME_MEMORY_SIZE - 1024 * 1024 {
            return Err(self.describe_call_failure(
                CodeInstruction::StartCall { function_index },
                CallFailure::FramesTooLarge,
            ));
        }
        self.reserve_frame_memory(pending_call.slot_cells.len())?;
        self.frame_slot_count = frame_slot_count;
        let block_index = bytecode_program.function_block_items[function_index as usize]
            .expect("a call that started has a function");
        let caller_cells = core::mem::replace(&mut self.slot_cells, pending_call.slot_cells);
        self.call_depth += 1;
        let shown_place = self
            .shown_call_place
            .take()
            .map(|(shown_block, shown_index)| (shown_block as u32, shown_index as u32));
        self.call_record_items.push(CallRecord::create_record(
            (block_index as u32, target_slot),
            shown_place,
            caller_cells,
            (0, 0, &[]),
        ));
        Err(InstructionFailure::EnterFunction(block_index))
    }

    /// A call of `function_index` that gave no value to a parameter with no
    /// default value: PHP's error, at that parameter. `callee_cells` are
    /// its parameters' slots.
    #[cold]
    fn describe_few_arguments(
        &self,
        function_index: u32,
        callee_cells: &[ScriptValue],
        argument_count: u32,
    ) -> InstructionFailure {
        let script_function = &self.script_program.function_items[function_index as usize];
        let function_body = script_function
            .function_body
            .as_ref()
            .expect("a call that started has a function");
        let missing_index = callee_cells
            .iter()
            .position(|parameter_cell| matches!(parameter_cell, ScriptValue::NoValue))
            .expect("a parameter has no value");
        let required_count = function_body.count_required() as u32;
        let parameter_count = function_body.parameter_items.len() as u32;
        // What a trace shows of those left out before the last value given.
        let mut shown_values =
            callee_cells[..argument_count.min(parameter_count) as usize].to_vec();
        for shown_value in &mut shown_values {
            if matches!(shown_value, ScriptValue::NoValue) {
                *shown_value = ScriptValue::NullValue;
            }
        }
        InstructionFailure::TooFewArguments(Box::new(FewArguments {
            function_name: script_function.function_name.clone(),
            call_failure: CallFailure::find_few_failure(required_count, parameter_count),
            count_pair: (argument_count, required_count),
            missing_parameter: ((missing_index as u32) < argument_count).then(|| {
                let parameter_name = function_body
                    .list_parameter_names()
                    .nth(missing_index)
                    .expect("a parameter has a name");
                (missing_index as u32 + 1, String::from(parameter_name))
            }),
            declared_place: find_parameter_place(
                self.script_program,
                function_index as usize,
                missing_index,
            ),
            call_frame: create_call_frame(&script_function.function_name, &shown_values),
        }))
    }

    /// `$left <operator> $right`, a comparison, by the rules of every
    /// type.
    #[inline(never)]
    fn compare_slots(
        &self,
        comparison_operator: ComparisonOperator,
        left_slot: u32,
        right_slot: u32,
    ) -> Result<bool, InstructionFailure> {
        if let (ScriptValue::TextString(left_text), ScriptValue::TextString(right_text)) = (
            &self.slot_cells[left_slot as usize],
            &self.slot_cells[right_slot as usize],
        ) {
            return Ok(compare_text_pair(
                comparison_operator,
                left_text,
                right_text,
            ));
        }
        let (left_view, right_view) = self.view_operand_pair(
            ValueOperand::SlotValue(left_slot),
            ValueOperand::SlotValue(right_slot),
        )?;
        Ok(compare_values(comparison_operator, left_view, right_view))
    }

    /// `target = $left <=> $right`, by the rules of every type.
    #[inline(never)]
    fn order_slots(
        &mut self,
        target_slot: u32,
        left_slot: u32,
        right_slot: u32,
    ) -> Result<(), InstructionFailure> {
        let (left_view, right_view) = self.view_operand_pair(
            ValueOperand::SlotValue(left_slot),
            ValueOperand::SlotValue(right_slot),
        )?;
        let value_order = compare_loosely(left_view, right_view);
        self.write_slot(target_slot, ScriptValue::IntegerNumber(value_order.into()));
        Ok(())
    }

    /// `target = left <operator> right`, by the rules of every type.
    #[inline(never)]
    fn compute_general(
        &mut self,
        arithmetic_operator: ArithmeticOperator,
        target_slot: u32,
        left_operand: ValueOperand,
        right_operand: ValueOperand,
    ) -> Result<(), InstructionFailure> {
        // `true` and `false` count as 1 and 0, with no warning: with a
        // whole number, as in `2 * ($a < 4)`, the result is one when it
        // fits, in a few steps.
        let read_whole = |value_operand: ValueOperand| match value_operand {
            ValueOperand::ConstantValue(integer_value) => Some(integer_value),
            ValueOperand::SlotValue(slot_index) => match self.slot_cells[slot_index as usize] {
                ScriptValue::IntegerNumber(integer_value) => Some(integer_value),
                ScriptValue::BooleanValue(is_true) => Some(i64::from(is_true)),
                _ => None,
            },
            ValueOperand::ConstantItem(_) => None,
        };
        if let (Some(left_number), Some(right_number)) =
            (read_whole(left_operand), read_whole(right_operand))
            && let Some(whole_result) = match arithmetic_operator {
                ArithmeticOperator::AddOperator => left_number.checked_add(right_number),
                ArithmeticOperator::SubtractOperator => left_number.checked_sub(right_number),
                ArithmeticOperator::MultiplyOperator => left_number.checked_mul(right_number),
                _ => None,
            }
        {
            self.write_slot(target_slot, ScriptValue::IntegerNumber(whole_result));
            return Ok(());
        }
        let (left_view, right_view) = self.view_operand_pair(left_operand, right_operand)?;
        if let (
            ArithmeticOperator::AddOperator,
            ValueView::ArrayItems(left_array),
            ValueView::ArrayItems(right_array),
        ) = (arithmetic_operator, left_view, right_view)
        {
            // `$list += $other`: the list isn't copied when nothing else
            // holds it.
            if left_operand == ValueOperand::SlotValue(target_slot) {
                // `$list += $list`: nothing to add, and the list stays
                // the one it is.
                if left_array == right_array {
                    return Ok(());
                }
                let right_array = right_array.share_array();
                let ScriptValue::ArrayItems(mut left_array) = self.take_slot(target_slot) else {
                    unreachable!("the left side is an array")
                };
                let add_result = add_to_array(&mut left_array, right_array.find_view());
                self.write_slot(target_slot, ScriptValue::ArrayItems(left_array));
                add_result.map_err(OperationFailure::from)?;
                return Ok(());
            }
            let sum_array = add_arrays(left_array, right_array).map_err(OperationFailure::from)?;
            self.write_slot(target_slot, ScriptValue::ArrayItems(sum_array));
            return Ok(());
        }
        if let Some(number_value) =
            compute_plain_numbers(arithmetic_operator, left_view, right_view)
        {
            self.write_number(target_slot, number_value);
            return Ok(());
        }
        if let (ValueView::TextBytes(left_bytes), right_view) = (left_view, right_view)
            && is_text_operation(arithmetic_operator, left_view, right_view)
        {
            let right_bytes = match right_view {
                ValueView::TextBytes(right_bytes) => right_bytes,
                _ => b"",
            };
            let mut result_bytes = vec![
                0;
                measure_text_operation(
                    arithmetic_operator,
                    left_bytes.len(),
                    right_bytes.len()
                )
            ];
            combine_text_bytes(
                arithmetic_operator,
                left_bytes,
                right_bytes,
                &mut result_bytes,
            );
            let text_value = TextValue::create_text(result_bytes).ok_or_else(|| {
                InstructionFailure::OperationFailed(crate::script_memory::find_text_failure())
            })?;
            self.write_slot(target_slot, ScriptValue::TextString(text_value));
            return Ok(());
        }
        let block_layout = self.bytecode_program.block_items[self.running_block].frame_index;
        let (left_view, right_view) = if has_turned_sides(
            arithmetic_operator,
            (target_slot, left_operand, right_operand),
            self.bytecode_program.frame_items[block_layout].variable_count,
            self.constant_values.len() - 1,
        ) {
            (right_view, left_view)
        } else {
            (left_view, right_view)
        };
        let number_value = compute_arithmetic(
            arithmetic_operator,
            left_view,
            right_view,
            &self.notice_list,
        )
        .map_err(InstructionFailure::OperationFailed)?;
        self.write_number(target_slot, number_value);
        self.check_notices()
    }

    /// `target = $left % <divisor>` by the rules of every type.
    #[inline(never)]
    fn compute_modulo(
        &mut self,
        target_slot: u32,
        left_slot: u32,
        divisor_number: u32,
    ) -> Result<(), InstructionFailure> {
        self.compute_general(
            ArithmeticOperator::ModuloOperator,
            target_slot,
            ValueOperand::SlotValue(left_slot),
            ValueOperand::ConstantValue(i64::from(divisor_number)),
        )
    }

    /// Goes to `target_index` when `left < right`, by the rules of every
    /// type: gives the index of the next instruction.
    #[inline(never)]
    fn jump_general(
        &mut self,
        left_operand: ValueOperand,
        right_operand: ValueOperand,
        target_index: u32,
        next_index: usize,
    ) -> Result<usize, InstructionFailure> {
        let (left_view, right_view) = self.view_operand_pair(left_operand, right_operand)?;
        Ok(if compare_loosely(left_view, right_view) < 0 {
            target_index as usize
        } else {
            next_index
        })
    }

    /// `$name++` or `$name--`: gives the value before.
    fn step_variable(
        &mut self,
        step_direction: StepDirection,
        variable_slot: u32,
    ) -> Result<ScriptValue, InstructionFailure> {
        let Some(old_view) = view_value(&self.slot_cells[variable_slot as usize]) else {
            return Err(InstructionFailure::UnsetStep);
        };
        let new_value = match step_value(step_direction, old_view, &self.notice_list) {
            StepOutcome::SteppedNumber(new_number) => create_number_value(new_number),
            StepOutcome::KeptValue => self.slot_cells[variable_slot as usize].clone(),
            StepOutcome::RefusedArray => {
                return Err(OperationFailure::ArrayStep(step_direction).into());
            }
            StepOutcome::IncrementedText => {
                let ValueView::TextBytes(old_bytes) = old_view else {
                    unreachable!("only a string is incremented as text")
                };
                let mut next_bytes = vec![0; old_bytes.len() + 1];
                let next_length = increment_text(old_bytes, &mut next_bytes);
                let text_value = TextValue::create_joined(&next_bytes[..next_length], b"")
                    .ok_or_else(|| {
                        InstructionFailure::OperationFailed(
                            crate::script_memory::find_text_failure(),
                        )
                    })?;
                ScriptValue::TextString(text_value)
            }
        };
        Ok(core::mem::replace(
            &mut self.slot_cells[variable_slot as usize],
            new_value,
        ))
    }

    /// What follows an instruction that gave PHP's warnings, or read a
    /// variable with no value: the warnings are printed with its place;
    /// a variable with no value warns, and the instruction runs again
    /// with `null` in its place, as PHP's. Gives the index of the next
    /// instruction, or the failure that stops the script.
    /// `instruction_index` is the next one's, as the loop has it.
    #[cold]
    #[inline(never)]
    fn recover_failure(
        &mut self,
        block_index: usize,
        instruction_index: usize,
        mut instruction_failure: InstructionFailure,
    ) -> Result<usize, InstructionFailure> {
        let failed_index = instruction_index - 1;
        let mut code_instruction =
            self.bytecode_program.block_items[block_index].instruction_items[failed_index];
        loop {
            match instruction_failure {
                InstructionFailure::Noticed(next_index) => {
                    self.report_notices(block_index, failed_index)
                        .map_err(InstructionFailure::RunStopped)?;
                    return Ok(if next_index == usize::MAX {
                        instruction_index
                    } else {
                        next_index
                    });
                }
                InstructionFailure::UnsetOperand(mut operand_index) => {
                    // A step that turned its two values around means the
                    // other one: the first is written in the script.
                    if operand_index == 0
                        && !matches!(
                            list_operands(code_instruction)[0],
                            Some(ValueOperand::SlotValue(_))
                        )
                    {
                        operand_index = 1;
                    }
                    self.warn_unset_operand(block_index, failed_index, operand_index)
                        .map_err(InstructionFailure::RunStopped)?;
                    let replaced_instruction =
                        replace_operand(code_instruction, operand_index, self.null_operand);
                    // Never again the same instruction: the loop ends.
                    assert!(
                        replaced_instruction != code_instruction,
                        "an operand with no value is one the instruction lists"
                    );
                    code_instruction = replaced_instruction;
                }
                InstructionFailure::UserFatal(thrown_error) => {
                    self.report_notices(block_index, failed_index)
                        .map_err(InstructionFailure::RunStopped)?;
                    let (file_path, line_number) =
                        self.find_instruction_place(block_index, failed_index);
                    let is_handled = self
                        .call_error_handler(
                            (E_USER_ERROR, &thrown_error.error_message, None),
                            (&file_path, line_number),
                            (block_index, failed_index),
                        )
                        .map_err(InstructionFailure::RunStopped)?;
                    if !is_handled {
                        return Err(InstructionFailure::ThrownError(thrown_error));
                    }
                    if let CodeInstruction::CallFound { target_slot, .. } = code_instruction {
                        self.write_slot(target_slot, ScriptValue::BooleanValue(true));
                    }
                    return Ok(instruction_index);
                }
                InstructionFailure::WarnedPart(part_index) => {
                    let is_array = matches!(
                        list_operands(code_instruction)[part_index]
                            .and_then(|part_operand| self.view_operand(part_operand)),
                        Some(ValueView::ArrayItems(_))
                    );
                    self.notice_list.add_notice(if is_array {
                        ValueNotice::ArrayText
                    } else {
                        ValueNotice::NotNumberText
                    });
                    self.report_notices(block_index, failed_index)
                        .map_err(InstructionFailure::RunStopped)?;
                    if let CodeInstruction::JoinParts { part_items, .. } = &mut code_instruction {
                        part_items[part_index] = if is_array {
                            PartOperand::ARRAY_TEXT
                        } else {
                            PartOperand::NAN_TEXT
                        };
                    }
                }
                InstructionFailure::UnsetStep => {
                    self.warn_unset_operand(block_index, failed_index, usize::MAX)
                        .map_err(InstructionFailure::RunStopped)?;
                    self.slot_cells[find_step_slot(code_instruction)] = ScriptValue::NullValue;
                }
                other_failure => return Err(other_failure),
            }
            match self.run_general_step(code_instruction, instruction_index) {
                Ok(next_index) => return Ok(next_index),
                Err(next_failure) => instruction_failure = next_failure,
            }
        }
    }

    /// PHP's warning for a variable with no value that the instruction
    /// reads (`operand_index`, or `usize::MAX` for the variable of `++`
    /// or `--`), after those waiting.
    #[cold]
    fn warn_unset_operand(
        &mut self,
        block_index: usize,
        instruction_index: usize,
        operand_index: usize,
    ) -> Result<(), RunStop> {
        let code_block = &self.bytecode_program.block_items[block_index];
        let instruction_place = code_block.place_items[instruction_index];
        let code_instruction = code_block.instruction_items[instruction_index];
        let (variable_slot, line_number) = if operand_index == usize::MAX {
            (
                find_step_slot(code_instruction),
                instruction_place.instruction_line,
            )
        } else {
            let slot_index = match list_operands(code_instruction)[operand_index] {
                Some(ValueOperand::SlotValue(slot_index)) => slot_index as usize,
                _ => 0,
            };
            let operand_line = instruction_place
                .operand_lines
                .get(operand_index)
                .copied()
                .unwrap_or(0);
            (
                slot_index,
                if operand_line == 0 {
                    instruction_place.instruction_line
                } else {
                    operand_line
                },
            )
        };
        let variable_name =
            self.find_slot_name(block_index, instruction_place.inline_site, variable_slot);
        const WARNING_START: &[u8] = b"Undefined variable $";
        let file_path = self.find_place_file(block_index, instruction_place.inline_site);
        // The same warning once more, and none waiting: the handler gets
        // the string it was given before.
        if let Some(kept_text) = &self.handler_message_text
            && kept_text.find_bytes().strip_prefix(WARNING_START) == Some(variable_name.as_bytes())
            && self.pending_message_items.is_empty()
            && !self.notice_list.has_notices()
        {
            let message_text = kept_text.clone();
            let instruction_item = (block_index, instruction_index);
            if !self.call_error_handler(
                (E_WARNING, "", Some(message_text.clone())),
                (file_path, line_number),
                instruction_item,
            )? {
                self.print_message(
                    (
                        E_WARNING,
                        &String::from_utf8_lossy(message_text.find_bytes()),
                    ),
                    (file_path, line_number),
                )?;
            }
            return Ok(());
        }
        let mut warning_text = String::with_capacity(WARNING_START.len() + variable_name.len());
        warning_text.push_str("Undefined variable $");
        warning_text.push_str(variable_name);
        self.add_message(E_WARNING, warning_text);
        self.print_messages(file_path, line_number, (block_index, instruction_index))
    }

    /// The name of the variable in a slot of the frame that runs the
    /// block (or of the function whose body a call copied there).
    fn find_slot_name(&self, block_index: usize, inline_site: u32, slot_index: usize) -> &str {
        let bytecode_program = self.bytecode_program;
        if inline_site != 0 {
            let inline_call = &bytecode_program.inline_site_items[inline_site as usize - 1];
            let function_body = self.script_program.function_items
                [inline_call.function_index as usize]
                .function_body
                .as_ref()
                .expect("an inlined function is declared");
            if let Some(variable_name) = slot_index
                .checked_sub(inline_call.slot_offset as usize)
                .and_then(|body_slot| function_body.variable_names.find_name(body_slot))
            {
                return variable_name;
            }
        }
        let frame_index = bytecode_program.block_items[block_index].frame_index;
        bytecode_program
            .find_variable_names(self.script_program, frame_index)
            .find_name(slot_index)
            .unwrap_or("?")
    }

    /// The real path of the file of an instruction: its block's, or that
    /// of the function whose body a call copied there.
    fn find_place_file(&self, block_index: usize, inline_site: u32) -> &'run str {
        let file_index = if inline_site != 0 {
            let inline_call = &self.bytecode_program.inline_site_items[inline_site as usize - 1];
            self.script_program.function_items[inline_call.function_index as usize]
                .function_body
                .as_ref()
                .expect("an inlined function is declared")
                .file_index
        } else {
            self.bytecode_program.block_items[block_index].file_index
        };
        &self.script_program.file_items[file_index].canonical_path
    }

    /// Prints PHP's warnings waiting for an instruction, with its place.
    #[cold]
    fn report_notices(
        &mut self,
        block_index: usize,
        instruction_index: usize,
    ) -> Result<(), RunStop> {
        let instruction_place =
            self.bytecode_program.block_items[block_index].place_items[instruction_index];
        let file_path = self.find_place_file(block_index, instruction_place.inline_site);
        self.print_messages(
            file_path,
            instruction_place.instruction_line,
            (block_index, instruction_index),
        )
    }

    /// Whether a message of `message_level` would do anything: a handler
    /// takes it, or the level of `error_reporting` reports it.
    fn is_message_wanted(&self, message_level: i64) -> bool {
        let shared_world = self.shared_world.borrow();
        message_level & shared_world.read_error_level() != 0
            || shared_world
                .read_handler_levels()
                .is_some_and(|level_mask| level_mask & message_level & !UNHANDLED_LEVELS != 0)
    }

    /// Keeps the message of `trigger_error`, the script's string, to
    /// print with the instruction's place, after those an operation gave
    /// ([`ScriptInterpreter::user_message_text`]).
    fn add_user_message(&mut self, error_level: i64, message_text: TextValue) {
        self.take_notices();
        if let Some((message_index, kept_text)) = self.user_message_text.take() {
            self.pending_message_items[message_index].1 =
                String::from_utf8_lossy(kept_text.find_bytes()).into_owned();
        }
        self.user_message_text = Some((self.pending_message_items.len(), message_text));
        self.pending_message_items
            .push((error_level, String::new()));
    }

    /// Keeps a warning to print with the instruction's place, after
    /// those an operation gave.
    #[cold]
    fn add_message(&mut self, error_level: i64, error_message: String) {
        self.take_notices();
        self.pending_message_items
            .push((error_level, error_message));
    }

    /// This interpreter's own number: each numbers the functions code
    /// from `eval` declares its own way.
    fn find_program_key(&self) -> usize {
        self.interpreter_key
    }

    /// Calls the error handler for a warning of `message_level` at this
    /// place, when one is set for its level, as PHP does: with no handler
    /// while it runs, and `false` from it to print PHP's line too. Gives
    /// whether it took the warning.
    #[cold]
    fn call_error_handler(
        &mut self,
        (message_level, error_message, message_text): (i64, &str, Option<TextValue>),
        (file_path, line_number): (&str, u32),
        instruction_item: (usize, usize),
    ) -> Result<bool, RunStop> {
        let Some(level_mask) = self.shared_world.borrow().read_handler_levels() else {
            return Ok(false);
        };
        if level_mask & message_level & !UNHANDLED_LEVELS == 0 {
            return Ok(false);
        }
        let (block_index, instruction_index) = instruction_item;
        // A handler that calls itself without end: PHP's error, where the
        // error that would call it once more was given.
        if self.shared_world.borrow().handler_depth >= MAX_HANDLER_DEPTH {
            return Err(self.create_failure(
                block_index,
                instruction_index,
                describe_failure(
                    Some(Some(ThrownClass::Error)),
                    String::from(STACK_LIMIT_MESSAGE),
                    None,
                ),
            ));
        }
        let Some(error_handler) = self.shared_world.borrow_mut().take_error_handler() else {
            return Ok(false);
        };
        // The file's path, made once for the warnings of a file.
        let path_value = match &self.handler_path_value {
            Some((kept_path, path_value)) if **kept_path == *file_path => path_value.clone(),
            _ => {
                let path_value = create_text_value(file_path.as_bytes());
                self.handler_path_value = Some((file_path.into(), path_value.clone()));
                path_value
            }
        };
        let mut argument_values = [
            ScriptValue::IntegerNumber(message_level),
            match message_text {
                Some(message_text) => ScriptValue::TextString(message_text),
                None => self.find_message_value(error_message),
            },
            path_value,
            ScriptValue::IntegerNumber(i64::from(line_number)),
        ];
        // Code from `eval`, or a compiled program, numbers the functions
        // its own way: the handler is found by its name.
        let found_number = if error_handler.program_key == self.find_program_key() {
            Ok(error_handler.function_number)
        } else {
            self.find_any_function(
                ValueView::TextBytes(error_handler.handler_name.find_bytes()),
                FindKind::HandlerCheck,
            )
            .map(|function_number| function_number.expect("a handler is a function"))
        };
        let call_result = found_number.and_then(|function_number| {
            self.shown_call_place = Some(instruction_item);
            self.shared_world.borrow_mut().handler_depth += 1;
            // The value goes in a slot added to the frame that runs, for
            // the time of the call.
            self.slot_cells.push(ScriptValue::NoValue);
            let call_result = if self.start_handler_call(function_number, &mut argument_values) {
                let function_block = self
                    .call_record_items
                    .last()
                    .map_or(0, |call_record| call_record.read_callee_block() as usize);
                self.run_entered_call(function_block, true)
            } else {
                self.slot_cells.pop();
                self.call_found_function(function_number, argument_values.into())
            };
            self.shared_world.borrow_mut().handler_depth -= 1;
            self.shown_call_place = None;
            call_result
        });
        // A handler that set none (or set `null`) leaves itself set.
        self.shared_world
            .borrow_mut()
            .give_back_handler(error_handler);
        match call_result {
            Ok(handler_value) => Ok(!matches!(handler_value, ScriptValue::BooleanValue(false))),
            Err(InstructionFailure::RunStopped(run_stop)) => Err(run_stop),
            Err(instruction_failure) => {
                Err(self.create_failure(block_index, instruction_index, instruction_failure))
            }
        }
    }

    /// Calls the function `function_number` names (as a call by name
    /// finds it) with these values, now, and gives what it gives.
    fn call_found_function(
        &mut self,
        function_number: i64,
        argument_values: Vec<ScriptValue>,
    ) -> Result<ScriptValue, InstructionFailure> {
        let (function_number, argument_values) =
            self.find_listed_call(function_number, argument_values)?;
        if function_number < 0 {
            let own_name = find_own_name(function_number).unwrap_or("?");
            check_own_count(function_number, argument_values.len() as u32).map_err(
                |function_failure| fail_function_call(function_failure, own_name, &argument_values),
            )?;
            return self.call_own_function(function_number, &argument_values);
        }
        if function_number >= OUTSIDE_FUNCTION_BASE {
            let lower_name =
                self.outside_name_items[(function_number - OUTSIDE_FUNCTION_BASE) as usize].clone();
            return self.call_outside_function(&lower_name, argument_values);
        }
        self.call_function_now(function_number as u32, argument_values)
    }

    /// Prints the warnings a function for the end left with no place
    /// (one of nphp's own): PHP's `Unknown` file, line 0.
    #[cfg(not(nphp_runtime))]
    fn print_messages_unplaced(&mut self) -> Result<(), RunStop> {
        self.print_messages("Unknown", 0, (0, 0))
    }

    /// Calls a function for the end of the script, as PHP does: with no
    /// place in a stack trace.
    #[cfg(not(nphp_runtime))]
    fn call_shutdown_function(&mut self, shutdown_call: ShutdownCall) -> Result<(), RunStop> {
        let mut is_own_call = false;
        let call_result = self
            .find_any_function(
                ValueView::TextBytes(&shutdown_call.function_name),
                FindKind::ShutdownCheck,
            )
            .and_then(|function_number| {
                let function_number = function_number.expect("a function for the end exists");
                is_own_call = function_number < 0 && function_number != USER_CALL_FUNCTION;
                self.call_found_function(function_number, shutdown_call.argument_values)
            });
        match call_result {
            Ok(_) => self.print_messages_unplaced(),
            Err(InstructionFailure::RunStopped(run_stop)) => Err(run_stop),
            // Too few values: the call has no place to name.
            Err(InstructionFailure::TooFewArguments(few_arguments)) => {
                let error_message = few_arguments.create_message(None);
                let FewArguments {
                    declared_place,
                    call_frame,
                    ..
                } = *few_arguments;
                Err(RunStop::PhpFatal(Box::new(FatalReport {
                    thrown_class: Some(ThrownClass::ArgumentCountError),
                    error_message,
                    error_place: declared_place.unwrap_or_default(),
                    frame_items: vec![TraceFrame {
                        call_place: None,
                        call_text: call_frame,
                    }],
                    added_level: u32::MAX,
                })))
            }
            Err(exit_failure @ InstructionFailure::ExitCalled(_)) => {
                self.print_messages_unplaced()?;
                Err(self.create_failure(0, 0, exit_failure))
            }
            Err(instruction_failure) => match self.create_failure(0, 0, instruction_failure) {
                RunStop::PhpFatal(mut fatal_report) => {
                    // The call has no place: `[internal function]`.
                    if let Some(first_frame) = fatal_report.frame_items.first_mut() {
                        first_frame.call_place = None;
                    }
                    // Thrown by nphp's own function itself: no file runs.
                    if is_own_call || fatal_report.error_place.1 == 0 {
                        fatal_report.error_place.0 = "[no active file]".to_string();
                        fatal_report.error_place.1 = 0;
                    }
                    Err(RunStop::PhpFatal(fatal_report))
                }
                run_stop => Err(run_stop),
            },
        }
    }

    /// The warnings an operation gave, kept with the others.
    fn take_notices(&mut self) {
        // Most often none: the list is not copied out.
        if !self.notice_list.has_notices() {
            return;
        }
        for value_notice in self.notice_list.take_notices() {
            let mut error_message = String::new();
            let _ = value_notice.write_message(&mut error_message);
            self.pending_message_items
                .push((value_notice.find_level(), error_message));
        }
    }

    /// PHP's line for a message no handler took, where the settings show
    /// it, when `error_reporting` reports its level.
    #[cold]
    fn print_message(
        &mut self,
        (message_level, error_message): (i64, &str),
        (file_path, line_number): (&str, u32),
    ) -> Result<(), RunStop> {
        if message_level & self.shared_world.borrow().read_error_level() == 0 {
            return Ok(());
        }
        let show_rule = self.shared_world.borrow().read_show_rule();
        for report_head in show_rule.find_report_heads() {
            let mut message_line = String::new();
            let _ = write_message_line(
                message_level,
                error_message.as_bytes(),
                (file_path.as_bytes(), line_number),
                report_head,
                &mut message_line,
            );
            if report_head.is_error_stream() {
                write_error_stream(message_line.as_bytes());
            } else {
                self.write_output(message_line.as_bytes())?;
            }
        }
        Ok(())
    }

    /// Prints the warnings waiting, at this place (of the instruction
    /// `instruction_item`): each goes to the error handler first, when
    /// one is set for its level; those it doesn't take, of a level that
    /// `error_reporting` reports, are printed.
    #[cold]
    fn print_messages(
        &mut self,
        file_path: &str,
        line_number: u32,
        instruction_item: (usize, usize),
    ) -> Result<(), RunStop> {
        self.take_notices();
        // Taken while a handler runs, which may warn too; its memory is
        // given back for the next warnings.
        let mut message_items = core::mem::take(&mut self.pending_message_items);
        let mut user_message_text = self.user_message_text.take();
        for (message_index, (mut message_level, mut error_message)) in
            message_items.drain(..).enumerate()
        {
            if let Some(slot_index) = find_unset_slot(message_level) {
                let (block_index, instruction_index) = instruction_item;
                let inline_site = self.bytecode_program.block_items[block_index].place_items
                    [instruction_index]
                    .inline_site;
                message_level = E_WARNING;
                error_message = format!(
                    "Undefined variable ${}",
                    self.find_slot_name(block_index, inline_site, slot_index)
                );
            }
            let message_text = match user_message_text.take() {
                Some((text_index, message_text)) if text_index == message_index => {
                    Some(message_text)
                }
                kept_text => {
                    user_message_text = kept_text;
                    None
                }
            };
            if self.call_error_handler(
                (message_level, &error_message, message_text.clone()),
                (file_path, line_number),
                instruction_item,
            )? {
                continue;
            }
            if let Some(message_text) = message_text {
                error_message = String::from_utf8_lossy(message_text.find_bytes()).into_owned();
            }
            self.print_message((message_level, &error_message), (file_path, line_number))?;
        }
        if self.pending_message_items.is_empty() {
            self.pending_message_items = message_items;
        }
        Ok(())
    }

    /// The stop for an instruction that failed: PHP's error that ends the
    /// script, with its stack trace, or nphp's own message for its
    /// limits. Built only then, so the loop carries no names or lines.
    /// The warnings waiting are printed first.
    #[cold]
    #[inline(never)]
    fn create_failure(
        &mut self,
        block_index: usize,
        instruction_index: usize,
        instruction_failure: InstructionFailure,
    ) -> RunStop {
        if let InstructionFailure::WarnedFirst(warned_failure) = instruction_failure {
            let (message_items, instruction_failure) = *warned_failure;
            for (error_level, error_message) in message_items {
                self.add_message(error_level, error_message);
            }
            return self.create_failure(block_index, instruction_index, instruction_failure);
        }
        if let Err(run_stop) = self.report_notices(block_index, instruction_index) {
            return run_stop;
        }
        if let InstructionFailure::ExitCalled(exit_call) = instruction_failure {
            let (exit_status, exit_text) = *exit_call;
            return match self.write_output(&exit_text) {
                Ok(()) => RunStop::ScriptExited(exit_status),
                Err(run_stop) => run_stop,
            };
        }
        let code_block = &self.bytecode_program.block_items[block_index];
        let instruction_place = code_block.place_items[instruction_index];
        let code_instruction = code_block.instruction_items[instruction_index];
        let (instruction_failure, is_last) = match instruction_failure {
            InstructionFailure::FailedLast(last_failure) => (*last_failure, true),
            instruction_failure => (instruction_failure, false),
        };
        let line_number = match instruction_failure {
            _ if is_last => instruction_place.operand_lines[0],
            // A step that can't fail on its own has the lines of what it
            // reads.
            InstructionFailure::OperationFailed(OperationFailure::TimeExceeded(_)) => {
                instruction_place.find_step_line()
            }
            _ => instruction_place.instruction_line,
        };
        let file_path =
            String::from(self.find_place_file(block_index, instruction_place.inline_site));
        let thrown_error = match instruction_failure {
            InstructionFailure::RunStopped(RunStop::PhpFatal(mut fatal_report)) => {
                // From an interpreter inside this one's instruction: the
                // calls it can't place are this instruction's, and this
                // one's own frames follow.
                if fatal_report.added_level != self.nesting_level {
                    // `call_user_func` with names called a function outside
                    // the program: PHP shows both calls.
                    let user_frame = match fatal_report.frame_items.last() {
                        Some(trace_frame) if trace_frame.call_place.is_none() => {
                            self.describe_user_call(code_instruction, &self.slot_cells)
                        }
                        _ => None,
                    };
                    for trace_frame in &mut fatal_report.frame_items {
                        trace_frame
                            .call_place
                            .get_or_insert_with(|| (file_path.clone(), line_number));
                    }
                    if let Some(call_text) = user_frame {
                        if let Some(trace_frame) = fatal_report.frame_items.pop() {
                            fatal_report
                                .frame_items
                                .push(TraceFrame::create_internal(trace_frame.call_text));
                        }
                        fatal_report.frame_items.push(TraceFrame {
                            call_place: Some((file_path.clone(), line_number)),
                            call_text,
                        });
                    }
                    self.add_own_frames(&mut fatal_report, block_index, instruction_index);
                }
                return RunStop::PhpFatal(fatal_report);
            }
            InstructionFailure::RunStopped(run_stop) => return run_stop,
            InstructionFailure::CallFailed(call_failure) => {
                match self.describe_call_failure(code_instruction, call_failure) {
                    InstructionFailure::ThrownError(thrown_error) => thrown_error,
                    InstructionFailure::DescribedFailure(error_message) => {
                        return self.create_own_failure(block_index, error_message, line_number);
                    }
                    _ => unreachable!("a call's failure is described"),
                }
            }
            // `E_USER_ERROR` where no handler was asked: it ends the
            // script.
            InstructionFailure::ThrownError(thrown_error)
            | InstructionFailure::UserFatal(thrown_error) => thrown_error,
            InstructionFailure::TooFewArguments(few_arguments) => {
                // `call_user_func` with names makes the call itself: PHP
                // gives no place then.
                let is_user_call = self
                    .describe_user_call(code_instruction, &self.slot_cells)
                    .is_some();
                let call_place = (!is_user_call).then_some((file_path.as_str(), line_number));
                let error_message = few_arguments.create_message(call_place);
                let FewArguments {
                    declared_place,
                    call_frame,
                    ..
                } = *few_arguments;
                Box::new(ThrownError {
                    thrown_class: Some(ThrownClass::ArgumentCountError),
                    error_message,
                    call_frame: Some(call_frame),
                    error_place: declared_place,
                })
            }
            InstructionFailure::OperationFailed(operation_failure) => {
                let mut error_message = String::new();
                let _ = operation_failure.write_message(&mut error_message);
                match operation_failure.find_thrown_class() {
                    Some(thrown_class) => Box::new(ThrownError {
                        thrown_class: Some(thrown_class),
                        error_message,
                        call_frame: None,
                        error_place: None,
                    }),
                    None if operation_failure.is_fatal() => Box::new(ThrownError {
                        thrown_class: None,
                        error_message,
                        call_frame: None,
                        error_place: None,
                    }),
                    None => {
                        return self.create_own_failure(block_index, error_message, line_number);
                    }
                }
            }
            InstructionFailure::DescribedFailure(error_message) => {
                return self.create_own_failure(block_index, error_message, line_number);
            }
            InstructionFailure::WarnedFirst(_) | InstructionFailure::ExitCalled(_) => {
                unreachable!("taken first")
            }
            InstructionFailure::UnsetOperand(_)
            | InstructionFailure::UnsetStep
            | InstructionFailure::WarnedPart(_)
            | InstructionFailure::Noticed(_)
            | InstructionFailure::EnterFunction(_)
            | InstructionFailure::FailedLast(_) => {
                unreachable!("these are not failures that stop the script")
            }
        };
        let ThrownError {
            thrown_class,
            error_message,
            call_frame,
            error_place,
        } = *thrown_error;
        let mut fatal_report = Box::new(FatalReport {
            thrown_class,
            error_message,
            error_place: error_place.unwrap_or_else(|| (file_path.clone(), line_number)),
            frame_items: Vec::new(),
            added_level: self.nesting_level,
        });
        // A function declared again at the top level of a file is an error
        // of PHP's compiler, in the file an include reads: that include is
        // not a frame yet.
        if let CodeInstruction::DeclareFunction { function_index } = code_instruction
            && self.script_program.function_items[function_index as usize]
                .function_body
                .as_ref()
                .is_some_and(|function_body| function_body.is_top_level)
        {
            self.add_own_frames(&mut fatal_report, block_index, instruction_index);
            let is_include_frame = fatal_report.frame_items.first().is_some_and(|trace_frame| {
                ["include(", "include_once(", "require(", "require_once("]
                    .iter()
                    .any(|include_start| trace_frame.call_text.starts_with(include_start))
            });
            if is_include_frame {
                fatal_report.frame_items.remove(0);
            }
            return RunStop::PhpFatal(fatal_report);
        }
        if let Some(call_text) = call_frame {
            let call_place = Some((file_path, line_number));
            // `call_user_func` with names called it: PHP shows both calls.
            let user_frame = if call_text.starts_with("call_user_func(") {
                None
            } else {
                self.describe_user_call(code_instruction, &self.slot_cells)
            };
            match user_frame {
                None => fatal_report.frame_items.push(TraceFrame {
                    call_place,
                    call_text,
                }),
                Some(user_text) => fatal_report.frame_items.extend([
                    TraceFrame::create_internal(call_text),
                    TraceFrame {
                        call_place,
                        call_text: user_text,
                    },
                ]),
            }
        }
        self.add_own_frames(&mut fatal_report, block_index, instruction_index);
        RunStop::PhpFatal(fatal_report)
    }

    /// nphp's own message, for one of its limits.
    fn create_own_failure(
        &self,
        block_index: usize,
        error_message: String,
        line_number: u32,
    ) -> RunStop {
        let file_index = self.bytecode_program.block_items[block_index].file_index;
        RunStop::ScriptFailure(ScriptError::create_error(
            ErrorKind::RunFailure,
            error_message,
            &self.script_program.file_items[file_index].file_name,
            line_number,
        ))
    }

    /// Adds to a stack trace this interpreter's frames, from the
    /// instruction that runs out: the call whose body was copied there,
    /// then the calls and includes that run, innermost first.
    fn add_own_frames(
        &self,
        fatal_report: &mut FatalReport,
        block_index: usize,
        instruction_index: usize,
    ) {
        if fatal_report.added_level == u32::MAX {
            return;
        }
        fatal_report.added_level = self.nesting_level;
        let bytecode_program = self.bytecode_program;
        fatal_report
            .frame_items
            .extend(self.describe_inline_frame((block_index, instruction_index), &self.slot_cells));
        let (call_base, include_base) = self.trace_base;
        let mut call_index = self.call_record_items.len();
        let mut include_index = self.include_record_items.len();
        loop {
            // The later of the innermost call and include.
            let takes_include = include_index > include_base
                && self.include_record_items[include_index - 1].call_count >= call_index;
            if takes_include {
                include_index -= 1;
                let include_record = &self.include_record_items[include_index];
                let mut call_text = String::from(include_record.include_kind.find_word());
                call_text.push('(');
                let included_path =
                    &self.script_program.file_items[include_record.file_index].canonical_path;
                let _ = write_trace_value(
                    ValueView::TextBytes(included_path.as_bytes()),
                    &mut call_text,
                );
                call_text.push(')');
                fatal_report.frame_items.push(TraceFrame {
                    call_place: Some(self.find_instruction_place(
                        include_record.block_index,
                        include_record.instruction_index,
                    )),
                    call_text,
                });
                continue;
            }
            if call_index <= call_base {
                break;
            }
            call_index -= 1;
            let call_record = &self.call_record_items[call_index];
            let callee_cells = match self.call_record_items.get(call_index + 1) {
                Some(inner_record) => &inner_record.caller_cells,
                None => &self.slot_cells,
            };
            let frame_index =
                bytecode_program.block_items[call_record.read_callee_block() as usize].frame_index;
            let function_index = bytecode_program.frame_items[frame_index]
                .function_index
                .expect("a call runs a function");
            let parameter_count = bytecode_program
                .find_parameter_count(self.script_program, function_index as u32)
                as usize;
            let frame_layout = bytecode_program.frame_items[frame_index];
            let mut argument_values =
                callee_cells[..parameter_count.min(callee_cells.len())].to_vec();
            // A parameter the function took the value of away.
            for argument_value in &mut argument_values {
                if matches!(argument_value, ScriptValue::NoValue) {
                    *argument_value = ScriptValue::NullValue;
                }
            }
            // A function that keeps its call's values shows them all.
            if let Some(count_slot) = frame_layout.argument_list_slot
                && let Some(ScriptValue::IntegerNumber(argument_count)) =
                    callee_cells.get(count_slot as usize)
            {
                argument_values.truncate(*argument_count as usize);
                let extra_start = frame_layout.slot_count as usize;
                argument_values.extend(callee_cells.iter().skip(extra_start).cloned());
            }
            let call_text = create_call_frame(
                &self.script_program.function_items[function_index].function_name,
                &argument_values,
            );
            // A call made for another interpreter has no place here; one
            // made for this one (an error handler's) has the place it
            // shows.
            let shown_item = if !call_record.return_items.is_empty() {
                Some((
                    call_record.read_return_block(),
                    call_record.read_return_index() - 1,
                ))
            } else {
                call_record
                    .read_shown_place()
                    .map(|(shown_block, shown_index)| (shown_block as usize, shown_index as usize))
            };
            let call_place = shown_item.map(|(shown_block, shown_index)| {
                self.find_instruction_place(shown_block, shown_index)
            });
            // `call_user_func` with names called it: PHP shows both calls.
            let user_frame = if call_record.return_items.is_empty() {
                None
            } else {
                let call_block = &bytecode_program.block_items[call_record.read_return_block()];
                self.describe_user_call(
                    call_block.instruction_items[call_record.read_return_index() - 1],
                    &call_record.caller_cells,
                )
            };
            fatal_report.frame_items.extend(match user_frame {
                None => vec![TraceFrame {
                    call_place,
                    call_text,
                }],
                Some(user_text) => vec![
                    TraceFrame::create_internal(call_text),
                    TraceFrame {
                        call_place,
                        call_text: user_text,
                    },
                ],
            });
            // An error handler may be called from a copied body.
            fatal_report
                .frame_items
                .extend(shown_item.into_iter().flat_map(|shown_item| {
                    self.describe_inline_frame(shown_item, &call_record.caller_cells)
                }));
        }
    }

    /// The call whose body was copied to an instruction, as a stack trace
    /// shows it, then that of `call_user_func` when it made the call.
    /// `frame_cells` are the slots of the frame it runs in.
    fn describe_inline_frame(
        &self,
        (block_index, instruction_index): (usize, usize),
        frame_cells: &[ScriptValue],
    ) -> Vec<TraceFrame> {
        let code_block = &self.bytecode_program.block_items[block_index];
        let inline_site = code_block.place_items[instruction_index].inline_site;
        if inline_site == 0 {
            return Vec::new();
        }
        let inline_call = &self.bytecode_program.inline_site_items[inline_site as usize - 1];
        let parameter_values: Vec<ScriptValue> = inline_call
            .parameter_operands
            .iter()
            .map(|&parameter_operand| {
                let parameter_value = match parameter_operand {
                    ValueOperand::SlotValue(slot_index) => frame_cells[slot_index as usize].clone(),
                    _ => self
                        .read_operand_value(parameter_operand)
                        .unwrap_or(ScriptValue::NullValue),
                };
                match parameter_value {
                    ScriptValue::NoValue => ScriptValue::NullValue,
                    parameter_value => parameter_value,
                }
            })
            .collect();
        let call_place = Some((
            self.script_program.file_items[code_block.file_index]
                .canonical_path
                .clone(),
            inline_call.call_line,
        ));
        let call_text = create_call_frame(
            &self.script_program.function_items[inline_call.function_index as usize].function_name,
            &parameter_values,
        );
        let Some(user_call) = &inline_call.user_call else {
            return vec![TraceFrame {
                call_place,
                call_text,
            }];
        };
        let mut user_values = vec![create_text_value(&user_call.callback_name)];
        let mut argument_names = Vec::new();
        for (parameter_index, argument_name) in &user_call.value_items {
            user_values.push(parameter_values[*parameter_index as usize].clone());
            if !argument_name.is_empty() {
                argument_names.push(argument_name.clone());
            }
        }
        vec![
            TraceFrame::create_internal(call_text),
            TraceFrame {
                call_place,
                call_text: create_named_frame("call_user_func", &user_values, &argument_names),
            },
        ]
    }

    /// The call of `call_user_func` that `code_instruction` makes, when it
    /// gives values by name, as a stack trace shows it: such a call is one
    /// of its own, where PHP makes the others the function's it names.
    /// `caller_cells` are the slots of the frame that makes it.
    fn describe_user_call(
        &self,
        code_instruction: CodeInstruction,
        caller_cells: &[ScriptValue],
    ) -> Option<String> {
        let CodeInstruction::CallNamed {
            callee_slot,
            argument_slot,
            named_index,
            ..
        } = code_instruction
        else {
            return None;
        };
        if !matches!(
            caller_cells[callee_slot as usize],
            ScriptValue::IntegerNumber(USER_CALL_FUNCTION)
        ) {
            return None;
        }
        let named_arguments = &self.bytecode_program.named_call_items[named_index as usize];
        let first_slot = argument_slot as usize;
        let positional_count = named_arguments.positional_count as usize;
        let mut argument_names = named_arguments.argument_names.clone();
        let mut argument_values =
            caller_cells[first_slot..first_slot + positional_count + argument_names.len()].to_vec();
        // The function's name comes first, with no name of its own.
        if positional_count == 0
            && let Some(callback_index) = argument_names
                .iter()
                .position(|argument_name| argument_name == "callback")
        {
            argument_names.remove(callback_index);
            argument_values[..=callback_index].rotate_right(1);
        }
        Some(create_named_frame(
            "call_user_func",
            &argument_values,
            &argument_names,
        ))
    }

    /// The real path of an instruction's file, and its line: that of the
    /// value it reads when it has none, as a copy (`$a = $b`) hasn't.
    fn find_instruction_place(
        &self,
        block_index: usize,
        instruction_index: usize,
    ) -> (String, u32) {
        let instruction_place =
            self.bytecode_program.block_items[block_index].place_items[instruction_index];
        (
            String::from(self.find_place_file(block_index, instruction_place.inline_site)),
            instruction_place.find_step_line(),
        )
    }

    /// The failure of a call: PHP's error, or nphp's limits.
    fn describe_call_failure(
        &self,
        code_instruction: CodeInstruction,
        call_failure: CallFailure,
    ) -> InstructionFailure {
        let (CodeInstruction::StartCall { function_index }
        | CodeInstruction::CheckDeclared { function_index }
        | CodeInstruction::FinishCall { function_index, .. }) = code_instruction
        else {
            unreachable!("a call fails at its start or its end");
        };
        let script_program = self.script_program;
        let function_name = &script_program.function_items[function_index as usize].function_name;
        let declared_place = find_declared_place(script_program, function_index as usize);
        let error_message = call_failure.create_message(
            function_name,
            (0, 0),
            declared_place
                .as_ref()
                .map(|(declared_file, declared_line)| (declared_file.as_str(), *declared_line)),
        );
        describe_failure(call_failure.find_stop_kind(), error_message, None)
    }

    /// `echo` of a whole number.
    #[inline(never)]
    fn echo_number(&mut self, echo_number: i64) -> Result<(), InstructionFailure> {
        let mut integer_buffer = [0; 20];
        self.write_output(format_integer(echo_number, &mut integer_buffer))
            .map_err(InstructionFailure::RunStopped)
    }

    /// [`RunInstruction::PrintText`].
    #[inline(never)]
    fn print_text(&mut self, text_index: u32) -> Result<(), InstructionFailure> {
        let text_items = &self.bytecode_program.text_items;
        let text_bytes = match (text_index as usize).checked_sub(text_items.len()) {
            None => &text_items[text_index as usize],
            Some(constant_index) => match &self.constant_values[constant_index] {
                ScriptValue::TextString(constant_text) => constant_text.find_bytes(),
                // Never: only strings are given to it.
                _ => b"",
            },
        };
        self.write_output(text_bytes)
            .map_err(InstructionFailure::RunStopped)
    }

    fn write_output(&mut self, output_bytes: &[u8]) -> Result<(), RunStop> {
        match &mut self.output_target {
            OutputTarget::OutputSink(output_sink) => output_sink
                .write_all_bytes(output_bytes)
                .map_err(RunStop::OutputFailure),
            OutputTarget::OutputBuffer(output_buffer) => {
                output_buffer.extend_from_slice(output_bytes);
                Ok(())
            }
        }
    }

    /// Gives what code from `eval` printed so far to the interpreter that
    /// runs it: before it calls back, and when it ends.
    fn flush_to_host(&mut self) -> Result<(), RunStop> {
        if let (OutputTarget::OutputBuffer(output_buffer), Some(eval_host)) =
            (&mut self.output_target, self.eval_host.as_mut())
            && !output_buffer.is_empty()
        {
            eval_host.write_host_output(output_buffer)?;
            output_buffer.clear();
        }
        Ok(())
    }
}

/// What arrives while the script runs: the code of an `eval`, or a file
/// an include with a worked-out path names (the path, and the word).
pub(crate) enum CodeSource<'source> {
    EvalCode(&'source ScriptValue),
    IncludedFile(&'source ScriptValue, IncludeKind),
}

/// Where an `eval` is: its file, and its line.
pub(crate) struct EvalPlace<'place> {
    pub(crate) file_name: &'place str,
    pub(crate) file_path: &'place str,
    pub(crate) line_number: u32,
}

/// What the code `eval` ran leaves.
pub(crate) struct EvalOutcome {
    /// What `eval` gives.
    pub(crate) eval_value: ScriptValue,
    /// The variables it made, by name, and what it left in those the scope
    /// made by name.
    pub(crate) made_values: NamedPairs,
    /// What the variables [`EvalHost::take_named_values`] gave are now;
    /// `None` when the code took none of them.
    pub(crate) left_values: Option<NamedValues>,
    /// PHP's warnings for it (an include whose file can't be read), by
    /// level, for its place.
    pub(crate) message_items: Vec<(i64, String)>,
}

/// `eval(code_value)`, which `eval_host` runs at `eval_place`: the code
/// is read and checked now, its functions are declared, and it runs in
/// an interpreter of its own, with a copy of the scope's variables, whose
/// names `scope_names` has by slot.
pub(crate) fn run_eval_in(
    eval_host: &mut dyn EvalHost,
    shared_world: &Rc<RefCell<SharedWorld>>,
    random_seed: u64,
    code_source: CodeSource<'_>,
    eval_place: &EvalPlace<'_>,
    scope_names: &Rc<ScopeNames>,
) -> Result<EvalOutcome, InstructionFailure> {
    let variable_count = scope_names.count_names();
    let mut value_buffer = ValueBuffer::default();
    let nothing_done = |given_value| EvalOutcome {
        eval_value: given_value,
        made_values: Vec::new(),
        left_values: None,
        message_items: Vec::new(),
    };
    let notice_list = NoticeList::default();
    // The include's word and file, for a stack trace.
    let mut include_frame = None;
    let (prepared_program, value_when_none) = 'find_program: {
        match code_source {
            CodeSource::EvalCode(code_value) => {
                let code_bytes =
                    format_value(view_argument(code_value), &mut value_buffer, &notice_list);
                // PHP gives `false` for no code at all.
                if code_bytes.is_empty() {
                    return Ok(nothing_done(ScriptValue::BooleanValue(false)));
                }
                let eval_spot = EvalSpot {
                    file_name: eval_place.file_name,
                    file_path: eval_place.file_path,
                    line_number: eval_place.line_number,
                    scope_names,
                };
                // The same text at the same place was read before.
                let kept_program = shared_world
                    .borrow_mut()
                    .eval_code
                    .find_code(code_bytes, eval_spot);
                if let Some(kept_program) = kept_program {
                    break 'find_program (kept_program, ScriptValue::NullValue);
                }
                let (code_names, name_length) = name_eval_code(eval_place);
                let (code_name, code_path) = code_names.split_at(name_length);
                let direct_program = read_direct_program(
                    code_bytes,
                    true,
                    code_name,
                    (code_path, code_path),
                    scope_names,
                );
                let prepared_program = match direct_program {
                    Some((eval_program, bytecode_program)) => {
                        prepare_bytecode(eval_program, bytecode_program)
                    }
                    None => prepare_program(
                        read_eval_code(code_bytes, code_name, code_path, scope_names).map_err(
                            |script_error| stop_at_reading(script_error, code_path.into()),
                        )?,
                    ),
                };
                if !shared_world
                    .borrow_mut()
                    .eval_code
                    .has_room(code_bytes.len())
                {
                    break 'find_program (Rc::new(prepared_program), ScriptValue::NullValue);
                }
                let prepared_program = shared_world.borrow_mut().eval_code.keep_code(
                    code_bytes,
                    eval_spot,
                    prepared_program,
                );
                (prepared_program, ScriptValue::NullValue)
            }
            CodeSource::IncludedFile(path_value, include_kind) => {
                let include_word = include_kind.find_word();
                let path_bytes =
                    format_value(view_argument(path_value), &mut value_buffer, &notice_list);
                if path_bytes.is_empty() {
                    return Err(describe_failure(
                        Some(Some(ThrownClass::ValueError)),
                        String::from("Path must not be empty"),
                        None,
                    ));
                }
                // PHP opens the path up to its first 0 byte, and finds nothing.
                if let Some(zero_offset) = path_bytes.iter().position(|&path_byte| path_byte == 0) {
                    let shown_name =
                        String::from_utf8_lossy(&path_bytes[..zero_offset]).into_owned();
                    return fail_include(include_kind, (&shown_name, &shown_name), None);
                }
                let include_name = copy_path_text(path_bytes);
                let include_path = resolve_include_path(eval_place.file_path, &include_name);
                // PHP opens a file by its real path, once it knows it.
                let (real_path, was_included, is_path_known, mut opened_file) = {
                    let shared_world = &mut *shared_world.borrow_mut();
                    let (real_path, opened_file) =
                        shared_world.path_store.find_real_path(&include_path);
                    match real_path {
                        Some(real_path) => {
                            let was_included =
                                shared_world.included_store.mark_included(&real_path);
                            (real_path, was_included, true, opened_file)
                        }
                        // Only a file that is there is included; one the
                        // program carries may be nowhere else.
                        None => {
                            let was_included =
                                shared_world.included_store.is_included(&include_path);
                            (
                                include_path.as_str().into(),
                                was_included,
                                false,
                                opened_file,
                            )
                        }
                    }
                };
                if include_kind.is_once() && was_included {
                    return Ok(nothing_done(ScriptValue::BooleanValue(true)));
                }
                let file_name = name_include_file(eval_place.file_name, &include_name);
                let included_place = IncludedPlace {
                    file_path: &include_path,
                    file_name: &file_name,
                    real_path: &real_path,
                    scope_names,
                };
                // A file included before may be again: its code is kept.
                let kept_program = match was_included {
                    true => shared_world
                        .borrow_mut()
                        .included_code
                        .find_code(included_place),
                    false => None,
                };
                if let Some(kept_program) = kept_program {
                    include_frame = Some((include_word, Rc::clone(&real_path)));
                    break 'find_program (kept_program, ScriptValue::IntegerNumber(1));
                }
                let is_kept = was_included
                    && shared_world
                        .borrow_mut()
                        .included_code
                        .has_place(&include_path);
                let checked_file = match is_kept {
                    true => FileCheck::read_file(&include_path, read_file_second(), || {
                        opened_file
                            .take()
                            .or_else(|| OpenedFile::open_file(&include_path).ok())
                    }),
                    false => None,
                };
                let (file_check, read_result) = match checked_file {
                    Some((file_check, source_bytes)) => (Some(file_check), Ok(source_bytes)),
                    None => (
                        None,
                        match opened_file {
                            Some(opened_file) => opened_file.read_bytes(),
                            None => read_file_bytes(&include_path),
                        },
                    ),
                };
                let source_bytes = match read_result {
                    Ok(source_bytes) => source_bytes,
                    Err(error_reason) => match find_open_failure(&error_reason) {
                        Some(php_reason) => {
                            let opened_name = match error_reason.as_str() {
                                "no such file" | "the path is too long" if !is_path_known => {
                                    include_name.clone()
                                }
                                _ => String::from(&*real_path),
                            };
                            return fail_include(
                                include_kind,
                                (&opened_name, &include_name),
                                Some(php_reason),
                            );
                        }
                        None => {
                            return Err(stop_with_error(ScriptError::create_error(
                                ErrorKind::FileProblem,
                                format!("{include_word}(\"{include_name}\"): {error_reason}"),
                                eval_place.file_name,
                                eval_place.line_number,
                            )));
                        }
                    },
                };
                let direct_program = read_direct_program(
                    &source_bytes,
                    false,
                    &file_name,
                    (&include_path, &real_path),
                    scope_names,
                );
                let mut included_program = match direct_program {
                    Some((included_program, bytecode_program)) => {
                        prepare_bytecode(included_program, bytecode_program)
                    }
                    None => prepare_program(
                        read_included_code(
                            &source_bytes,
                            &file_name,
                            (&include_path, &real_path),
                            scope_names,
                        )
                        .map_err(|script_error| {
                            stop_at_reading(script_error, String::from(&*real_path))
                        })?,
                    ),
                };
                if file_check.is_some() {
                    included_program.free_spare_room();
                }
                let included_program = Rc::new(included_program);
                if let Some(file_check) = file_check {
                    shared_world.borrow_mut().included_code.keep_code(
                        included_place,
                        (file_check, source_bytes.len()),
                        &included_program,
                    );
                }
                include_frame = Some((include_word, Rc::clone(&real_path)));
                (included_program, ScriptValue::IntegerNumber(1))
            }
        }
    };
    declare_eval_functions(eval_host, shared_world, &prepared_program)?;
    // The code gets only the scope's variables it can reach: all of them
    // when it finds variables by name.
    enter_nesting(shared_world)?;
    let shared_slot_items = prepared_program.script_program.shared_slot_items.as_deref();
    let mut slot_cells = create_first_cells(&prepared_program);
    if prepared_program.bytecode_program.reaches_globals {
        shared_world.borrow_mut().reaches_globals = true;
    }
    let mut given_slots = Vec::new();
    let named_values = take_scope_values(
        eval_host,
        &prepared_program.script_program,
        &mut slot_cells,
        &mut given_slots,
    )?;
    let is_script_scope = eval_host.is_script_running();
    let mut random_source = RandomSource::create_from_seed(random_seed);
    // The interpreter ends with its block, where it is: a `drop` of it
    // would copy all of it first. What it leaves is read where it is too:
    // a list just written and then moved makes the processor wait for the
    // write, longer than such short code runs.
    let (eval_value, left_values, made_values) = {
        let mut nested_interpreter = create_interpreter(
            &prepared_program,
            &mut random_source,
            OutputTarget::OutputBuffer(Vec::new()),
            Some(&mut *eval_host),
            Rc::clone(shared_world),
            slot_cells,
            is_script_scope,
        );
        if !given_slots.is_empty() {
            nested_interpreter.given_slot_items = given_slots;
        }
        nested_interpreter.arrived_program = Some(&prepared_program);
        if let Some(variable_map) = named_values
            && !variable_map.is_empty()
        {
            nested_interpreter.named_scope_items.push(NamedScope {
                call_depth: 0,
                variable_map,
            });
        }
        let run_result = nested_interpreter.run_block(0);
        let flush_result = nested_interpreter.flush_to_host();
        shared_world.borrow_mut().nesting_depth -= 1;
        let eval_host = nested_interpreter.eval_host.take();
        // A run that failed in a function the code called: the code's own
        // variables are those its first call set aside.
        let left_cells = match nested_interpreter.call_record_items.first_mut() {
            Some(first_record) => &mut first_record.caller_cells,
            None => &mut nested_interpreter.slot_cells,
        };
        // After a failure too: the stack trace shows a call's values.
        let give_result = eval_host.map_or(Ok(()), |eval_host| {
            eval_host.give_scope_slots(shared_slot_items, &mut left_cells[..variable_count])
        });
        run_result.map_err(|run_stop| match run_stop {
            // The `eval` (or include) is a frame of the stack trace.
            RunStop::PhpFatal(mut fatal_report) => {
                if fatal_report.added_level != u32::MAX {
                    fatal_report.frame_items.push(TraceFrame {
                        call_place: Some((
                            String::from(eval_place.file_path),
                            eval_place.line_number,
                        )),
                        call_text: describe_eval_frame(include_frame),
                    });
                }
                InstructionFailure::RunStopped(RunStop::PhpFatal(fatal_report))
            }
            run_stop => InstructionFailure::RunStopped(run_stop),
        })?;
        flush_result.map_err(InstructionFailure::RunStopped)?;
        give_result?;
        // The variables the code made, by name.
        let left_scope = nested_interpreter
            .named_scope_items
            .pop()
            .filter(|named_scope| named_scope.call_depth == 0)
            .map(|named_scope| named_scope.variable_map)
            .unwrap_or_default();
        let (left_values, made_values) = split_left_values(
            &prepared_program.script_program,
            left_cells,
            left_scope,
            &nested_interpreter.given_slot_items,
        );
        release_values(left_cells);
        let eval_value = match nested_interpreter.file_return_value.take() {
            Some(return_value) => return_value,
            None => value_when_none,
        };
        (eval_value, left_values, made_values)
    };
    if prepared_program
        .script_program
        .function_items
        .iter()
        .any(|script_function| script_function.function_body.is_some())
    {
        free_declared_steps(shared_world, prepared_program);
    }
    Ok(EvalOutcome {
        eval_value,
        made_values,
        left_values,
        message_items: Vec::new(),
    })
}

/// Takes the values of the scope that runs code that arrives, for that
/// code's variables: those in the scope's slots, then those it made by
/// name, all of them (given back) when the code finds variables by name,
/// or else those it names itself. These are slots of the code's, which
/// start with their values: which ones goes in `given_slots`.
fn take_scope_values(
    eval_host: &mut dyn EvalHost,
    script_program: &ScriptProgram,
    slot_cells: &mut [ScriptValue],
    given_slots: &mut Vec<usize>,
) -> Result<Option<NamedValues>, InstructionFailure> {
    let shared_slot_items = script_program.shared_slot_items.as_deref();
    let variable_names = &script_program.variable_names;
    eval_host.take_scope_slots(
        shared_slot_items,
        &mut slot_cells[..variable_names.count_shared()],
    )?;
    if shared_slot_items.is_some() && !variable_names.has_own_names() {
        return Ok(None);
    }
    let mut named_values = match shared_slot_items {
        None => Some(eval_host.take_named_values()?),
        Some(_) => None,
    };
    for (slot_index, variable_name) in variable_names.list_own_names() {
        let given_value = match &mut named_values {
            Some(named_values) => named_values.remove(variable_name.as_bytes()),
            None => eval_host.take_named_value(variable_name.as_bytes())?,
        };
        if let Some(given_value) = given_value {
            slot_cells[slot_index] = given_value;
            given_slots.push(slot_index);
        }
    }
    Ok(named_values)
}

/// What code that arrived leaves in variables that are no slot of the
/// scope that runs it: those of `left_scope`, when it took all the scope
/// had, and those it made, by name.
fn split_left_values(
    script_program: &ScriptProgram,
    left_cells: &mut [ScriptValue],
    left_scope: NamedValues,
    given_slots: &[usize],
) -> (Option<NamedValues>, NamedPairs) {
    if script_program.shared_slot_items.is_some()
        && !script_program.variable_names.has_own_names()
        && left_scope.is_empty()
    {
        return (None, NamedPairs::new());
    }
    let mut made_values = NamedPairs::new();
    let left_values = if script_program.shared_slot_items.is_none() {
        Some(left_scope)
    } else {
        made_values.extend(left_scope);
        None
    };
    for (slot_index, variable_name) in script_program.variable_names.list_own_names() {
        let left_value = core::mem::replace(&mut left_cells[slot_index], ScriptValue::NoValue);
        if !matches!(left_value, ScriptValue::NoValue)
            || given_slots.binary_search(&slot_index).is_ok()
        {
            made_values.push((variable_name.as_bytes().into(), left_value));
        }
    }
    (left_values, made_values)
}

/// The name of code from `eval` at `eval_place` (its file's name, the
/// line and PHP's ending), then its path (the same with the file's path),
/// in one text, with the length of the name: one text, and the line
/// written once, for each `eval` of new code.
fn name_eval_code(eval_place: &EvalPlace<'_>) -> (String, usize) {
    const CODE_ENDING: &str = ") : eval()'d code";
    let mut integer_buffer = [0; 20];
    let line_digits = format_integer(i64::from(eval_place.line_number), &mut integer_buffer);
    let ending_length = 1 + line_digits.len() + CODE_ENDING.len();
    let mut code_names = String::with_capacity(
        eval_place.file_name.len() + eval_place.file_path.len() + 2 * ending_length,
    );
    for file_text in [eval_place.file_name, eval_place.file_path] {
        code_names.push_str(file_text);
        code_names.push('(');
        code_names.extend(line_digits.iter().map(|&digit_byte| char::from(digit_byte)));
        code_names.push_str(CODE_ENDING);
    }
    (code_names, eval_place.file_name.len() + ending_length)
}

/// The frame of an `eval` in a stack trace, or of an include: its word
/// and the file's real path.
fn describe_eval_frame(include_frame: Option<(&str, Rc<str>)>) -> String {
    let Some((include_word, real_path)) = include_frame else {
        return String::from("eval()");
    };
    let mut frame_text = String::from(include_word);
    frame_text.push('(');
    let _ = write_trace_value(ValueView::TextBytes(real_path.as_bytes()), &mut frame_text);
    frame_text.push(')');
    frame_text
}

/// Calls a function code from `eval` declared (by its name in lower
/// case), for `eval_host`: it runs in an interpreter of its own.
pub(crate) fn call_eval_function(
    eval_host: &mut dyn EvalHost,
    shared_world: &Rc<RefCell<SharedWorld>>,
    random_seed: u64,
    lower_name: &[u8],
    argument_values: Vec<ScriptValue>,
) -> Result<ScriptValue, InstructionFailure> {
    let (prepared_program, function_index) = shared_world
        .borrow()
        .eval_function_map
        .get(lower_name)
        .map(|eval_function| {
            (
                Rc::clone(&eval_function.prepared_program),
                eval_function.function_index,
            )
        })
        .expect("the function was found");
    enter_nesting(shared_world)?;
    let mut random_source = RandomSource::create_from_seed(random_seed);
    let mut nested_interpreter = create_interpreter(
        &prepared_program,
        &mut random_source,
        OutputTarget::OutputBuffer(Vec::new()),
        Some(eval_host),
        Rc::clone(shared_world),
        create_first_cells(&prepared_program),
        false,
    );
    nested_interpreter.arrived_program = Some(&prepared_program);
    // Its declaration ran, which may not be at the top level.
    nested_interpreter.function_switch_items[function_index as usize] = true;
    let call_result = nested_interpreter.call_function_now(function_index, argument_values);
    let flush_result = nested_interpreter.flush_to_host();
    shared_world.borrow_mut().nesting_depth -= 1;
    flush_result.map_err(InstructionFailure::RunStopped)?;
    call_result
}

/// A path's text; U+FFFD for bytes that aren't UTF-8.
pub(crate) fn copy_path_text(path_bytes: &[u8]) -> String {
    match core::str::from_utf8(path_bytes) {
        Ok(path_text) => path_text.into(),
        Err(_) => String::from_utf8_lossy(path_bytes).into_owned(),
    }
}

/// Stops the script with an error that has its place.
fn stop_with_error(script_error: ScriptError) -> InstructionFailure {
    InstructionFailure::RunStopped(RunStop::ScriptFailure(script_error))
}

/// Stops the script with what reading code found: a fatal error of PHP's
/// compiler in PHP's words, at `code_path`, with no frame for the `eval`
/// or the include; anything else in nphp's.
fn stop_at_reading(script_error: ScriptError, code_path: String) -> InstructionFailure {
    if script_error.error_kind != ErrorKind::DeclarationMistake {
        return stop_with_error(script_error);
    }
    let mut fatal_report = Box::new(FatalReport::create_static(
        script_error.error_message,
        (code_path, script_error.line_number),
    ));
    fatal_report.added_level = NO_FRAME_LEVEL;
    InstructionFailure::RunStopped(RunStop::PhpFatal(fatal_report))
}

/// Makes the functions code from `eval` declares exist, for the whole
/// script: a name that exists already (in the script, in code from
/// `eval`, or among PHP's own) stops it.
fn declare_eval_functions(
    eval_host: &mut dyn EvalHost,
    shared_world: &RefCell<SharedWorld>,
    prepared_program: &Rc<PreparedProgram>,
) -> Result<(), InstructionFailure> {
    let eval_program = &prepared_program.script_program;
    for &(function_index, line_number) in &eval_program.file_items[0].declared_function_items {
        let function_name = &eval_program.function_items[function_index].function_name;
        let lower_name = function_name.to_ascii_lowercase();
        if let Some(earlier_place) = find_taken_name(eval_host, shared_world, &lower_name) {
            let error_message = describe_taken_name(function_name, earlier_place);
            // An error of PHP's compiler: no frame for this code.
            let mut fatal_report = Box::new(FatalReport::create_static(
                error_message,
                (
                    eval_program.file_items[0].canonical_path.clone(),
                    line_number,
                ),
            ));
            fatal_report.added_level = NO_FRAME_LEVEL;
            return Err(InstructionFailure::RunStopped(RunStop::PhpFatal(
                fatal_report,
            )));
        }
        let function_map = &mut shared_world.borrow_mut().eval_function_map;
        let declared_order = function_map.len() as u32;
        function_map.insert(
            lower_name.into_bytes().into_boxed_slice(),
            EvalFunction {
                prepared_program: Rc::clone(prepared_program),
                function_index: function_index as u32,
                declared_order,
            },
        );
    }
    Ok(())
}

/// Where the function that has `lower_name` already is declared: one of
/// code from `eval`, or of `eval_host`'s programs (`None` inside for one
/// of PHP's own); `None` when nothing has the name.
fn find_taken_name(
    eval_host: &mut dyn EvalHost,
    shared_world: &RefCell<SharedWorld>,
    lower_name: &str,
) -> Option<Option<(String, u32)>> {
    let earlier_place = shared_world.borrow().find_eval_place(lower_name.as_bytes());
    if earlier_place.is_some() {
        return Some(earlier_place);
    }
    if is_php_function(lower_name) {
        return Some(None);
    }
    eval_host
        .find_host_function(lower_name.as_bytes())
        .then(|| eval_host.find_host_place(lower_name.as_bytes()))
}

/// PHP's words for a declaration of `function_name`, whose name is
/// taken, with the place of the first one, when it has one.
fn describe_taken_name(function_name: &str, earlier_place: Option<(String, u32)>) -> String {
    CallFailure::FunctionRedeclared.create_message(
        function_name,
        (0, 0),
        earlier_place
            .as_ref()
            .map(|(earlier_path, earlier_line)| (earlier_path.as_str(), *earlier_line)),
    )
}

/// Frees what the functions a program declared don't need, once it ran:
/// they keep it until the script ends. Nothing is freed when more than
/// they keep it (its text or its file may run again).
#[cold]
#[inline(never)]
fn free_declared_steps(
    shared_world: &RefCell<SharedWorld>,
    mut prepared_program: Rc<PreparedProgram>,
) {
    let function_map = &mut shared_world.borrow_mut().eval_function_map;
    let script_program = Rc::clone(&prepared_program.script_program);
    let declared_items: Vec<(Box<[u8]>, u32, u32)> = script_program
        .function_items
        .iter()
        .filter(|script_function| script_function.function_body.is_some())
        .filter_map(|script_function| {
            let lower_name = script_function
                .function_name
                .to_ascii_lowercase()
                .into_bytes()
                .into_boxed_slice();
            // Not one other code declared, where this declaration of the
            // name didn't run.
            let declaring_program = &function_map.get(&lower_name)?.prepared_program;
            if !Rc::ptr_eq(declaring_program, &prepared_program) {
                return None;
            }
            // They let go of it, so that it can be changed.
            let eval_function = function_map.remove(&lower_name)?;
            Some((
                lower_name,
                eval_function.function_index,
                eval_function.declared_order,
            ))
        })
        .collect();
    if let Some(prepared_program) = Rc::get_mut(&mut prepared_program) {
        prepared_program.free_file_steps();
    }
    for (lower_name, function_index, declared_order) in declared_items {
        function_map.insert(
            lower_name,
            EvalFunction {
                prepared_program: Rc::clone(&prepared_program),
                function_index,
                declared_order,
            },
        );
    }
}

impl EvalHost for ScriptInterpreter<'_> {
    fn write_host_output(&mut self, output_bytes: &[u8]) -> Result<(), RunStop> {
        self.write_output(output_bytes)
    }

    fn take_scope_slots(
        &mut self,
        shared_slots: Option<&[u32]>,
        slot_cells: &mut [ScriptValue],
    ) -> Result<(), InstructionFailure> {
        // The frame has no values of theirs meanwhile: only the code can
        // reach them.
        match shared_slots {
            None => self.slot_cells[..slot_cells.len()].swap_with_slice(slot_cells),
            Some(shared_slots) => {
                for &slot_index in shared_slots {
                    core::mem::swap(
                        &mut self.slot_cells[slot_index as usize],
                        &mut slot_cells[slot_index as usize],
                    );
                }
            }
        }
        Ok(())
    }

    fn give_scope_slots(
        &mut self,
        shared_slots: Option<&[u32]>,
        slot_cells: &mut [ScriptValue],
    ) -> Result<(), InstructionFailure> {
        self.take_scope_slots(shared_slots, slot_cells)
    }

    fn take_named_values(&mut self) -> Result<NamedValues, InstructionFailure> {
        Ok(self
            .find_named_scope()
            .map(|named_scope| core::mem::take(&mut named_scope.variable_map))
            .unwrap_or_default())
    }

    fn take_named_value(
        &mut self,
        variable_name: &[u8],
    ) -> Result<Option<ScriptValue>, InstructionFailure> {
        Ok(self
            .find_named_scope()
            .and_then(|named_scope| named_scope.variable_map.remove(variable_name)))
    }

    fn is_script_running(&self) -> bool {
        self.is_script_scope && self.call_depth == 0
    }

    fn give_script_names(
        &mut self,
        left_values: Option<NamedValues>,
        made_values: NamedPairs,
    ) -> Result<(), InstructionFailure> {
        if let Some(left_values) = left_values {
            self.give_named_values(left_values);
        }
        for (variable_name, made_value) in made_values {
            self.write_named_value(&variable_name, 0, made_value)?;
        }
        Ok(())
    }

    fn read_global_value(
        &mut self,
        variable_name: &[u8],
        is_taken: bool,
    ) -> Result<Option<ScriptValue>, InstructionFailure> {
        match self.find_global_place(variable_name) {
            GlobalPlace::FoundCell(global_cell) => Ok(copy_or_take(global_cell, is_taken)),
            GlobalPlace::MissingName => Ok(None),
            GlobalPlace::HostScope => match &mut self.eval_host {
                Some(eval_host) => eval_host.read_global_value(variable_name, is_taken),
                None => Ok(None),
            },
        }
    }

    fn write_global_value(
        &mut self,
        variable_name: &[u8],
        new_value: ScriptValue,
    ) -> Result<(), InstructionFailure> {
        let is_unset = matches!(new_value, ScriptValue::NoValue);
        check_special_name(variable_name, !is_unset).map_err(describe_name_failure)?;
        match self.find_global_place(variable_name) {
            GlobalPlace::FoundCell(global_cell) => {
                *global_cell = new_value;
                return Ok(());
            }
            GlobalPlace::HostScope => {
                return match &mut self.eval_host {
                    Some(eval_host) => eval_host.write_global_value(variable_name, new_value),
                    None => Ok(()),
                };
            }
            GlobalPlace::MissingName if is_unset => return Ok(()),
            GlobalPlace::MissingName => {}
        }
        // The script's scope is the outermost.
        if self
            .named_scope_items
            .first()
            .is_none_or(|named_scope| named_scope.call_depth != 0)
        {
            self.named_scope_items.insert(
                0,
                NamedScope {
                    call_depth: 0,
                    variable_map: NamedValues::default(),
                },
            );
        }
        let variable_map = &mut self.named_scope_items[0].variable_map;
        if variable_map.count_items() >= MAX_NAMED_VARIABLES {
            return Err(describe_name_failure(NameFailure::TooManyNames));
        }
        variable_map.insert(variable_name.into(), new_value);
        self.change_named_shape();
        Ok(())
    }

    fn list_global_values(&mut self) -> Result<NamedPairs, InstructionFailure> {
        if self.is_script_scope && self.script_program.shared_slot_items.is_none() {
            let script_program = self.script_program;
            let script_cells = match self.call_record_items.first() {
                Some(call_record) => &call_record.caller_cells,
                None => &self.slot_cells,
            };
            let named_scope = self
                .named_scope_items
                .first()
                .filter(|named_scope| named_scope.call_depth == 0);
            return Ok(Self::list_frame_values(
                &script_program.variable_names,
                script_cells,
                named_scope,
            ));
        }
        // The code took only some of the script's variables: its scope has
        // them all for a moment.
        let is_script_scope = self.is_script_scope;
        if is_script_scope {
            self.lend_script_scope()?;
        }
        let list_result = match &mut self.eval_host {
            Some(eval_host) => eval_host.list_global_values(),
            None => Ok(Vec::new()),
        };
        if is_script_scope {
            self.take_script_scope()?;
        }
        list_result
    }

    fn list_host_functions(&mut self, add_name: &mut dyn FnMut(&[u8])) {
        if let Some(eval_host) = &mut self.eval_host {
            // The functions of code that arrives are in the shared list.
            return eval_host.list_host_functions(add_name);
        }
        for function_index in self.script_program.list_declared_order() {
            if self.function_switch_items[function_index] {
                let function_name =
                    &self.script_program.function_items[function_index].function_name;
                add_name(function_name.to_ascii_lowercase().as_bytes());
            }
        }
    }

    fn find_host_function(&mut self, lower_name: &[u8]) -> bool {
        let function_name_map = self.function_name_map.get_or_insert_with(|| {
            Box::new(create_function_name_map(
                self.script_program,
                &self.function_switch_items,
            ))
        });
        find_switched_function(function_name_map, &self.function_switch_items, lower_name)
            .is_some_and(|function_number| function_number >= 0)
            || self.find_outside_function(lower_name).is_some()
    }

    fn find_host_parameter(&mut self, lower_name: &[u8], parameter_name: &[u8]) -> Option<usize> {
        let function_name_map = self.function_name_map.get_or_insert_with(|| {
            Box::new(create_function_name_map(
                self.script_program,
                &self.function_switch_items,
            ))
        });
        match find_switched_function(function_name_map, &self.function_switch_items, lower_name) {
            Some(function_number) if function_number >= 0 => self.script_program.function_items
                [function_number as usize]
                .function_body
                .as_ref()?
                .find_parameter(parameter_name),
            _ => self.find_outside_parameter(lower_name, parameter_name),
        }
    }

    fn find_host_place(&mut self, lower_name: &[u8]) -> Option<(String, u32)> {
        let function_name_map = self.function_name_map.get_or_insert_with(|| {
            Box::new(create_function_name_map(
                self.script_program,
                &self.function_switch_items,
            ))
        });
        match find_switched_function(function_name_map, &self.function_switch_items, lower_name) {
            Some(function_number) if function_number >= 0 => {
                find_declared_place(self.script_program, function_number as usize)
            }
            _ => self.eval_host.as_mut()?.find_host_place(lower_name),
        }
    }

    fn call_host_function(
        &mut self,
        lower_name: &[u8],
        argument_values: Vec<ScriptValue>,
    ) -> Result<ScriptValue, InstructionFailure> {
        let function_name_map = self.function_name_map.get_or_insert_with(|| {
            Box::new(create_function_name_map(
                self.script_program,
                &self.function_switch_items,
            ))
        });
        match find_switched_function(function_name_map, &self.function_switch_items, lower_name) {
            Some(function_number) if function_number >= 0 => {
                self.call_function_now(function_number as u32, argument_values)
            }
            _ => self.call_outside_function(lower_name, argument_values),
        }
    }
}

/// One more interpreter runs inside the others; too many stop the
/// script.
#[inline(always)]
fn enter_nesting(shared_world: &RefCell<SharedWorld>) -> Result<(), InstructionFailure> {
    let mut shared_world = shared_world.borrow_mut();
    if shared_world.nesting_depth >= MAX_EVAL_DEPTH {
        return Err(InstructionFailure::DescribedFailure(format!(
            "eval and include, with calls between their code and the script, nest more than {MAX_EVAL_DEPTH} deep"
        )));
    }
    shared_world.nesting_depth += 1;
    Ok(())
}

/// The `include_path` setting nphp has: PHP's on Debian and Ubuntu.
const INCLUDE_PATH_TEXT: &str = ".:/usr/share/php";

/// PHP's words for why a file can't be opened, from nphp's
/// ([`read_file_bytes`]); `None` for nphp's own limits.
fn find_open_failure(error_reason: &str) -> Option<&'static str> {
    match error_reason {
        "no such file" => Some("No such file or directory"),
        "permission denied" => Some("Permission denied"),
        // What PHP says when it reads a folder or a device.
        "it is a folder" | "it is not a file" => Some("Inappropriate ioctl for device"),
        "the path is too long" => Some("Invalid argument"),
        "it can't be read" => Some("Input/output error"),
        _ => None,
    }
}

/// An include whose file can't be opened (`open_reason` is why, `None`
/// for a path with a 0 byte): PHP's warnings and `false`, or for
/// `require`, its error. The first warning names the path opened (a
/// file that is there by its real path), the others the include's.
fn fail_include(
    include_kind: IncludeKind,
    (opened_name, include_name): (&str, &str),
    open_reason: Option<&str>,
) -> Result<EvalOutcome, InstructionFailure> {
    let include_word = include_kind.find_word();
    let mut message_items = Vec::new();
    if let Some(open_reason) = open_reason {
        message_items.push((
            E_WARNING,
            format!("{include_word}({opened_name}): Failed to open stream: {open_reason}"),
        ));
    }
    if include_kind.is_required() {
        // PHP's error comes after the warnings, at the same place.
        let thrown_error = InstructionFailure::ThrownError(Box::new(ThrownError {
            thrown_class: Some(ThrownClass::Error),
            error_message: format!(
                "Failed opening required '{include_name}' (include_path='{INCLUDE_PATH_TEXT}')"
            ),
            call_frame: None,
            error_place: None,
        }));
        return Err(InstructionFailure::WarnedFirst(Box::new((
            message_items,
            thrown_error,
        ))));
    }
    message_items.push((
        E_WARNING,
        format!(
            "{include_word}(): Failed opening '{include_name}' for inclusion (include_path='{INCLUDE_PATH_TEXT}')"
        ),
    ));
    Ok(EvalOutcome {
        eval_value: ScriptValue::BooleanValue(false),
        made_values: Vec::new(),
        left_values: None,
        message_items,
    })
}

/// Where the first file that declares a function declares it: its
/// real path and line.
fn find_declared_place(
    script_program: &ScriptProgram,
    function_index: usize,
) -> Option<(String, u32)> {
    let (file_index, declared_line) = script_program.find_declared_spot(function_index)?;
    let declaring_file = &script_program.file_items[file_index];
    Some((declaring_file.canonical_path.clone(), declared_line))
}

/// The parameter of a function code from `eval` declared, by the
/// function's name in lower case and its own.
pub(crate) fn find_eval_parameter(
    shared_world: &RefCell<SharedWorld>,
    lower_name: &[u8],
    parameter_name: &[u8],
) -> Option<usize> {
    let shared_world = shared_world.borrow();
    let eval_function = shared_world.eval_function_map.get(lower_name)?;
    eval_function.prepared_program.script_program.function_items
        [eval_function.function_index as usize]
        .function_body
        .as_ref()?
        .find_parameter(parameter_name)
}

/// Where a parameter of a function is declared.
pub(crate) fn find_parameter_place(
    script_program: &ScriptProgram,
    function_index: usize,
    parameter_index: usize,
) -> Option<(String, u32)> {
    let (declared_path, _) = find_declared_place(script_program, function_index)?;
    let function_body = script_program.function_items[function_index]
        .function_body
        .as_ref()?;
    let function_parameter = function_body.parameter_items.get(parameter_index)?;
    Some((declared_path, function_parameter.line_number))
}

/// A string value of these bytes.
fn create_text_value(text_bytes: &[u8]) -> ScriptValue {
    TextValue::create_joined(text_bytes, b"")
        .map_or(ScriptValue::NullValue, ScriptValue::TextString)
}

/// The value a view shows (of one of PHP's constants).
fn create_view_value(value_view: ValueView<'_>) -> ScriptValue {
    match value_view {
        ValueView::NullValue => ScriptValue::NullValue,
        ValueView::BooleanValue(boolean_value) => ScriptValue::BooleanValue(boolean_value),
        ValueView::IntegerNumber(integer_value) => ScriptValue::IntegerNumber(integer_value),
        ValueView::FloatNumber(float_value) => ScriptValue::FloatNumber(float_value),
        ValueView::TextBytes(text_bytes) => create_text_value(text_bytes),
        ValueView::ArrayItems(array_view) => ScriptValue::ArrayItems(array_view.share_array()),
    }
}

/// `target = <all parts>` ([`RunInstruction::JoinParts`]) when no part
/// has a message: `false`, with nothing done, for others and past a memory
/// limit. Most strings are short: their parts are put one after the other
/// in a buffer, then written over the string the target holds.
#[inline(never)]
fn join_known_parts(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    target_slot: u32,
    part_items: &[PartOperand],
) -> bool {
    // Three parts or more are seldom as short as one packed.
    if part_items.len() <= 2
        && let Some(packed_text) = pack_known_parts(slot_cells, constant_values, part_items)
    {
        return slot_cells
            .get_mut(target_slot as usize)
            .is_some_and(|target_value| write_packed_text(target_value, packed_text));
    }
    let mut gathered_text = GatheredText::default();
    for part_operand in part_items {
        let part_value = match part_operand.find_slot() {
            Some(slot_index) => slot_cells.get(slot_index as usize),
            None => constant_values.get(part_operand.find_constant_index()),
        };
        let is_gathered = match part_value {
            Some(ScriptValue::TextString(text_value)) => gathered_text.push_text(text_value),
            Some(&ScriptValue::IntegerNumber(whole_number)) => {
                gathered_text.push_number(whole_number)
            }
            Some(&ScriptValue::FloatNumber(float_number)) => gathered_text.push_float(float_number),
            Some(ScriptValue::BooleanValue(false) | ScriptValue::NullValue) => true,
            Some(ScriptValue::BooleanValue(true)) => gathered_text.push_number(1),
            _ => false,
        };
        if !is_gathered {
            return join_other_parts(slot_cells, constant_values, target_slot, part_items);
        }
    }
    slot_cells
        .get_mut(target_slot as usize)
        .is_some_and(|target_value| write_gathered_text(target_value, &gathered_text))
}

/// All parts as one [`PackedText`]; `None` for a longer string and for
/// parts that are no strings and no small numbers.
#[inline(always)]
fn pack_known_parts(
    slot_cells: &[ScriptValue],
    constant_values: &[ScriptValue],
    part_items: &[PartOperand],
) -> Option<PackedText> {
    let mut packed_text = PackedText::default();
    for part_operand in part_items {
        let part_value = match part_operand.find_slot() {
            Some(slot_index) => slot_cells.get(slot_index as usize),
            None => constant_values.get(part_operand.find_constant_index()),
        };
        let is_packed = match part_value {
            Some(ScriptValue::TextString(text_value)) => packed_text.push_text(text_value),
            Some(&ScriptValue::IntegerNumber(whole_number)) => {
                packed_text.push_number(whole_number)
            }
            _ => false,
        };
        if !is_packed {
            return None;
        }
    }
    Some(packed_text)
}

/// Whether `$compared` is the very string these parts are when joined,
/// with no string made; `None` where [`pack_known_parts`] gives none, and
/// for a value that is no string.
#[inline(never)]
fn compare_joined_parts(
    slot_cells: &[ScriptValue],
    constant_values: &[ScriptValue],
    part_items: &[PartOperand],
    compared_slot: u16,
) -> Option<bool> {
    let ScriptValue::TextString(compared_text) = slot_cells.get(usize::from(compared_slot))? else {
        return None;
    };
    let packed_text = pack_known_parts(slot_cells, constant_values, part_items)?;
    let (packed_bytes, joined_length) = packed_text.read_bytes();
    Some(packed_bytes.get(..joined_length)? == compared_text.find_bytes())
}

/// [`join_known_parts`] for parts of any length and type. The string the
/// target holds gives its memory to the new one, unless it is one of the
/// parts.
#[inline(never)]
fn join_other_parts(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    target_slot: u32,
    part_items: &[PartOperand],
) -> bool {
    let is_target_read = part_items
        .iter()
        .any(|part_operand| part_operand.find_slot() == Some(target_slot));
    let mut target_value = if is_target_read {
        ScriptValue::NullValue
    } else {
        core::mem::take(&mut slot_cells[target_slot as usize])
    };
    let mut number_buffers =
        [const { core::mem::MaybeUninit::<[u8; 32]>::uninit() }; JOINED_PART_COUNT];
    let mut text_items: [&[u8]; JOINED_PART_COUNT] = [b""; JOINED_PART_COUNT];
    let mut joined_length = 0;
    let mut is_known = true;
    for ((part_operand, number_buffer), text_item) in part_items
        .iter()
        .zip(&mut number_buffers)
        .zip(&mut text_items)
    {
        let part_value = match part_operand.find_slot() {
            Some(slot_index) => slot_cells.get(slot_index as usize),
            None => constant_values.get(part_operand.find_constant_index()),
        };
        *text_item = match part_value {
            Some(ScriptValue::TextString(text_value)) => text_value.find_bytes(),
            Some(ScriptValue::IntegerNumber(integer_value)) => {
                let (integer_buffer, _) = number_buffer
                    .write([0; 32])
                    .split_first_chunk_mut::<20>()
                    .expect("20 bytes");
                format_integer(*integer_value, integer_buffer)
            }
            Some(ScriptValue::FloatNumber(float_value)) => {
                match format_float(*float_value, number_buffer.write([0; 32])) {
                    Ok(float_text) => float_text,
                    // NAN warns: the long way.
                    Err(()) => {
                        is_known = false;
                        break;
                    }
                }
            }
            Some(ScriptValue::BooleanValue(true)) => b"1",
            Some(ScriptValue::BooleanValue(false) | ScriptValue::NullValue) => b"",
            _ => {
                is_known = false;
                break;
            }
        };
        joined_length += text_item.len();
    }
    let is_joined = is_known
        && write_joined_text(
            &mut target_value,
            &text_items[..part_items.len()],
            joined_length,
        );
    if is_joined || !is_target_read {
        slot_cells[target_slot as usize] = target_value;
    }
    is_joined
}

/// `$a .= <part>`: a long string that nothing else uses grows where it
/// is. `false`, with nothing done, as [`join_known_parts`].
#[inline(never)]
fn append_known_part(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    target_slot: u32,
    part_operand: PartOperand,
) -> bool {
    let target_cell = &mut slot_cells[target_slot as usize];
    if matches!(target_cell, ScriptValue::TextString(target_text) if target_text.is_long_text())
        && part_operand.find_slot() != Some(target_slot)
    {
        let mut target_value = core::mem::take(target_cell);
        let part_value = match part_operand.find_slot() {
            Some(slot_index) => slot_cells.get(slot_index as usize),
            None => constant_values.get(part_operand.find_constant_index()),
        };
        let is_appended = match (&mut target_value, part_value) {
            (ScriptValue::TextString(target_text), Some(ScriptValue::TextString(part_text))) => {
                target_text.append_bytes(part_text.find_bytes())
            }
            (
                ScriptValue::TextString(target_text),
                Some(&ScriptValue::IntegerNumber(whole_number)),
            ) => target_text.append_bytes(format_integer(whole_number, &mut [0; 20])),
            _ => false,
        };
        slot_cells[target_slot as usize] = target_value;
        if is_appended {
            return true;
        }
    }
    let Some(target_part) = PartOperand::create_part(ValueOperand::SlotValue(target_slot)) else {
        return false;
    };
    join_known_parts(
        slot_cells,
        constant_values,
        target_slot,
        &[target_part, part_operand],
    )
}

/// Makes `target_value` the string gathered: in the memory of the string
/// it is, when nothing else uses it. `false`, with nothing done, past a
/// memory limit.
#[inline(always)]
fn write_gathered_text(target_value: &mut ScriptValue, gathered_text: &GatheredText) -> bool {
    if let ScriptValue::TextString(target_text) = target_value
        && target_text.replace_gathered(gathered_text)
    {
        return true;
    }
    replace_with_gathered(target_value, gathered_text)
}

/// [`write_gathered_text`] for a [`PackedText`].
#[inline(always)]
fn write_packed_text(target_value: &mut ScriptValue, packed_text: PackedText) -> bool {
    if let ScriptValue::TextString(target_text) = target_value
        && target_text.replace_packed(packed_text)
    {
        return true;
    }
    replace_with_packed(target_value, packed_text)
}

/// Out of the way: a loop makes most of its strings once.
#[cold]
#[inline(never)]
fn replace_with_packed(target_value: &mut ScriptValue, packed_text: PackedText) -> bool {
    let Some(text_value) = packed_text.create_text() else {
        return false;
    };
    *target_value = ScriptValue::TextString(text_value);
    true
}

/// Out of the way: a loop makes most of its strings once.
#[cold]
#[inline(never)]
fn replace_with_gathered(target_value: &mut ScriptValue, gathered_text: &GatheredText) -> bool {
    let Some(text_value) = TextValue::create_joined(gathered_text.find_bytes(), b"") else {
        return false;
    };
    *target_value = ScriptValue::TextString(text_value);
    true
}

/// `target = <constant> . $number` the quick way: the target's short
/// string, which nothing else holds, written over where it is (a loop
/// that makes a name on each turn leaves it so). `false`, with
/// nothing done, for any other target, for the long way.
#[inline(always)]
fn join_shown_number(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    (target_slot, constant_index): (u32, u32),
    right_number: i64,
) -> bool {
    let (ScriptValue::TextString(left_text), ScriptValue::TextString(target_text)) = (
        &constant_values[constant_index as usize],
        &mut slot_cells[target_slot as usize],
    ) else {
        return false;
    };
    // Asked first: the long way formats the number again.
    if !target_text.is_replaceable() {
        return false;
    }
    let left_bytes = left_text.find_bytes();
    // One digit, as names made in a loop often end with, needs no
    // formatting.
    if let Ok(digit_number @ 0..=9) = u8::try_from(right_number) {
        return target_text
            .replace_short(&[left_bytes, &[b'0' + digit_number]], left_bytes.len() + 1);
    }
    let mut integer_buffer = [0; 20];
    let right_bytes = format_integer(right_number, &mut integer_buffer);
    target_text.replace_short(
        &[left_bytes, right_bytes],
        left_bytes.len() + right_bytes.len(),
    )
}

/// [`join_shown_number`] for the loop of numbers, which mostly compares and
/// joins what it makes: `false`, with nothing done, when the
/// constant is no string or a long one, and past a memory limit.
#[inline(always)]
fn join_number_into(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    (target_slot, constant_index): (u32, u32),
    right_number: i64,
) -> bool {
    let ScriptValue::TextString(left_text) = &constant_values[constant_index as usize] else {
        return false;
    };
    let mut packed_text = PackedText::default();
    if packed_text.push_text(left_text) && packed_text.push_number(right_number) {
        return write_packed_text(&mut slot_cells[target_slot as usize], packed_text);
    }
    let mut gathered_text = GatheredText::default();
    gathered_text.push_text(left_text)
        && gathered_text.push_number(right_number)
        && write_gathered_text(&mut slot_cells[target_slot as usize], &gathered_text)
}

/// The character of a string at an offset, from its end below 0; `None`
/// when it has none there and for a value that is no string.
#[inline(always)]
fn read_character_of(
    slot_cells: &[ScriptValue],
    container_slot: u32,
    offset_value: i64,
) -> Option<u8> {
    let ScriptValue::TextString(text_value) = &slot_cells[container_slot as usize] else {
        return None;
    };
    let text_bytes = text_value.find_bytes();
    let byte_offset = if offset_value < 0 {
        offset_value.wrapping_add(text_bytes.len() as i64)
    } else {
        offset_value
    };
    text_bytes.get(usize::try_from(byte_offset).ok()?).copied()
}

/// `target = $container[<offset>]`, in the string of one byte the target
/// holds when nothing else uses it: `false`, with nothing done, for no
/// such character and past a memory limit.
#[inline(never)]
fn read_character_into(
    slot_cells: &mut [ScriptValue],
    [target_slot, container_slot]: [u32; 2],
    offset_value: i64,
) -> bool {
    let Some(text_byte) = read_character_of(slot_cells, container_slot, offset_value) else {
        return false;
    };
    let target_value = &mut slot_cells[target_slot as usize];
    if let ScriptValue::TextString(text_value) = target_value
        && text_value.replace_character(text_byte)
    {
        return true;
    }
    let Some(text_value) = TextValue::create_joined(&[text_byte], b"") else {
        return false;
    };
    *target_value = ScriptValue::TextString(text_value);
    true
}

/// `$text[<key>] = <string of one byte>` in a string that has that
/// character and that nothing else uses: `false`, with nothing done, for
/// anything else.
#[inline(always)]
fn write_known_character(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    (container_slot, character_key): (u32, CharacterKey),
    stored_operand: StoredOperand,
) -> bool {
    let stored_value = match stored_operand {
        StoredOperand::ConstantItem(constant_index) => constant_values.get(constant_index as usize),
        StoredOperand::SlotValue(slot_index) => slot_cells.get(slot_index as usize),
    };
    let Some(ScriptValue::TextString(stored_text)) = stored_value else {
        return false;
    };
    let [text_byte] = *stored_text.find_bytes() else {
        return false;
    };
    let offset_value = match character_key {
        CharacterKey::NumberKey(offset_value) => offset_value,
        CharacterKey::SlotKey(slot_index) => match slot_cells[slot_index as usize] {
            ScriptValue::IntegerNumber(offset_value) => offset_value,
            _ => return false,
        },
    };
    match &mut slot_cells[container_slot as usize] {
        ScriptValue::TextString(text_value) => text_value.change_byte(offset_value, text_byte),
        _ => false,
    }
}

/// A constant into a slot. A slot that holds that very string already,
/// as the same text a loop copies on each turn leaves it, stays.
#[inline(always)]
fn copy_constant_into(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    target_slot: u32,
    constant_index: u32,
) {
    let copied_value = &constant_values[constant_index as usize];
    let target_cell = &mut slot_cells[target_slot as usize];
    if let (ScriptValue::TextString(held_text), ScriptValue::TextString(copied_text)) =
        (&*target_cell, copied_value)
        && held_text.is_same_block(copied_text)
    {
        return;
    }
    // `$list = []`, `$list = [1, 2]`: a list of its own keeps its room.
    if let (ScriptValue::ArrayItems(held_array), ScriptValue::ArrayItems(copied_array)) =
        (&mut *target_cell, copied_value)
        && held_array.refill_list(copied_array.find_view())
    {
        return;
    }
    *target_cell = copied_value.clone();
}

/// [`CodeInstruction::UnsetSlot`].
#[inline(always)]
fn unset_slot_value(slot_cell: &mut ScriptValue, keeps_room: bool) {
    if keeps_room
        && let ScriptValue::ArrayItems(held_array) = slot_cell
        && held_array.empty_list()
    {
        return;
    }
    *slot_cell = ScriptValue::NoValue;
}

/// `'<text>' . $number <operator> '<text>'`, with no string made; `None`
/// for a right side that is no whole number and a prefix too long.
#[inline(always)]
fn compare_joined_text(
    comparison_operator: ComparisonOperator,
    prefix_value: &ScriptValue,
    right_value: &ScriptValue,
    compared_value: &ScriptValue,
) -> Option<bool> {
    let (
        ScriptValue::TextString(prefix_text),
        ScriptValue::IntegerNumber(right_number),
        ScriptValue::TextString(compared_text),
    ) = (prefix_value, right_value, compared_value)
    else {
        return None;
    };
    let prefix_bytes = prefix_text.find_bytes();
    if prefix_bytes.len() > MAX_JOINED_PREFIX {
        return None;
    }
    let mut integer_buffer = [0; 20];
    let number_bytes = format_integer(*right_number, &mut integer_buffer);
    let mut joined_buffer = [0; MAX_JOINED_PREFIX + 20];
    let joined_length = prefix_bytes.len() + number_bytes.len();
    joined_buffer[..prefix_bytes.len()].copy_from_slice(prefix_bytes);
    joined_buffer[prefix_bytes.len()..joined_length].copy_from_slice(number_bytes);
    Some(compare_text_bytes(
        comparison_operator,
        &joined_buffer[..joined_length],
        compared_text.find_bytes(),
    ))
}

/// Makes `target_value` the string of all `text_items`, `joined_length`
/// bytes: in the memory of the string it is, when nothing else uses it.
/// `false`, with nothing done, past a memory limit.
#[inline(always)]
fn write_joined_text(
    target_value: &mut ScriptValue,
    text_items: &[&[u8]],
    joined_length: usize,
) -> bool {
    if let ScriptValue::TextString(target_text) = target_value
        && (target_text.replace_short(text_items, joined_length)
            || target_text.replace_long(text_items, joined_length))
    {
        return true;
    }
    let Some(text_value) = TextValue::create_from_parts(text_items, joined_length) else {
        return false;
    };
    *target_value = ScriptValue::TextString(text_value);
    true
}

/// The error of a string past a memory limit.
#[cold]
fn create_text_failure() -> InstructionFailure {
    InstructionFailure::OperationFailed(crate::script_memory::find_text_failure())
}

/// An operand's value; `None` for a variable with no value.
#[inline(always)]
fn view_operand_in<'value>(
    slot_cells: &'value [ScriptValue],
    constant_values: &'value [ScriptValue],
    value_operand: ValueOperand,
) -> Option<ValueView<'value>> {
    match value_operand {
        ValueOperand::ConstantValue(integer_value) => Some(ValueView::IntegerNumber(integer_value)),
        ValueOperand::ConstantItem(constant_index) => {
            view_value(&constant_values[constant_index as usize])
        }
        ValueOperand::SlotValue(slot_index) => view_value(&slot_cells[slot_index as usize]),
    }
}

/// A value given to a call by name, which always has one (it was
/// checked when it was worked out).
#[inline(always)]
fn view_argument(script_value: &ScriptValue) -> ValueView<'_> {
    view_value(script_value).expect("a value given to a call has one")
}

/// A value as the rules see it; `None` for no value.
#[inline(always)]
fn view_value(script_value: &ScriptValue) -> Option<ValueView<'_>> {
    Some(match script_value {
        ScriptValue::NoValue => return None,
        ScriptValue::NullValue => ValueView::NullValue,
        ScriptValue::BooleanValue(boolean_value) => ValueView::BooleanValue(*boolean_value),
        ScriptValue::IntegerNumber(integer_value) => ValueView::IntegerNumber(*integer_value),
        ScriptValue::FloatNumber(float_value) => ValueView::FloatNumber(*float_value),
        ScriptValue::TextString(text_value) => ValueView::TextBytes(text_value.find_bytes()),
        ScriptValue::ArrayItems(array_value) => ValueView::ArrayItems(array_value.find_view()),
    })
}

fn create_number_value(number_value: NumberValue) -> ScriptValue {
    match number_value {
        NumberValue::IntegerNumber(integer_value) => ScriptValue::IntegerNumber(integer_value),
        NumberValue::FloatNumber(float_value) => ScriptValue::FloatNumber(float_value),
    }
}

/// A value written in the script, as interpreter mode holds it.
fn create_constant_value(script_constant: &ScriptConstant) -> ScriptValue {
    match view_constant(script_constant) {
        ValueView::NullValue => ScriptValue::NullValue,
        ValueView::BooleanValue(boolean_value) => ScriptValue::BooleanValue(boolean_value),
        ValueView::IntegerNumber(integer_value) => ScriptValue::IntegerNumber(integer_value),
        ValueView::FloatNumber(float_value) => ScriptValue::FloatNumber(float_value),
        // A string written in the script is small next to the limit, which
        // can only be reached at run time.
        ValueView::TextBytes(text_bytes) => TextValue::create_joined(text_bytes, b"")
            .map_or(ScriptValue::NullValue, ScriptValue::TextString),
        ValueView::ArrayItems(array_view) => ScriptValue::ArrayItems(array_view.share_array()),
    }
}

/// `left_number % divisor` with two multiplications instead of a
/// division (Lemire, Kaser and Kurz, "Faster remainder by direct
/// computation", 2019), for a left side from 0 to 2^32 - 1; `None` for
/// any other, which divides. `divisor_magic` is `u64::MAX / divisor + 1`,
/// for a divisor of 2 or more.
#[inline(always)]
fn take_remainder(left_number: i64, divisor_number: u32, divisor_magic: u64) -> Option<i64> {
    let left_bits = u32::try_from(left_number).ok()?;
    if divisor_number.is_power_of_two() {
        return Some(i64::from(left_bits & (divisor_number - 1)));
    }
    let low_bits = divisor_magic.wrapping_mul(u64::from(left_bits));
    Some(((u128::from(low_bits) * u128::from(divisor_number)) >> 64) as i64)
}

/// `left_number / divisor` as [`take_remainder`] works it out: the
/// quotient when it comes out even, else the float PHP gives.
#[inline(always)]
fn divide_number(left_number: i64, divisor_number: u32, divisor_magic: u64) -> Option<NumberValue> {
    if left_number < 0 {
        // -a / d is -(a / d), whole or not: a negation is exact.
        let size_number = i64::try_from(left_number.unsigned_abs()).ok()?;
        return match divide_number(size_number, divisor_number, divisor_magic)? {
            NumberValue::IntegerNumber(quotient_number) => {
                Some(NumberValue::IntegerNumber(-quotient_number))
            }
            NumberValue::FloatNumber(quotient_number) => {
                Some(NumberValue::FloatNumber(-quotient_number))
            }
        };
    }
    let left_bits = u32::try_from(left_number).ok()?;
    if divisor_number.is_power_of_two() {
        // A shift, or a product with the exact inverse (2^-k), which
        // gives the same bits as the division and is several times faster.
        let shift_count = divisor_number.trailing_zeros();
        return Some(if left_bits & (divisor_number - 1) == 0 {
            NumberValue::IntegerNumber(i64::from(left_bits >> shift_count))
        } else {
            let inverse_number = f64::from_bits(u64::from(1023 - shift_count) << 52);
            NumberValue::FloatNumber(f64::from(left_bits) * inverse_number)
        });
    }
    let product_bits = u128::from(divisor_magic) * u128::from(left_bits);
    let low_bits = product_bits as u64;
    if (u128::from(low_bits) * u128::from(divisor_number)) >> 64 == 0 {
        Some(NumberValue::IntegerNumber((product_bits >> 64) as i64))
    } else {
        Some(NumberValue::FloatNumber(
            f64::from(left_bits) / f64::from(divisor_number),
        ))
    }
}

/// For a comparison of two whole numbers and a jump when it is
/// `jump_when`: bit 0 set when `left < right` jumps, bit 1 when
/// `left == right` does, bit 2 when `left > right` does.
fn create_jump_mask(comparison_operator: ComparisonOperator, jump_when: bool) -> u8 {
    let true_mask = match comparison_operator {
        ComparisonOperator::IsEqual | ComparisonOperator::IsIdentical => 0b010,
        ComparisonOperator::NotEqual | ComparisonOperator::NotIdentical => 0b101,
        ComparisonOperator::IsLess => 0b001,
        ComparisonOperator::IsLessOrEqual => 0b011,
        ComparisonOperator::IsGreater => 0b100,
        ComparisonOperator::IsGreaterOrEqual => 0b110,
    };
    if jump_when {
        true_mask
    } else {
        !true_mask & 0b111
    }
}

/// Whether a [`create_jump_mask`] mask jumps for `left` and `right`,
/// with no branch on the operator.
#[inline(always)]
fn is_jump_taken(jump_mask: u8, left_number: i64, right_number: i64) -> bool {
    let order_bit =
        1 + usize::from(left_number > right_number) - usize::from(left_number < right_number);
    (jump_mask >> order_bit) & 1 != 0
}

/// `+`, `-`, `*` or `/` when one side is a float and the other a float
/// or a whole number: what PHP gives, worked out here. `None` for any
/// other case (`%`, another type, division by zero), which goes the
/// general way.
#[inline(always)]
fn compute_floats(
    arithmetic_operator: ArithmeticOperator,
    left_value: &ScriptValue,
    right_value: &ScriptValue,
) -> Option<NumberValue> {
    let (left_number, right_number) = match (left_value, right_value) {
        (ScriptValue::FloatNumber(left_number), ScriptValue::FloatNumber(right_number)) => {
            (*left_number, *right_number)
        }
        (ScriptValue::FloatNumber(left_number), ScriptValue::IntegerNumber(right_number)) => {
            (*left_number, *right_number as f64)
        }
        (ScriptValue::IntegerNumber(left_number), ScriptValue::FloatNumber(right_number)) => {
            (*left_number as f64, *right_number)
        }
        _ => return None,
    };
    let float_result = match arithmetic_operator {
        ArithmeticOperator::AddOperator => left_number + right_number,
        ArithmeticOperator::SubtractOperator => left_number - right_number,
        ArithmeticOperator::MultiplyOperator => left_number * right_number,
        ArithmeticOperator::DivideOperator if right_number != 0.0 => left_number / right_number,
        _ => return None,
    };
    Some(NumberValue::FloatNumber(float_result))
}

/// `left <operator> right` as a float, for values `+`, `-` and `*` take
/// as numbers with no message (whole numbers, `true`, `false`, `null`,
/// strings that are numbers); `None` for any other. Kept out of the
/// interpreter's loop, which floats and whole numbers keep small.
#[inline(never)]
fn compute_plain_middle(
    arithmetic_operator: ArithmeticOperator,
    left_value: &ScriptValue,
    right_value: &ScriptValue,
) -> Option<f64> {
    match compute_plain_numbers(
        arithmetic_operator,
        view_value(left_value)?,
        view_value(right_value)?,
    )? {
        NumberValue::IntegerNumber(middle_number) => Some(middle_number as f64),
        NumberValue::FloatNumber(middle_float) => Some(middle_float),
    }
}

/// `value <operator> constant`, or `constant <operator> value` when it
/// `is_turned`, on two floats: `+`, `-`, `*`, and `/` by anything but 0.
#[inline(always)]
fn compute_float_step(
    arithmetic_operator: ArithmeticOperator,
    is_turned: bool,
    value_float: f64,
    constant_float: f64,
) -> Option<f64> {
    let (left_float, right_float) = if is_turned {
        (constant_float, value_float)
    } else {
        (value_float, constant_float)
    };
    match arithmetic_operator {
        ArithmeticOperator::AddOperator => Some(left_float + right_float),
        ArithmeticOperator::SubtractOperator => Some(left_float - right_float),
        ArithmeticOperator::MultiplyOperator => Some(left_float * right_float),
        ArithmeticOperator::DivideOperator if right_float != 0.0 => Some(left_float / right_float),
        _ => None,
    }
}

/// A copy of a slot's value, when it has one.
#[inline(always)]
fn view_set_value(slot_value: &ScriptValue) -> Option<ScriptValue> {
    match slot_value {
        ScriptValue::NoValue => None,
        set_value => Some(set_value.clone()),
    }
}

/// `left <operator> right` on two whole numbers, when it gives a value
/// fast; `None` sends it to the rules of every type (a float to come, or
/// a failure).
#[inline(always)]
fn compute_integers(
    arithmetic_operator: ArithmeticOperator,
    left_number: i64,
    right_number: i64,
) -> Option<NumberValue> {
    match arithmetic_operator {
        ArithmeticOperator::AddOperator => left_number
            .checked_add(right_number)
            .map(NumberValue::IntegerNumber),
        ArithmeticOperator::SubtractOperator => left_number
            .checked_sub(right_number)
            .map(NumberValue::IntegerNumber),
        ArithmeticOperator::MultiplyOperator => left_number
            .checked_mul(right_number)
            .map(NumberValue::IntegerNumber),
        // A power of two: a shift, or a product with its exact inverse.
        ArithmeticOperator::DivideOperator
            if let Ok(divisor_number) = u32::try_from(right_number)
                && divisor_number.is_power_of_two()
                && let Some(number_value) = divide_number(left_number, divisor_number, 0) =>
        {
            Some(number_value)
        }
        ArithmeticOperator::DivideOperator => match left_number.checked_rem(right_number) {
            Some(0) => Some(NumberValue::IntegerNumber(left_number / right_number)),
            Some(_) => Some(NumberValue::FloatNumber(
                left_number as f64 / right_number as f64,
            )),
            None => None,
        },
        ArithmeticOperator::ModuloOperator => left_number
            .checked_rem(right_number)
            .map(NumberValue::IntegerNumber),
        ArithmeticOperator::BitAndOperator => {
            Some(NumberValue::IntegerNumber(left_number & right_number))
        }
        ArithmeticOperator::BitOrOperator => {
            Some(NumberValue::IntegerNumber(left_number | right_number))
        }
        ArithmeticOperator::BitXorOperator => {
            Some(NumberValue::IntegerNumber(left_number ^ right_number))
        }
        ArithmeticOperator::ShiftLeftOperator if (0..64).contains(&right_number) => {
            Some(NumberValue::IntegerNumber(left_number << right_number))
        }
        ArithmeticOperator::ShiftRightOperator if (0..64).contains(&right_number) => {
            Some(NumberValue::IntegerNumber(left_number >> right_number))
        }
        ArithmeticOperator::OrderOperator => Some(NumberValue::IntegerNumber(
            left_number.cmp(&right_number) as i64,
        )),
        ArithmeticOperator::LogicXorOperator => Some(NumberValue::IntegerNumber(
            ((left_number != 0) != (right_number != 0)).into(),
        )),
        // `**` squares by the rules; a negative shift fails there.
        ArithmeticOperator::PowerOperator
        | ArithmeticOperator::ShiftLeftOperator
        | ArithmeticOperator::ShiftRightOperator
        | ArithmeticOperator::BitNotOperator => None,
    }
}

/// [`compute_integers`] with `**` and `~`: apart from it, for they cost
/// the interpreter's loop a register that every step uses.
#[inline(always)]
fn compute_all_integers(
    arithmetic_operator: ArithmeticOperator,
    left_number: i64,
    right_number: i64,
) -> Option<NumberValue> {
    match arithmetic_operator {
        ArithmeticOperator::BitNotOperator => Some(NumberValue::IntegerNumber(!left_number)),
        ArithmeticOperator::PowerOperator => {
            raise_integer(left_number, right_number).map(NumberValue::IntegerNumber)
        }
        _ => compute_integers(arithmetic_operator, left_number, right_number),
    }
}

/// `left ** right` when it is a whole number of 64 bits; `None` for a
/// power below 0, and for a product past them, which is a float.
#[inline(never)]
fn raise_integer(left_number: i64, right_number: i64) -> Option<i64> {
    let mut left_power = u32::try_from(right_number).ok()?;
    let (mut base_number, mut power_product) = (left_number, 1i64);
    while left_power > 0 {
        if left_power & 1 == 1 {
            power_product = power_product.checked_mul(base_number)?;
        }
        left_power >>= 1;
        if left_power > 0 {
            base_number = base_number.checked_mul(base_number)?;
        }
    }
    Some(power_product)
}

/// `left <operator> right` on two strings: at once when it asks whether
/// they are equal and one is a word. `ARE_PACKED` is for the loop of
/// numbers ([`TextValue::is_same_packed`]).
#[inline(always)]
fn compare_text_values<const ARE_PACKED: bool>(
    comparison_operator: ComparisonOperator,
    left_text: &TextValue,
    right_text: &TextValue,
) -> bool {
    let is_exact = matches!(
        comparison_operator,
        ComparisonOperator::IsIdentical | ComparisonOperator::NotIdentical
    );
    if is_exact
        || matches!(
            comparison_operator,
            ComparisonOperator::IsEqual | ComparisonOperator::NotEqual
        )
    {
        // The same bytes are equal, numbers or not.
        let is_same = if ARE_PACKED {
            left_text.is_same_packed(right_text)
        } else {
            left_text.is_same_text(right_text)
        };
        if !is_same && !is_exact && !left_text.is_word_text() && !right_text.is_word_text() {
            return compare_texts_generally(comparison_operator, left_text, right_text);
        }
        return is_same
            != matches!(
                comparison_operator,
                ComparisonOperator::NotEqual | ComparisonOperator::NotIdentical
            );
    }
    // Two words, or a word and a number, in the order of their bytes.
    if (left_text.is_word_text() || right_text.is_word_text())
        && let Some(text_order) = left_text.order_short_text(right_text)
    {
        return match comparison_operator {
            ComparisonOperator::IsLess => text_order.is_lt(),
            ComparisonOperator::IsLessOrEqual => text_order.is_le(),
            ComparisonOperator::IsGreater => text_order.is_gt(),
            _ => text_order.is_ge(),
        };
    }
    compare_texts_generally(comparison_operator, left_text, right_text)
}

/// The longest constant string a [`RunInstruction::JumpJoinedText`]
/// builds on the stack: with the 20 bytes of a whole number, 64 in all.
const MAX_JOINED_PREFIX: usize = 44;

/// `left <operator> right` on the bytes of two strings, by the rules: the
/// same bytes are equal, two strings of digits compare as whole numbers.
fn compare_text_bytes(
    comparison_operator: ComparisonOperator,
    left_bytes: &[u8],
    right_bytes: &[u8],
) -> bool {
    match comparison_operator {
        ComparisonOperator::IsIdentical => left_bytes == right_bytes,
        ComparisonOperator::NotIdentical => left_bytes != right_bytes,
        ComparisonOperator::IsEqual | ComparisonOperator::NotEqual if left_bytes == right_bytes => {
            comparison_operator == ComparisonOperator::IsEqual
        }
        _ if let (Some(left_integer), Some(right_integer)) =
            (read_digit_text(left_bytes), read_digit_text(right_bytes)) =>
        {
            compare_number_text(comparison_operator, left_integer, right_integer)
        }
        _ => compare_values(
            comparison_operator,
            ValueView::TextBytes(left_bytes),
            ValueView::TextBytes(right_bytes),
        ),
    }
}

/// `left <operator> right` on two strings, by the rules.
#[inline(never)]
fn compare_texts_generally(
    comparison_operator: ComparisonOperator,
    left_text: &TextValue,
    right_text: &TextValue,
) -> bool {
    let (left_bytes, right_bytes) = (left_text.find_bytes(), right_text.find_bytes());
    // Two strings of digits, as `'03' == '3'`: two whole numbers.
    if !matches!(
        comparison_operator,
        ComparisonOperator::IsIdentical | ComparisonOperator::NotIdentical
    ) && let (Some(left_integer), Some(right_integer)) =
        (read_digit_text(left_bytes), read_digit_text(right_bytes))
    {
        return compare_number_text(comparison_operator, left_integer, right_integer);
    }
    compare_values(
        comparison_operator,
        ValueView::TextBytes(left_bytes),
        ValueView::TextBytes(right_bytes),
    )
}

/// A value `+`, `-` and `*` take as a whole number, with no message: a
/// whole number, `false` (0) or `true` (1).
#[inline(always)]
fn read_whole_value(script_value: &ScriptValue) -> Option<i64> {
    match script_value {
        ScriptValue::IntegerNumber(integer_value) => Some(*integer_value),
        ScriptValue::BooleanValue(is_true) => Some(i64::from(*is_true)),
        _ => None,
    }
}

/// Two values a comparison takes as whole numbers: two whole numbers, or
/// two of `true` and `false` (1 and 0, which compare as PHP compares
/// them).
#[inline(always)]
fn read_number_pair(left_value: &ScriptValue, right_value: &ScriptValue) -> Option<(i64, i64)> {
    match (left_value, right_value) {
        (ScriptValue::IntegerNumber(left_number), ScriptValue::IntegerNumber(right_number)) => {
            Some((*left_number, *right_number))
        }
        (ScriptValue::BooleanValue(is_left), ScriptValue::BooleanValue(is_right)) => {
            Some(((*is_left).into(), (*is_right).into()))
        }
        _ => None,
    }
}

/// Turns each `echo` of a string written in the script (`echo ' ';`) into
/// a [`RunInstruction::PrintText`]: its bytes are known, with nothing to
/// look at.
fn add_text_echoes(
    run_instruction_items: &mut [RunInstruction],
    constant_items: &[ScriptConstant],
    text_count: u32,
) {
    for run_instruction in run_instruction_items {
        if let RunInstruction::GeneralStep(CodeInstruction::EchoValue {
            echo_operand: ValueOperand::ConstantItem(constant_index),
        }) = *run_instruction
            && let Some(ScriptConstant::TextBytes(_)) = constant_items.get(constant_index as usize)
            && let Some(text_index) = text_count.checked_add(constant_index)
        {
            *run_instruction = RunInstruction::PrintText { text_index };
        }
    }
}

/// Turns each [`RunInstruction::ArithmeticItem`] whose constant PHP
/// takes as a number with no message, and isn't a float, into a
/// [`RunInstruction::ArithmeticKnown`] with that number; one with a float
/// and `+`, `-`, `*` or `/` into a [`RunInstruction::FloatConstant`].
fn add_number_constants(
    run_instruction_items: &mut [RunInstruction],
    constant_items: &[ScriptConstant],
) {
    for run_instruction in run_instruction_items {
        if let RunInstruction::ArithmeticItem {
            arithmetic_operator,
            is_turned,
            target_slot,
            left_slot,
            constant_index,
        } = *run_instruction
            && let Some(script_constant) = constant_items.get(constant_index as usize)
        {
            if let ScriptConstant::FloatNumber(constant_float) = *script_constant {
                if matches!(
                    arithmetic_operator,
                    ArithmeticOperator::AddOperator
                        | ArithmeticOperator::SubtractOperator
                        | ArithmeticOperator::MultiplyOperator
                        | ArithmeticOperator::DivideOperator
                ) {
                    *run_instruction = RunInstruction::FloatConstant {
                        arithmetic_operator,
                        is_turned,
                        target_slot,
                        left_slot,
                        float_bits: constant_float.to_bits(),
                    };
                }
                continue;
            }
            if let Some(constant_number) =
                read_plain_number(crate::script_bytecode::view_constant(script_constant))
            {
                let (constant_bits, is_float_constant) = match constant_number {
                    NumberValue::IntegerNumber(integer_value) => (integer_value as u64, false),
                    NumberValue::FloatNumber(float_value) => (float_value.to_bits(), true),
                };
                *run_instruction = RunInstruction::ArithmeticKnown {
                    arithmetic_operator,
                    is_turned,
                    target_slot,
                    left_slot,
                    constant_index,
                    constant_bits,
                    is_float_constant,
                };
            }
        }
    }
}

/// How many instructions of a block read each temporary value: the reads
/// of each counted once, in the whole block, by its slot less
/// `variable_count`. A value passed to a call whose body is copied is
/// read by the stack trace too ([`list_shown_slots`]).
fn count_slot_reads(
    code_block: &CodeBlock,
    inline_site_items: &[InlineSite],
    variable_count: u32,
) -> Vec<u8> {
    let mut read_counts: Vec<u8> = Vec::new();
    for (instruction_index, &code_instruction) in code_block.instruction_items.iter().enumerate() {
        let read_slots = list_operands(code_instruction)
            .into_iter()
            .filter_map(|value_operand| match value_operand {
                Some(ValueOperand::SlotValue(slot_index)) => Some(slot_index),
                _ => None,
            });
        let shown_slots = list_shown_slots(code_block, inline_site_items, instruction_index);
        for slot_index in read_slots.chain(shown_slots) {
            if slot_index >= variable_count {
                let count_index = (slot_index - variable_count) as usize;
                if count_index >= read_counts.len() {
                    read_counts.resize(count_index + 1, 0);
                }
                read_counts[count_index] = read_counts[count_index].saturating_add(1);
            }
        }
    }
    read_counts
}

/// Marks each read of an element whose key the step just before joins from
/// its parts into a temporary value that nothing else reads
/// (`$items['key' . $number]`): the loop of numbers then looks for the
/// element by the key's bytes, and makes no string.
fn mark_moved_keys(
    run_instruction_items: &mut [RunInstruction],
    (code_block, inline_site_items): (&CodeBlock, &[InlineSite]),
    variable_count: u32,
    joined_range: &Range<usize>,
) {
    let mut read_counts = None;
    for read_index in joined_range.start + 1..joined_range.end {
        let (
            Some(
                &RunInstruction::JoinTextSlot { target_slot, .. }
                | &RunInstruction::JoinTwoParts { target_slot, .. }
                | &RunInstruction::JoinParts {
                    target_slot,
                    is_target_read: false,
                    ..
                },
            ),
            Some(&RunInstruction::ReadCharacterSlot { offset_slot, .. }),
        ) = (
            run_instruction_items.get(read_index - 1),
            run_instruction_items.get(read_index),
        )
        else {
            continue;
        };
        if target_slot != offset_slot || offset_slot < variable_count {
            continue;
        }
        let read_counts = read_counts
            .get_or_insert_with(|| count_slot_reads(code_block, inline_site_items, variable_count));
        if read_counts.get((offset_slot - variable_count) as usize) == Some(&1)
            && let Some(RunInstruction::ReadCharacterSlot { is_key_moved, .. }) =
                run_instruction_items.get_mut(read_index)
        {
            *is_key_moved = true;
        }
    }
}

/// Marks each `===` and `!==` one side of which the step just before
/// joins from its parts into a temporary value that nothing else reads
/// (`$label === 'label ' . $number`): the loop of numbers then compares
/// the other side with the parts' bytes, and makes no string.
fn mark_joined_compares(
    run_instruction_items: &mut [RunInstruction],
    (code_block, inline_site_items): (&CodeBlock, &[InlineSite]),
    variable_count: u32,
    joined_range: &Range<usize>,
) {
    let mut read_counts = None;
    for compare_index in joined_range.start + 1..joined_range.end {
        let (
            Some(
                &RunInstruction::JoinTextSlot { target_slot, .. }
                | &RunInstruction::JoinTwoParts { target_slot, .. }
                | &RunInstruction::JoinParts {
                    target_slot,
                    is_target_read: false,
                    ..
                },
            ),
            Some(&RunInstruction::CompareSlotsInto {
                comparison_operator:
                    ComparisonOperator::IsIdentical | ComparisonOperator::NotIdentical,
                left_slot,
                right_slot,
                ..
            }),
        ) = (
            run_instruction_items.get(compare_index - 1),
            run_instruction_items.get(compare_index),
        )
        else {
            continue;
        };
        // One side alone, and a temporary value.
        if (left_slot == target_slot) == (right_slot == target_slot) || target_slot < variable_count
        {
            continue;
        }
        let read_counts = read_counts
            .get_or_insert_with(|| count_slot_reads(code_block, inline_site_items, variable_count));
        if read_counts.get((target_slot - variable_count) as usize) == Some(&1)
            && let Some(RunInstruction::CompareSlotsInto { is_side_joined, .. }) =
                run_instruction_items.get_mut(compare_index)
        {
            *is_side_joined = true;
        }
    }
}

/// Two steps of floats in a row whose middle value nothing else reads
/// ([`RunInstruction::FloatConstantTwice`],
/// [`RunInstruction::FloatSlotsThen`]): both in one step. The second
/// stays after it, for values that are not numbers.
fn join_float_pairs(
    run_instruction_items: &mut [RunInstruction],
    (code_block, inline_site_items): (&CodeBlock, &[InlineSite]),
    variable_count: u32,
    joined_range: &Range<usize>,
) {
    // A temporary value read by one instruction alone.
    let read_counts = count_slot_reads(code_block, inline_site_items, variable_count);
    let is_read_once = |middle_slot: u32| {
        middle_slot >= variable_count
            && read_counts.get((middle_slot - variable_count) as usize) == Some(&1)
    };
    let mut first_index = joined_range.start;
    while first_index + 1 < joined_range.end {
        let second_constant = match run_instruction_items[first_index + 1] {
            RunInstruction::FloatConstant {
                arithmetic_operator,
                is_turned,
                left_slot,
                target_slot,
                float_bits,
            } => Some((
                arithmetic_operator,
                is_turned,
                left_slot,
                target_slot,
                float_bits,
            )),
            RunInstruction::ArithmeticConstant {
                arithmetic_operator:
                    arithmetic_operator @ (ArithmeticOperator::AddOperator
                    | ArithmeticOperator::SubtractOperator
                    | ArithmeticOperator::MultiplyOperator
                    | ArithmeticOperator::DivideOperator),
                target_slot,
                left_slot,
                right_number,
            } => Some((
                arithmetic_operator,
                false,
                left_slot,
                target_slot,
                (right_number as f64).to_bits(),
            )),
            _ => None,
        };
        let joined_step = match (run_instruction_items[first_index], second_constant) {
            (
                RunInstruction::FloatConstant {
                    arithmetic_operator: first_operator,
                    is_turned: is_first_turned,
                    target_slot: middle_slot,
                    left_slot,
                    float_bits: first_bits,
                },
                Some((second_operator, is_second_turned, second_left, target_slot, second_bits)),
            ) if second_left == middle_slot && is_read_once(middle_slot) => {
                Some(RunInstruction::FloatConstantTwice {
                    first_operator,
                    is_first_turned,
                    second_operator,
                    is_second_turned,
                    left_slot,
                    target_slot,
                    first_bits,
                    second_bits,
                })
            }
            (
                RunInstruction::AddSlots {
                    target_slot: middle_slot,
                    left_slot,
                    right_slot,
                }
                | RunInstruction::ArithmeticSlots {
                    arithmetic_operator:
                        ArithmeticOperator::AddOperator
                        | ArithmeticOperator::SubtractOperator
                        | ArithmeticOperator::MultiplyOperator,
                    target_slot: middle_slot,
                    left_slot,
                    right_slot,
                },
                Some((second_operator, is_second_turned, second_left, target_slot, float_bits)),
            ) if second_left == middle_slot
                && matches!(
                    run_instruction_items[first_index + 1],
                    RunInstruction::FloatConstant { .. }
                )
                && is_read_once(middle_slot) =>
            {
                let first_operator = match run_instruction_items[first_index] {
                    RunInstruction::ArithmeticSlots {
                        arithmetic_operator,
                        ..
                    } => arithmetic_operator,
                    _ => ArithmeticOperator::AddOperator,
                };
                Some(RunInstruction::FloatSlotsThen {
                    first_operator,
                    second_operator,
                    is_second_turned,
                    left_slot,
                    right_slot,
                    target_slot,
                    float_bits,
                })
            }
            _ => None,
        };
        match joined_step {
            Some(joined_step) => {
                run_instruction_items[first_index] = joined_step;
                first_index += 2;
            }
            None => first_index += 1,
        }
    }
}

/// A string written in the script copied into a variable, then compared
/// with `===` or `!==` to another one: the answer is known, so the copy
/// goes on past the jump or where it goes, in one step
/// ([`RunInstruction::CopyConstantTo`]). The jump stays, for the steps
/// that jump to it.
fn add_known_compares(
    run_instruction_items: &mut [RunInstruction],
    constant_items: &[ScriptConstant],
) {
    for copy_index in 0..run_instruction_items.len().saturating_sub(1) {
        if let (
            RunInstruction::CopyConstant {
                target_slot,
                constant_index,
            },
            RunInstruction::JumpCompareText {
                comparison_operator:
                    comparison_operator @ (ComparisonOperator::IsIdentical
                    | ComparisonOperator::NotIdentical),
                jump_when,
                left_slot,
                constant_index: compared_index,
                target_index,
            },
        ) = (
            run_instruction_items[copy_index],
            run_instruction_items[copy_index + 1],
        ) && left_slot == target_slot
            && let (
                Some(ScriptConstant::TextBytes(copied_bytes)),
                Some(ScriptConstant::TextBytes(compared_bytes)),
            ) = (
                constant_items.get(constant_index as usize),
                constant_items.get(compared_index as usize),
            )
        {
            let is_identical = copied_bytes == compared_bytes;
            let is_true = is_identical == (comparison_operator == ComparisonOperator::IsIdentical);
            run_instruction_items[copy_index] = RunInstruction::CopyConstantTo {
                target_slot,
                constant_index,
                next_index: if is_true == jump_when {
                    target_index
                } else {
                    copy_index as u32 + 2
                },
            };
        }
    }
}

/// A character read and compared by the jump after it: both in one step.
/// The jump stays where it is, for a read that takes the general step.
fn add_character_jumps(
    run_instruction_items: &mut [RunInstruction],
    instruction_items: &[CodeInstruction],
    constant_items: &[ScriptConstant],
) {
    for (read_index, &code_instruction) in instruction_items.iter().enumerate() {
        if let CodeInstruction::ReadOffset {
            target_slot,
            container_operand: ValueOperand::SlotValue(container_slot),
            key_operand,
            read_kind,
            is_compared: true,
        } = code_instruction
            && let Some(character_key) = CharacterKey::create_key(key_operand)
            && let Some((text_byte, jumps_on_equal, target_index)) =
                find_character_jump(instruction_items, read_index, constant_items)
        {
            run_instruction_items[read_index] = RunInstruction::JumpIfCharacter {
                target_slot,
                container_slot,
                character_key,
                text_byte,
                jumps_on_equal,
                read_kind,
                target_index,
            };
        }
    }
}

/// Where the loops of a block's instructions are: from the first one a
/// jump goes back to, to the last jump back. Empty without loops.
fn find_loop_range(instruction_items: &[CodeInstruction]) -> Range<usize> {
    let mut loop_range = instruction_items.len()..0;
    for (instruction_index, &code_instruction) in instruction_items.iter().enumerate() {
        if let Some(target_index) = find_jump_target(code_instruction)
            && target_index as usize <= instruction_index
        {
            loop_range.start = loop_range.start.min(target_index as usize);
            loop_range.end = instruction_index + 1;
        }
    }
    if loop_range.is_empty() {
        return 0..0;
    }
    loop_range
}

/// The [`RunInstruction`]s for a code block's instructions, one for each,
/// at the same index. Slots from `variable_count` on are temporary values.
/// Those in `joined_range` are joined with the next ones where a step does
/// the work of several.
/// The most slots a light function's frame has: its frame is an array
/// on the stack ([`run_light_frame`]), and a slot's number, below it,
/// needs no check.
const LIGHT_SLOT_COUNT: usize = 8;

/// The most slots of the frame of a light function a light function
/// calls, and of the frames most calls start with: clearing 8 cells at
/// each call made `recursive-calls` 4% slower.
const LIGHT_CALL_SLOT_COUNT: usize = 4;

/// How deep light calls go in one [`ScriptInterpreter::run_light_call`],
/// each a call of [`run_light_frame`] on the thread's stack, of about
/// 256 bytes: deeper ones go on the usual way. 128 KiB in all leaves
/// room in the 1 MiB a compiled program keeps for the runtime
/// (`STACK_MARGIN_SIZE`), where code from `eval` runs.
const MAX_LIGHT_DEPTH: u32 = 500;

/// [`LightStep::CallLight`]'s `return_way`: the caller goes on at the
/// step after the call.
const GO_ON_WAY: u8 = 0;
/// The step after the call returns its value: the caller gives it at
/// once.
const GIVE_WAY: u8 = 1;
/// The steps after the call add a slot to its value and return the sum:
/// the caller gives it at once.
const GIVE_SUM_WAY: u8 = 2;

/// The steps of the light functions ([`find_light_program`]), each
/// block's one after another: an index of a step, a jump's or a call's,
/// is one in [`Self::light_steps`].
#[derive(Debug, Default)]
struct LightProgram {
    light_steps: Box<[LightStep]>,
    /// Where each block's steps start, by the block's index; `u32::MAX`
    /// for a block that is not light.
    block_start_items: Box<[u32]>,
    /// What a call by a worked-out name needs of each function, by its
    /// index, to run it light ([`ScriptInterpreter::run_light_found_call`]):
    /// `None` for a function that is not light.
    found_entry_items: Box<[Option<FoundEntry>]>,
}

/// Where a light function's steps start, and its frame's and its
/// parameters' sizes.
#[derive(Debug, Clone, Copy)]
struct FoundEntry {
    function_start: u32,
    frame_size: u32,
    parameter_count: u32,
    required_count: u32,
    /// Where a function that keeps its call's values has how many there
    /// were; `u32::MAX` for the others.
    count_slot: u32,
}

impl FoundEntry {
    /// Whether a call with this many values has one for each parameter,
    /// or for each that needs one when the function keeps how many there
    /// were.
    #[inline(always)]
    fn takes_count(&self, argument_count: u32) -> bool {
        argument_count == self.parameter_count
            || (self.count_slot != u32::MAX
                && (self.required_count..self.parameter_count).contains(&argument_count))
    }

    /// Writes how many values the call has where the function keeps it.
    #[inline(always)]
    fn keep_count(&self, light_cells: &mut [LightCell], argument_count: u32) {
        if self.count_slot != u32::MAX
            && let Some(count_cell) = light_cells.get_mut(self.count_slot as usize)
        {
            *count_cell = LightCell::create_whole(i64::from(argument_count));
        }
    }
}

impl LightProgram {
    /// Where the steps of a light block start.
    fn find_start(&self, block_index: usize) -> Option<usize> {
        self.block_start_items
            .get(block_index)
            .filter(|&&block_start| block_start != u32::MAX)
            .map(|&block_start| block_start as usize)
    }

    /// The block a step is in, and the step's index in it.
    fn find_place(&self, step_index: usize) -> (usize, usize) {
        let (block_index, block_start) = self
            .block_start_items
            .iter()
            .enumerate()
            .filter(|&(_, &block_start)| {
                block_start != u32::MAX && block_start as usize <= step_index
            })
            .max_by_key(|&(_, &block_start)| block_start)
            .map_or((0, 0), |(block_index, &block_start)| {
                (block_index, block_start as usize)
            });
        (block_index, step_index - block_start)
    }

    fn count_bytes(&self) -> usize {
        size_of_val(&*self.light_steps)
            + size_of_val(&*self.block_start_items)
            + size_of_val(&*self.found_entry_items)
    }
}

/// A step of a light function, as [`run_light_frame`] runs it: in a
/// block's steps, at the same index as the [`RunInstruction`] it stands
/// for, so the usual loop goes on at that index when something else
/// comes. Its slots are below [`LIGHT_SLOT_COUNT`]; the indexes of steps
/// it holds are in [`LightProgram::light_steps`].
#[derive(Debug, Clone, Copy, PartialEq)]
enum LightStep {
    /// [`RunInstruction::JumpCompareNumber`], whose jump goes forward.
    JumpCompare {
        jump_mask: u8,
        variable_slot: u8,
        target_index: u32,
        right_number: i64,
    },
    /// A [`LightStep::JumpCompare`] that jumps when the number is from
    /// `low_number` to `low_number + span_size`: one comparison
    /// ([`find_jump_range`]).
    JumpInside {
        variable_slot: u8,
        target_index: u32,
        low_number: i64,
        span_size: u64,
    },
    /// A [`LightStep::JumpCompare`] that jumps when the number is not in
    /// that range (`!=`).
    JumpOutside {
        variable_slot: u8,
        target_index: u32,
        low_number: i64,
        span_size: u64,
    },
    /// A [`LightStep::JumpInside`] whose next step gives a plain value:
    /// it gives that value when it does not jump, in one step.
    JumpInsideElseGive {
        variable_slot: u8,
        target_index: u32,
        low_number: i64,
        span_size: u64,
        plain_value: LightCell,
    },
    /// A [`LightStep::JumpOutside`] whose next step gives a plain value.
    JumpOutsideElseGive {
        variable_slot: u8,
        target_index: u32,
        low_number: i64,
        span_size: u64,
        plain_value: LightCell,
    },
    /// `target = $left + <whole number>`; a `-` adds the opposite number.
    AddNumber {
        target_slot: u8,
        left_slot: u8,
        right_number: i64,
    },
    /// An [`LightStep::AddNumber`] into `sum_slot` whose sum is the only
    /// value the [`LightStep::CallLight`] just after it passes: the call,
    /// with that call's fields, follows at once.
    AddThenCall {
        sum_slot: u8,
        left_slot: u8,
        return_way: u8,
        target_slot: u8,
        give_slot: u8,
        frame_cost: u32,
        function_start: u32,
        return_index: u32,
        right_number: i64,
    },
    /// `target = $left - $right`.
    SubtractSlots {
        target_slot: u8,
        left_slot: u8,
        right_slot: u8,
    },
    /// `target = $left + $right`.
    AddSlots {
        target_slot: u8,
        left_slot: u8,
        right_slot: u8,
    },
    /// A call of a light function with a value for each parameter, each
    /// a slot or a whole number written in the script; the caller goes on
    /// at `return_index`, or gives the value at once ([`GIVE_WAY`],
    /// [`GIVE_SUM_WAY`] with `give_slot`).
    CallLight {
        return_way: u8,
        target_slot: u8,
        give_slot: u8,
        argument_count: u8,
        argument_kinds: u8,
        /// The bytes the memory limit counts for its frame.
        frame_cost: u32,
        function_start: u32,
        return_index: u32,
        argument_slots: [u32; MAX_DIRECT_ARGUMENTS],
    },
    /// [`RunInstruction::FillSlot`] of a value that holds no memory: a
    /// parameter the call gave none has its default value.
    FillDefault {
        parameter_slot: u8,
        plain_value: LightCell,
    },
    /// `return $slot;`.
    ReturnSlot { return_slot: u8 },
    /// `return <value written in the script>;` of a value that is not a
    /// string.
    ReturnPlain { plain_value: LightCell },
    /// A step that does nothing, or the rest of a call, which never runs.
    SkipStep,
}

/// A slot of a light function's frame: a value that holds no memory of
/// its own, in two words, so a frame is copied and dropped as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LightCell {
    cell_kind: u64,
    /// A whole number's bits, a float's, or 1 for `true`.
    cell_bits: u64,
}

impl LightCell {
    const NO_VALUE: LightCell = LightCell {
        cell_kind: LightCell::NO_KIND,
        cell_bits: 0,
    };
    /// What [`run_light_frame`] gives when it stopped.
    const STOP_MARK: LightCell = LightCell {
        cell_kind: LightCell::STOP_KIND,
        cell_bits: 0,
    };
    const NO_KIND: u64 = 0;
    const WHOLE_KIND: u64 = 1;
    const FLOAT_KIND: u64 = 2;
    const TRUTH_KIND: u64 = 3;
    const NULL_KIND: u64 = 4;
    const STOP_KIND: u64 = 5;

    #[inline(always)]
    fn create_whole(whole_number: i64) -> LightCell {
        LightCell {
            cell_kind: LightCell::WHOLE_KIND,
            cell_bits: whole_number as u64,
        }
    }

    #[inline(always)]
    fn find_cell(script_value: &ScriptValue) -> Option<LightCell> {
        let (cell_kind, cell_bits) = match *script_value {
            ScriptValue::IntegerNumber(whole_number) => {
                (LightCell::WHOLE_KIND, whole_number as u64)
            }
            ScriptValue::FloatNumber(float_number) => {
                (LightCell::FLOAT_KIND, float_number.to_bits())
            }
            ScriptValue::BooleanValue(truth_value) => {
                (LightCell::TRUTH_KIND, u64::from(truth_value))
            }
            ScriptValue::NullValue => (LightCell::NULL_KIND, 0),
            ScriptValue::NoValue | ScriptValue::TextString(_) | ScriptValue::ArrayItems(_) => {
                return None;
            }
        };
        Some(LightCell {
            cell_kind,
            cell_bits,
        })
    }

    #[inline(always)]
    fn create_value(self) -> ScriptValue {
        match self.cell_kind {
            LightCell::WHOLE_KIND => ScriptValue::IntegerNumber(self.cell_bits as i64),
            LightCell::FLOAT_KIND => ScriptValue::FloatNumber(f64::from_bits(self.cell_bits)),
            LightCell::TRUTH_KIND => ScriptValue::BooleanValue(self.cell_bits != 0),
            LightCell::NULL_KIND => ScriptValue::NullValue,
            _ => ScriptValue::NoValue,
        }
    }
}

/// What the light calls of one [`ScriptInterpreter::run_light_call`]
/// share: the frames handed back to the usual loop.
struct LightContext {
    /// The frames of the light calls that stopped, the innermost first.
    handed_items: Vec<HandedFrame>,
}

/// A light call's frame given to the usual loop, and where it goes on:
/// the step that stopped it for the innermost, the step after its call
/// for the others, whose `target_slot` gets the call's value.
struct HandedFrame {
    light_cells: [LightCell; LIGHT_SLOT_COUNT],
    step_index: u32,
    target_slot: u32,
}

/// How a light call ([`ScriptInterpreter::run_light_call`]) ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LightExit {
    /// It gave its value, which the caller's slot has.
    CallReturned,
    /// It did not start: the call goes the usual way.
    NotStarted,
    /// A step came that only the usual loop runs: the light calls have
    /// the usual frames and records now, and the run goes on at
    /// [`ScriptInterpreter::handed_place`].
    HandedBack,
}

/// Runs a light function's steps in `light_cells`, its frame, from
/// `start_index`, and the light calls it makes, each a call of this
/// function: the value it gives, or [`LightCell::STOP_MARK`] when a step
/// came that a light step does not do, with its frame and those of its
/// callers pushed to the handed frames, for the usual loop to go on with
/// ([`ScriptInterpreter::hand_back_light`]). `byte_room` is what the
/// frames of its calls may take: of the memory counted ahead for
/// frames, and less than every limit ([`ScriptInterpreter::run_light_call`]).
fn run_light_frame<const SLOT_COUNT: usize>(
    light_context: &mut LightContext,
    light_steps: &[LightStep],
    start_index: usize,
    light_cells: &mut [LightCell; SLOT_COUNT],
    byte_room: u64,
) -> LightCell {
    const NUMBER_KIND: u8 = ArgumentKind::WrittenNumber as u8;
    let slot_mask = const { SLOT_COUNT - 1 };
    let mut step_index = start_index;
    /// Back to the usual loop, before the step at `step_index`.
    macro_rules! hand_back {
        () => {{
            return keep_handed_frame(light_context, light_cells, step_index as u32, 0);
        }};
    }
    /// A slot's whole number, or back to the usual loop.
    macro_rules! read_whole {
        ($slot_index:expr) => {{
            let light_cell = light_cells[usize::from($slot_index) & slot_mask];
            if light_cell.cell_kind != LightCell::WHOLE_KIND {
                hand_back!()
            }
            light_cell.cell_bits as i64
        }};
    }
    /// What a caller does with the value of its call: hands its frame
    /// back when the call stopped, gives the value at once, or writes it
    /// and goes on at `return_index`.
    macro_rules! finish_call {
        ($return_cell:expr, $return_way:expr, $target_slot:expr, $give_slot:expr, $return_index:expr) => {{
            let return_cell = $return_cell;
            if return_cell.cell_kind == LightCell::STOP_KIND {
                return keep_handed_frame(
                    light_context,
                    light_cells,
                    $return_index,
                    u32::from($target_slot),
                );
            }
            if $return_way == GIVE_WAY {
                return return_cell;
            }
            if $return_way == GIVE_SUM_WAY {
                let give_cell = light_cells[usize::from($give_slot) & slot_mask];
                if return_cell.cell_kind == LightCell::WHOLE_KIND
                    && give_cell.cell_kind == LightCell::WHOLE_KIND
                    && let Some(sum_number) =
                        (return_cell.cell_bits as i64).checked_add(give_cell.cell_bits as i64)
                {
                    return LightCell::create_whole(sum_number);
                }
            }
            light_cells[usize::from($target_slot) & slot_mask] = return_cell;
            step_index = $return_index as usize;
        }};
    }
    loop {
        let Some(light_step) = light_steps.get(step_index) else {
            hand_back!()
        };
        let call_step = match light_step {
            &LightStep::JumpCompare {
                jump_mask,
                variable_slot,
                target_index,
                right_number,
            } => {
                let left_number = read_whole!(variable_slot);
                // A branch, never a conditional move: with one, the next
                // step could not start before this value is compared.
                if is_jump_taken(jump_mask, left_number, right_number) {
                    step_index = target_index as usize;
                    continue;
                }
                // Not rare, but a hint on one side is what makes it a branch.
                core::hint::cold_path();
                step_index += 1;
                continue;
            }
            &LightStep::JumpInside {
                variable_slot,
                target_index,
                low_number,
                span_size,
            } => {
                let left_number = read_whole!(variable_slot);
                if (left_number.wrapping_sub(low_number) as u64) <= span_size {
                    step_index = target_index as usize;
                    continue;
                }
                core::hint::cold_path();
                step_index += 1;
                continue;
            }
            &LightStep::JumpOutside {
                variable_slot,
                target_index,
                low_number,
                span_size,
            } => {
                let left_number = read_whole!(variable_slot);
                if (left_number.wrapping_sub(low_number) as u64) > span_size {
                    step_index = target_index as usize;
                    continue;
                }
                core::hint::cold_path();
                step_index += 1;
                continue;
            }
            &LightStep::JumpInsideElseGive {
                variable_slot,
                target_index,
                low_number,
                span_size,
                plain_value,
            } => {
                let left_number = read_whole!(variable_slot);
                if (left_number.wrapping_sub(low_number) as u64) <= span_size {
                    step_index = target_index as usize;
                    continue;
                }
                core::hint::cold_path();
                return plain_value;
            }
            &LightStep::JumpOutsideElseGive {
                variable_slot,
                target_index,
                low_number,
                span_size,
                plain_value,
            } => {
                let left_number = read_whole!(variable_slot);
                if (left_number.wrapping_sub(low_number) as u64) > span_size {
                    step_index = target_index as usize;
                    continue;
                }
                core::hint::cold_path();
                return plain_value;
            }
            &LightStep::AddNumber {
                target_slot,
                left_slot,
                right_number,
            } => {
                let Some(sum_number) = read_whole!(left_slot).checked_add(right_number) else {
                    hand_back!()
                };
                light_cells[usize::from(target_slot) & slot_mask] =
                    LightCell::create_whole(sum_number);
                step_index += 1;
                continue;
            }
            &LightStep::AddSlots {
                target_slot,
                left_slot,
                right_slot,
            } => {
                let left_number = read_whole!(left_slot);
                let Some(sum_number) = left_number.checked_add(read_whole!(right_slot)) else {
                    hand_back!()
                };
                light_cells[usize::from(target_slot) & slot_mask] =
                    LightCell::create_whole(sum_number);
                step_index += 1;
                continue;
            }
            &LightStep::SubtractSlots {
                target_slot,
                left_slot,
                right_slot,
            } => {
                let left_number = read_whole!(left_slot);
                let Some(difference_number) = left_number.checked_sub(read_whole!(right_slot))
                else {
                    hand_back!()
                };
                light_cells[usize::from(target_slot) & slot_mask] =
                    LightCell::create_whole(difference_number);
                step_index += 1;
                continue;
            }
            &LightStep::AddThenCall {
                sum_slot,
                left_slot,
                return_way,
                target_slot,
                give_slot,
                frame_cost,
                function_start,
                return_index,
                right_number,
            } => {
                let Some(sum_number) = read_whole!(left_slot).checked_add(right_number) else {
                    hand_back!()
                };
                let sum_cell = LightCell::create_whole(sum_number);
                let frame_cost = u64::from(frame_cost);
                if byte_room < frame_cost || crate::script_clock::is_time_pending() {
                    // The sum, then the call's own step. Nothing reads it
                    // after the call: it is written only here.
                    light_cells[usize::from(sum_slot) & slot_mask] = sum_cell;
                    step_index += 1;
                    hand_back!()
                }
                let mut callee_cells = [LightCell::NO_VALUE; LIGHT_CALL_SLOT_COUNT];
                callee_cells[0] = sum_cell;
                let return_cell = run_light_frame::<LIGHT_CALL_SLOT_COUNT>(
                    light_context,
                    light_steps,
                    function_start as usize,
                    &mut callee_cells,
                    byte_room - frame_cost,
                );
                finish_call!(
                    return_cell,
                    return_way,
                    target_slot,
                    give_slot,
                    return_index
                );
                continue;
            }
            call_step @ LightStep::CallLight { .. } => call_step,
            &LightStep::ReturnSlot { return_slot } => {
                let return_cell = light_cells[usize::from(return_slot) & slot_mask];
                if return_cell.cell_kind == LightCell::NO_KIND {
                    hand_back!()
                }
                return return_cell;
            }
            &LightStep::FillDefault {
                parameter_slot,
                plain_value,
            } => {
                let parameter_cell = &mut light_cells[usize::from(parameter_slot) & slot_mask];
                if parameter_cell.cell_kind == LightCell::NO_KIND {
                    *parameter_cell = plain_value;
                }
                step_index += 1;
                continue;
            }
            &LightStep::ReturnPlain { plain_value } => return plain_value,
            LightStep::SkipStep => {
                step_index += 1;
                continue;
            }
        };
        let &LightStep::CallLight {
            return_way,
            target_slot,
            give_slot,
            argument_count,
            argument_kinds,
            frame_cost,
            function_start,
            return_index,
            argument_slots,
        } = call_step
        else {
            hand_back!()
        };
        let frame_cost = u64::from(frame_cost);
        if byte_room < frame_cost || crate::script_clock::is_time_pending() {
            hand_back!()
        }
        let mut callee_cells = [LightCell::NO_VALUE; LIGHT_CALL_SLOT_COUNT];
        for argument_index in 0..usize::from(argument_count) {
            let argument_number = argument_slots[argument_index & 3];
            callee_cells[argument_index & (LIGHT_CALL_SLOT_COUNT - 1)] =
                if (argument_kinds >> (2 * argument_index)) & 3 == NUMBER_KIND {
                    LightCell::create_whole(i64::from(argument_number as i32))
                } else {
                    let argument_cell = light_cells[argument_number as usize & slot_mask];
                    if argument_cell.cell_kind == LightCell::NO_KIND {
                        hand_back!()
                    }
                    argument_cell
                };
        }
        let return_cell = run_light_frame::<LIGHT_CALL_SLOT_COUNT>(
            light_context,
            light_steps,
            function_start as usize,
            &mut callee_cells,
            byte_room - frame_cost,
        );
        finish_call!(
            return_cell,
            return_way,
            target_slot,
            give_slot,
            return_index
        );
    }
}

/// Keeps a light call's frame for the usual loop
/// ([`run_light_frame`]'s handed frames), and gives
/// [`LightCell::STOP_MARK`].
#[cold]
#[inline(never)]
fn keep_handed_frame<const SLOT_COUNT: usize>(
    light_context: &mut LightContext,
    light_cells: &[LightCell; SLOT_COUNT],
    step_index: u32,
    target_slot: u32,
) -> LightCell {
    let mut kept_cells = [LightCell::NO_VALUE; LIGHT_SLOT_COUNT];
    for (kept_cell, &light_cell) in kept_cells.iter_mut().zip(light_cells) {
        *kept_cell = light_cell;
    }
    light_context.handed_items.push(HandedFrame {
        light_cells: kept_cells,
        step_index,
        target_slot,
    });
    LightCell::STOP_MARK
}

/// The range of numbers a [`RunInstruction::JumpCompareNumber`] jumps
/// for, from the low number on for the span after it, and whether it
/// jumps outside it instead; `None` when it never jumps or always does.
fn find_jump_range(jump_mask: u8, right_number: i64) -> Option<(i64, u64, bool)> {
    // Below, equal and above: bits 0, 1 and 2.
    let (low_number, high_number, is_outside) = match jump_mask {
        0b001 => (i64::MIN, right_number.checked_sub(1)?, false),
        0b010 | 0b101 => (right_number, right_number, jump_mask == 0b101),
        0b011 => (i64::MIN, right_number, false),
        0b100 => (right_number.checked_add(1)?, i64::MAX, false),
        0b110 => (right_number, i64::MAX, false),
        _ => return None,
    };
    Some((
        low_number,
        high_number.wrapping_sub(low_number) as u64,
        is_outside,
    ))
}

/// The steps of the light functions: those whose every step is a
/// whole-number step that warns of nothing when its values are whole
/// numbers ([`LightStep`]), whose jumps go forward, whose last step is a
/// `return`, whose frame has at most [`LIGHT_SLOT_COUNT`] slots, and
/// whose calls are of light functions. Their calls run in a few steps
/// ([`ScriptInterpreter::run_light_call`]) and go back to the usual loop
/// at once when something else comes: a value that is not a whole
/// number, a warning, a limit.
fn find_light_program(
    script_program: &ScriptProgram,
    bytecode_program: &BytecodeProgram,
    run_block_items: &[Box<[RunInstruction]>],
    constant_values: &[ScriptValue],
) -> LightProgram {
    let find_slot_count = |block_index: usize| {
        bytecode_program.frame_items[bytecode_program.block_items[block_index].frame_index]
            .slot_count
    };
    // With each call's block in `function_start`, and indexes in the block.
    let mut light_block_items: Vec<Option<Vec<LightStep>>> = run_block_items
        .iter()
        .enumerate()
        .map(|(block_index, run_instruction_items)| {
            // The script's own code runs once.
            if block_index == 0 {
                return None;
            }
            // A function that keeps its call's values reads how many there
            // were, and its parameters, in a light frame too.
            let frame_layout = &bytecode_program.frame_items
                [bytecode_program.block_items[block_index].frame_index];
            let argument_layout = frame_layout
                .argument_list_slot
                .zip(frame_layout.function_index)
                .map(|(count_slot, function_index)| ArgumentLayout {
                    count_slot,
                    parameter_count: bytecode_program
                        .find_parameter_count(script_program, function_index as u32),
                });
            create_light_steps(
                run_instruction_items,
                (find_slot_count(block_index), argument_layout),
                constant_values,
            )
        })
        .collect();
    // A block that calls one that is not light is not light either.
    loop {
        let mut has_change = false;
        for block_index in 0..light_block_items.len() {
            let calls_other =
                light_block_items[block_index]
                    .as_deref()
                    .is_some_and(|light_steps| {
                        light_steps.iter().any(|light_step| match *light_step {
                            LightStep::CallLight {
                                function_start,
                                frame_cost,
                                ..
                            } => {
                                let callee_block = function_start as usize;
                                light_block_items
                                    .get(callee_block)
                                    .is_none_or(Option::is_none)
                                    || find_frame_bytes(find_slot_count(callee_block) as usize)
                                        != u64::from(frame_cost)
                            }
                            _ => false,
                        })
                    });
            if calls_other {
                light_block_items[block_index] = None;
                has_change = true;
            }
        }
        if !has_change {
            break;
        }
    }
    let mut block_start_items = vec![u32::MAX; light_block_items.len()];
    let mut step_count = 0;
    for (block_index, light_block) in light_block_items.iter().enumerate() {
        if let Some(light_steps) = light_block {
            block_start_items[block_index] = step_count as u32;
            step_count += light_steps.len();
        }
    }
    let mut light_steps = Vec::with_capacity(step_count);
    for (block_index, light_block) in light_block_items.into_iter().enumerate() {
        let Some(block_steps) = light_block else {
            continue;
        };
        let block_start = block_start_items[block_index];
        light_steps.extend(block_steps.into_iter().map(|mut light_step| {
            match &mut light_step {
                LightStep::JumpCompare { target_index, .. }
                | LightStep::JumpInside { target_index, .. }
                | LightStep::JumpOutside { target_index, .. }
                | LightStep::JumpInsideElseGive { target_index, .. }
                | LightStep::JumpOutsideElseGive { target_index, .. } => {
                    *target_index += block_start
                }
                LightStep::CallLight {
                    function_start,
                    return_index,
                    ..
                }
                | LightStep::AddThenCall {
                    function_start,
                    return_index,
                    ..
                } => {
                    *function_start = block_start_items[*function_start as usize];
                    *return_index += block_start;
                }
                _ => {}
            }
            light_step
        }));
    }
    LightProgram {
        light_steps: light_steps.into_boxed_slice(),
        block_start_items: block_start_items.into_boxed_slice(),
        found_entry_items: Box::default(),
    }
}

/// Where a function that keeps its call's values (`func_num_args`)
/// keeps how many there were, and how many parameters it has.
#[derive(Debug, Clone, Copy)]
struct ArgumentLayout {
    count_slot: u32,
    parameter_count: u32,
}

/// The [`LightStep`]s of a block whose frame has `slot_count` slots, or
/// `None` when one of its steps has none ([`find_light_program`]), with
/// the indexes of the block and, in each call's `function_start`, the
/// block it calls. The callees are looked at after.
fn create_light_steps(
    run_instruction_items: &[RunInstruction],
    (slot_count, argument_layout): (u32, Option<ArgumentLayout>),
    constant_values: &[ScriptValue],
) -> Option<Vec<LightStep>> {
    if slot_count as usize > LIGHT_SLOT_COUNT {
        return None;
    }
    let step_count = run_instruction_items.len();
    let mut light_steps = vec![LightStep::SkipStep; step_count];
    let is_slot = |slot_index: u32| slot_index < slot_count;
    // Below LIGHT_SLOT_COUNT, as every slot.
    let find_slot = |slot_index: u32| slot_index as u8;
    let mut covered_end = 0;
    for (step_index, run_instruction) in run_instruction_items.iter().enumerate() {
        // The rest of a call: it never runs.
        if step_index < covered_end {
            continue;
        }
        light_steps[step_index] = match *run_instruction {
            RunInstruction::JumpCompareNumber {
                jump_mask,
                variable_slot,
                right_number,
                target_index,
                ..
            } if is_slot(variable_slot)
                && (target_index as usize) > step_index
                && (target_index as usize) < step_count =>
            {
                LightStep::JumpCompare {
                    jump_mask,
                    variable_slot: find_slot(variable_slot),
                    target_index,
                    right_number,
                }
            }
            RunInstruction::ArithmeticConstant {
                arithmetic_operator:
                    arithmetic_operator @ (ArithmeticOperator::AddOperator
                    | ArithmeticOperator::SubtractOperator),
                target_slot,
                left_slot,
                right_number,
            } if is_slot(target_slot) && is_slot(left_slot) => LightStep::AddNumber {
                target_slot: find_slot(target_slot),
                left_slot: find_slot(left_slot),
                right_number: match arithmetic_operator {
                    ArithmeticOperator::AddOperator => right_number,
                    _ => right_number.checked_neg()?,
                },
            },
            RunInstruction::AddConstant {
                target_slot,
                left_slot,
                right_number,
                ..
            } if is_slot(target_slot) && is_slot(left_slot) => LightStep::AddNumber {
                target_slot: find_slot(target_slot),
                left_slot: find_slot(left_slot),
                right_number,
            },
            RunInstruction::AddSlots {
                target_slot,
                left_slot,
                right_slot,
            } if is_slot(target_slot) && is_slot(left_slot) && is_slot(right_slot) => {
                LightStep::AddSlots {
                    target_slot: find_slot(target_slot),
                    left_slot: find_slot(left_slot),
                    right_slot: find_slot(right_slot),
                }
            }
            RunInstruction::CallDirect {
                function_block,
                frame_size,
                argument_slots,
                argument_kinds,
                argument_count,
                parameter_count,
                kept_count_slot,
                target_slot,
                finish_index,
            } if argument_count == parameter_count
                && kept_count_slot == u32::MAX
                && u32::from(argument_count) <= frame_size
                && frame_size as usize <= LIGHT_CALL_SLOT_COUNT
                && is_slot(target_slot)
                && (finish_index as usize) >= step_index
                && (finish_index as usize) + 1 < step_count
                && (0..usize::from(argument_count)).all(|argument_index| {
                    match (argument_kinds >> (2 * argument_index)) & 3 {
                        kind_number if kind_number == ArgumentKind::FromSlot as u8 => {
                            is_slot(argument_slots[argument_index])
                        }
                        kind_number => kind_number == ArgumentKind::WrittenNumber as u8,
                    }
                }) =>
            {
                covered_end = finish_index as usize + 1;
                LightStep::CallLight {
                    return_way: GO_ON_WAY,
                    target_slot: find_slot(target_slot),
                    give_slot: 0,
                    argument_count,
                    argument_kinds,
                    frame_cost: find_frame_bytes(frame_size as usize) as u32,
                    function_start: function_block,
                    return_index: finish_index + 1,
                    argument_slots,
                }
            }
            RunInstruction::ArithmeticSlots {
                arithmetic_operator: ArithmeticOperator::SubtractOperator,
                target_slot,
                left_slot,
                right_slot,
            } if is_slot(target_slot) && is_slot(left_slot) && is_slot(right_slot) => {
                LightStep::SubtractSlots {
                    target_slot: find_slot(target_slot),
                    left_slot: find_slot(left_slot),
                    right_slot: find_slot(right_slot),
                }
            }
            // `func_num_args()`: the count the call wrote, a whole number,
            // copied by adding 0.
            RunInstruction::CountArgumentsIn { target_slot, .. }
                if let Some(argument_layout) = argument_layout
                    && is_slot(target_slot)
                    && is_slot(argument_layout.count_slot) =>
            {
                LightStep::AddNumber {
                    target_slot: find_slot(target_slot),
                    left_slot: find_slot(argument_layout.count_slot),
                    right_number: 0,
                }
            }
            // `func_get_arg(<parameter>)`: the parameter's value now; one
            // that is not a whole number goes back to the usual loop.
            RunInstruction::ReadArgumentAt {
                target_slot,
                argument_position,
                ..
            } if let Some(argument_layout) = argument_layout
                && argument_position < argument_layout.parameter_count
                && is_slot(target_slot)
                && is_slot(argument_position) =>
            {
                LightStep::AddNumber {
                    target_slot: find_slot(target_slot),
                    left_slot: find_slot(argument_position),
                    right_number: 0,
                }
            }
            RunInstruction::ReturnSlot { return_slot } if is_slot(return_slot) => {
                LightStep::ReturnSlot {
                    return_slot: find_slot(return_slot),
                }
            }
            RunInstruction::ReturnConstant {
                return_operand: ValueOperand::ConstantValue(whole_number),
            } => LightStep::ReturnPlain {
                plain_value: LightCell::create_whole(whole_number),
            },
            RunInstruction::ReturnConstant {
                return_operand: ValueOperand::ConstantItem(constant_index),
            } => LightStep::ReturnPlain {
                plain_value: LightCell::find_cell(constant_values.get(constant_index as usize)?)?,
            },
            RunInstruction::FillSlot {
                parameter_slot,
                default_operand,
            } if is_slot(parameter_slot) => LightStep::FillDefault {
                parameter_slot: find_slot(parameter_slot),
                plain_value: match default_operand {
                    ValueOperand::ConstantValue(whole_number) => {
                        LightCell::create_whole(whole_number)
                    }
                    ValueOperand::ConstantItem(constant_index) => {
                        LightCell::find_cell(constant_values.get(constant_index as usize)?)?
                    }
                    ValueOperand::SlotValue(_) => return None,
                },
            },
            RunInstruction::SkipStep => LightStep::SkipStep,
            _ => return None,
        };
    }
    // The end is never passed: a function's end gives `null` the usual way.
    if !matches!(
        light_steps.last(),
        Some(LightStep::ReturnSlot { .. } | LightStep::ReturnPlain { .. })
    ) {
        return None;
    }
    join_light_steps(&mut light_steps);
    Some(light_steps)
}

/// Joins light steps that run one after another into one: a jump goes
/// past the steps that do nothing; an addition whose sum is what the
/// call after it passes leads into it ([`LightStep::AddThenCall`]); a
/// call whose value is returned, or added to a slot and returned, gives
/// it at once ([`GIVE_WAY`], [`GIVE_SUM_WAY`]). The steps stay where they
/// are, for a jump to them and for the usual loop.
fn join_light_steps(light_steps: &mut [LightStep]) {
    let step_count = light_steps.len();
    for step_index in 0..step_count {
        match light_steps[step_index] {
            LightStep::JumpCompare { target_index, .. } => {
                let mut landing_index = target_index as usize;
                while light_steps[landing_index] == LightStep::SkipStep
                    && landing_index + 1 < step_count
                {
                    landing_index += 1;
                }
                if let LightStep::JumpCompare {
                    jump_mask,
                    variable_slot,
                    right_number,
                    ..
                } = light_steps[step_index]
                {
                    let target_index = landing_index as u32;
                    let given_value = match light_steps.get(step_index + 1) {
                        Some(&LightStep::ReturnPlain { plain_value })
                            if landing_index != step_index + 1 =>
                        {
                            Some(plain_value)
                        }
                        _ => None,
                    };
                    light_steps[step_index] = match find_jump_range(jump_mask, right_number) {
                        Some((low_number, span_size, false))
                            if let Some(plain_value) = given_value =>
                        {
                            LightStep::JumpInsideElseGive {
                                variable_slot,
                                target_index,
                                low_number,
                                span_size,
                                plain_value,
                            }
                        }
                        Some((low_number, span_size, true))
                            if let Some(plain_value) = given_value =>
                        {
                            LightStep::JumpOutsideElseGive {
                                variable_slot,
                                target_index,
                                low_number,
                                span_size,
                                plain_value,
                            }
                        }
                        Some((low_number, span_size, false)) => LightStep::JumpInside {
                            variable_slot,
                            target_index,
                            low_number,
                            span_size,
                        },
                        Some((low_number, span_size, true)) => LightStep::JumpOutside {
                            variable_slot,
                            target_index,
                            low_number,
                            span_size,
                        },
                        None => LightStep::JumpCompare {
                            jump_mask,
                            variable_slot,
                            target_index,
                            right_number,
                        },
                    };
                }
            }
            LightStep::CallLight {
                target_slot,
                return_index,
                ..
            } => {
                let return_index = return_index as usize;
                let (return_way, give_slot) = match light_steps[return_index] {
                    LightStep::ReturnSlot { return_slot } if return_slot == target_slot => {
                        (GIVE_WAY, 0)
                    }
                    LightStep::AddSlots {
                        target_slot: sum_slot,
                        left_slot,
                        right_slot,
                    } if (left_slot == target_slot) != (right_slot == target_slot)
                        && light_steps.get(return_index + 1)
                            == Some(&LightStep::ReturnSlot {
                                return_slot: sum_slot,
                            }) =>
                    {
                        let give_slot = if left_slot == target_slot {
                            right_slot
                        } else {
                            left_slot
                        };
                        (GIVE_SUM_WAY, give_slot)
                    }
                    _ => (GO_ON_WAY, 0),
                };
                if let LightStep::CallLight {
                    return_way: kept_way,
                    give_slot: kept_slot,
                    ..
                } = &mut light_steps[step_index]
                {
                    *kept_way = return_way;
                    *kept_slot = give_slot;
                }
            }
            _ => {}
        }
    }
    // Once each call's way is known.
    for step_index in 0..step_count.saturating_sub(1) {
        if let LightStep::AddNumber {
            target_slot: sum_slot,
            left_slot,
            right_number,
        } = light_steps[step_index]
            && let LightStep::CallLight {
                return_way,
                target_slot,
                give_slot,
                argument_count: 1,
                argument_kinds: 0,
                frame_cost,
                function_start,
                return_index,
                argument_slots,
            } = light_steps[step_index + 1]
            && argument_slots[0] == u32::from(sum_slot)
        {
            light_steps[step_index] = LightStep::AddThenCall {
                sum_slot,
                left_slot,
                return_way,
                target_slot,
                give_slot,
                frame_cost,
                function_start,
                return_index,
                right_number,
            };
        }
    }
}

/// Each [`RunInstruction::CallDirect`] of a light function with a value
/// for each parameter becomes a [`RunInstruction::CallLight`].
fn mark_light_calls(
    run_instruction_items: &mut [RunInstruction],
    light_program: &LightProgram,
    bytecode_program: &BytecodeProgram,
) {
    for run_instruction in run_instruction_items {
        if let RunInstruction::CallDirect {
            function_block,
            frame_size,
            argument_slots,
            argument_kinds,
            argument_count,
            parameter_count,
            kept_count_slot,
            target_slot,
            finish_index,
        } = *run_instruction
            && (argument_count == parameter_count && kept_count_slot == u32::MAX
                || argument_count >= parameter_count
                    && (kept_count_slot as usize) < LIGHT_SLOT_COUNT)
            && light_program.find_start(function_block as usize).is_some()
            && bytecode_program.frame_items
                [bytecode_program.block_items[function_block as usize].frame_index]
                .slot_count
                == frame_size
        {
            *run_instruction = RunInstruction::CallLight {
                function_block,
                frame_size,
                argument_slots,
                argument_kinds,
                argument_count,
                parameter_count,
                kept_count_slot: u8::try_from(kept_count_slot).unwrap_or(u8::MAX),
                target_slot,
                finish_index,
                function_start: light_program
                    .find_start(function_block as usize)
                    .unwrap_or_default() as u32,
            };
        }
    }
}

/// The steps of a block whose frame has `variable_count` variables, in
/// the body of `running_function`, if any.
#[inline(never)]
fn create_run_block(
    code_block: &CodeBlock,
    inline_site_items: &[InlineSite],
    (variable_count, running_function): (u32, Option<usize>),
    direct_call_items: &[Option<DirectCall>],
    joined_range: Range<usize>,
) -> Box<[RunInstruction]> {
    let instruction_items = &code_block.instruction_items;
    // A temporary value more than one instruction reads (the subject of a
    // `switch` or a `match`), or one and a stack trace, stays when a step
    // joins the first of them.
    let mut read_counts: Vec<u8> = Vec::new();
    for instruction_index in joined_range.clone() {
        let read_slots = list_operands(instruction_items[instruction_index])
            .into_iter()
            .filter_map(|value_operand| match value_operand {
                Some(ValueOperand::SlotValue(slot_index)) => Some(slot_index),
                _ => None,
            });
        let shown_slots = list_shown_slots(code_block, inline_site_items, instruction_index);
        for slot_index in read_slots.chain(shown_slots) {
            if let Some(count_index) = slot_index.checked_sub(variable_count) {
                let count_index = count_index as usize;
                if count_index >= read_counts.len() {
                    read_counts.resize(count_index + 1, 0);
                }
                read_counts[count_index] = read_counts[count_index].saturating_add(1);
            }
        }
    }
    let is_read_again = |target_slot: u32| {
        target_slot < variable_count
            || read_counts
                .get((target_slot - variable_count) as usize)
                .is_some_and(|&read_count| read_count > 1)
    };
    let mut run_instruction_items: Vec<RunInstruction> = instruction_items
        .iter()
        .enumerate()
        .map(
            |(instruction_index, &code_instruction)| match code_instruction {
                CodeInstruction::CopyValue {
                    target_slot,
                    source_operand: ValueOperand::ConstantValue(copied_number),
                } => RunInstruction::CopyNumber {
                    target_slot,
                    copied_number,
                    next_index: instruction_index as u32 + 1,
                },
                _ => create_run_instruction(code_instruction),
            },
        )
        .collect();
    // A call of one of nphp's own functions named in the script: the
    // step that writes its number is the last to write its slot, which
    // the call alone reads.
    for (call_index, &code_instruction) in instruction_items.iter().enumerate() {
        if let CodeInstruction::CallFound {
            target_slot,
            callee_slot,
            argument_slot,
            argument_count,
        } = code_instruction
            && let Some(written_index) =
                instruction_items[..call_index]
                    .iter()
                    .rposition(|&earlier_instruction| {
                        matches!(
                            earlier_instruction,
                            CodeInstruction::CopyValue { target_slot, .. }
                                | CodeInstruction::FindFunction { target_slot, .. }
                                if target_slot == callee_slot
                        ) || crate::script_bytecode::find_written_slot(earlier_instruction)
                            == Some(callee_slot)
                    })
            && let CodeInstruction::CopyValue {
                source_operand: ValueOperand::ConstantValue(own_number),
                ..
            } = instruction_items[written_index]
            && own_number < 0
            && !matches!(
                own_number,
                USER_CALL_FUNCTION | ARRAY_CALL_FUNCTION | SPREAD_CALL | SPREAD_ARRAY_CALL
            )
        {
            run_instruction_items[call_index] = match (own_number, argument_count) {
                (GET_HANDLER_FUNCTION, 0) => RunInstruction::ReadHandlerInto { target_slot },
                (RESTORE_HANDLER_FUNCTION, 0) => RunInstruction::RestoreHandlerInto { target_slot },
                _ => RunInstruction::CallOwnSlots {
                    target_slot,
                    callee_slot,
                    argument_slot,
                    argument_count,
                },
            };
        }
    }
    // A call whose values are slots: the whole call in one step. When
    // they are passed one after the other, at its StartCall, and the
    // PassArgument and FinishCall stay, to explain a failure; nothing
    // jumps to them. When values are worked out between, at its
    // FinishCall, and the StartCall and PassArguments do nothing. For a
    // function that a run may not declare, the StartCall is a check.
    let has_direct_calls = direct_call_items.iter().any(Option::is_some);
    for (finish_index, code_instruction) in instruction_items.iter().enumerate() {
        if !has_direct_calls {
            break;
        }
        if let &CodeInstruction::FinishCall { function_index, .. } = code_instruction
            && let Some(direct_call) = direct_call_items[function_index as usize]
            && let Some(found_call) =
                find_direct_call(instruction_items, finish_index, direct_call, variable_count)
        {
            // A function that runs is on: its calls of itself look no more,
            // nor do those that a look at the switch comes just before.
            let is_looked_at = matches!(
                found_call.start_index.checked_sub(1).map(|look_index| instruction_items[look_index]),
                Some(CodeInstruction::JumpUnlessDeclared { function_index: looked_index, .. })
                    if looked_index == function_index
            );
            let start_step = if direct_call.is_on_from_start
                || is_looked_at
                || running_function == Some(function_index as usize)
            {
                RunInstruction::SkipStep
            } else {
                RunInstruction::GeneralStep(CodeInstruction::CheckDeclared { function_index })
            };
            if found_call.is_worked_out {
                run_instruction_items[found_call.start_index] = start_step;
                for (argument_index, &pass_index) in found_call.pass_indexes
                    [..found_call.pass_count]
                    .iter()
                    .enumerate()
                {
                    run_instruction_items[pass_index] = match instruction_items[pass_index] {
                        CodeInstruction::PassArgument {
                            argument_operand: ValueOperand::SlotValue(slot_index),
                            ..
                        } if found_call.checked_mask & (1 << argument_index) != 0 => {
                            RunInstruction::CheckArgument { slot_index }
                        }
                        _ => RunInstruction::SkipStep,
                    };
                }
                // The call also stands at the first of the steps that do
                // nothing just before its FinishCall: what runs reaches
                // it there, and a jump to one of the others still finds
                // it at the FinishCall.
                let mut call_index = finish_index;
                while call_index > found_call.start_index + 1
                    && run_instruction_items[call_index - 1] == RunInstruction::SkipStep
                {
                    call_index -= 1;
                }
                run_instruction_items[call_index] = found_call.direct_instruction;
                run_instruction_items[finish_index] = found_call.direct_instruction;
            } else if start_step == RunInstruction::SkipStep {
                run_instruction_items[found_call.start_index] = found_call.direct_instruction;
            } else {
                // The step after it is of the same call, which a check
                // that fails never reaches.
                run_instruction_items[found_call.start_index] = start_step;
                run_instruction_items[found_call.start_index + 1] = found_call.direct_instruction;
            }
        }
    }
    // Nothing else joins where each instruction runs once.
    if joined_range.is_empty() {
        return run_instruction_items.into();
    }
    let pair_range = joined_range.start.max(1)..joined_range.end;
    // `$name++` just before `$name < <whole number>` (the end of a
    // `for`): both in one step. The jump stays where it is, for the jump
    // into the loop's test.
    for instruction_index in pair_range.clone() {
        if let (
            CodeInstruction::StepSlot {
                variable_slot,
                step_direction: StepDirection::StepUp,
            },
            CodeInstruction::JumpIfLess {
                left_operand: ValueOperand::SlotValue(left_slot),
                right_operand: ValueOperand::ConstantValue(limit_value),
                target_index,
            },
        ) = (
            instruction_items[instruction_index - 1],
            instruction_items[instruction_index],
        ) && left_slot == variable_slot
        {
            run_instruction_items[instruction_index - 1] = RunInstruction::IncrementJumpIfBelow {
                variable_slot,
                limit_value,
                target_index,
                compare_index: instruction_index as u32,
                turns_numbers: false,
            };
        }
    }
    // The same up to a variable (`$i < $count`).
    for instruction_index in pair_range.clone() {
        if let (
            CodeInstruction::StepSlot {
                variable_slot,
                step_direction: StepDirection::StepUp,
            },
            RunInstruction::JumpCompareSlots {
                jump_mask,
                left_slot,
                right_slot,
                target_index,
                ..
            },
        ) = (
            instruction_items[instruction_index - 1],
            run_instruction_items[instruction_index],
        ) && left_slot == variable_slot
            && jump_mask == create_jump_mask(ComparisonOperator::IsLess, true)
        {
            run_instruction_items[instruction_index - 1] = RunInstruction::IncrementJumpSlots {
                variable_slot,
                limit_slot: right_slot,
                target_index,
                compare_index: instruction_index as u32,
                turns_numbers: false,
            };
        }
    }
    // A jump to the end of a loop: the end itself, which saves a step
    // (the end of an `if` inside a `while`). From the last step back, so
    // a jump to such a jump (an `if` that ends where another does) gets
    // the end too.
    for instruction_index in joined_range.clone().rev() {
        if let RunInstruction::JumpAlways { target_index } =
            run_instruction_items[instruction_index]
            && let Some(
                &loop_end @ (RunInstruction::IncrementJumpIfBelow { .. }
                | RunInstruction::IncrementJumpSlots { .. }),
            ) = run_instruction_items.get(target_index as usize)
        {
            run_instruction_items[instruction_index] = loop_end;
        }
    }
    // `$a % <n>` into a slot, then a comparison of that slot with a whole
    // number and a jump: both in one step.
    for instruction_index in pair_range.clone() {
        if let (
            RunInstruction::ModuloNumber {
                target_slot,
                left_slot,
                divisor_number,
                divisor_magic,
            },
            RunInstruction::JumpCompareNumber {
                jump_mask,
                variable_slot,
                right_number,
                target_index,
                ..
            },
        ) = (
            run_instruction_items[instruction_index - 1],
            run_instruction_items[instruction_index],
        ) && variable_slot == target_slot
        {
            run_instruction_items[instruction_index - 1] = RunInstruction::ModuloCompareJump {
                target_slot,
                left_slot,
                divisor_number,
                divisor_magic,
                jump_mask,
                right_number,
                target_index,
                keeps_remainder: is_read_again(target_slot),
            };
        }
    }
    // The same with a jump on the remainder itself (`$a % <n> ? ... : ...`):
    // it is compared with 0. A `?:` copies it just after that jump, so it
    // is kept then.
    for instruction_index in pair_range.clone() {
        if let (
            RunInstruction::ModuloNumber {
                target_slot,
                left_slot,
                divisor_number,
                divisor_magic,
            },
            RunInstruction::JumpIfSlot {
                condition_slot,
                jump_when,
                target_index,
            },
        ) = (
            run_instruction_items[instruction_index - 1],
            run_instruction_items[instruction_index],
        ) && condition_slot == target_slot
        {
            let is_read_after = matches!(
                run_instruction_items.get(instruction_index + 1),
                Some(RunInstruction::CopySlot { source_slot, .. }) if *source_slot == target_slot
            );
            run_instruction_items[instruction_index - 1] = RunInstruction::ModuloCompareJump {
                target_slot,
                left_slot,
                divisor_number,
                divisor_magic,
                jump_mask: create_jump_mask(ComparisonOperator::NotEqual, jump_when),
                right_number: 0,
                target_index,
                keeps_remainder: target_slot < variable_count || is_read_after,
            };
        }
    }
    // `$a = $b % <n>`, then `$a % <m>` compared and a jump: both in one
    // step. A jump to the second still finds it.
    for instruction_index in pair_range.clone() {
        if let (
            RunInstruction::ModuloNumber {
                target_slot,
                left_slot,
                divisor_number,
                divisor_magic,
            },
            RunInstruction::ModuloCompareJump {
                left_slot: second_left,
                divisor_number: second_divisor,
                divisor_magic: second_magic,
                jump_mask,
                right_number,
                target_index,
                keeps_remainder: false,
                ..
            },
        ) = (
            run_instruction_items[instruction_index - 1],
            run_instruction_items[instruction_index],
        ) && second_left == target_slot
            && target_slot < variable_count
        {
            run_instruction_items[instruction_index - 1] = RunInstruction::ModuloTwiceJump {
                target_slot,
                left_slot,
                divisor_number,
                divisor_magic,
                second_divisor,
                second_magic,
                jump_mask,
                right_number,
                target_index,
            };
        }
    }
    add_loop_end_steps(&mut run_instruction_items, &joined_range);
    // A comparison whose jump goes to the end of a loop: that end in the
    // same step.
    for instruction_index in joined_range.clone() {
        if let RunInstruction::JumpCompareNumber {
            comparison_operator,
            jump_when,
            jump_mask,
            variable_slot,
            right_number,
            target_index,
        } = run_instruction_items[instruction_index]
            && let Some(&RunInstruction::IncrementJumpIfBelow {
                variable_slot: loop_slot,
                limit_value,
                target_index: loop_start_index,
                ..
            }) = run_instruction_items.get(target_index as usize)
        {
            run_instruction_items[instruction_index] = RunInstruction::JumpCompareLoopEnd {
                comparison_operator,
                jump_when,
                jump_mask,
                variable_slot,
                right_number,
                loop_end_index: target_index,
                loop_slot,
                limit_value,
                loop_start_index,
            };
        }
    }
    // A copy, then a jump (the end of a `? :` or a `??`): both at once.
    for instruction_index in pair_range.clone() {
        let RunInstruction::JumpAlways { target_index } = run_instruction_items[instruction_index]
        else {
            continue;
        };
        match &mut run_instruction_items[instruction_index - 1] {
            RunInstruction::CopyNumber { next_index, .. } => *next_index = target_index,
            copy_instruction @ RunInstruction::CopySlot { .. } => {
                if let RunInstruction::CopySlot {
                    target_slot,
                    source_slot,
                } = *copy_instruction
                {
                    *copy_instruction = RunInstruction::CopySlotJump {
                        target_slot,
                        source_slot,
                        target_index,
                    };
                }
            }
            _ => {}
        }
    }
    add_choice_steps(&mut run_instruction_items, &joined_range);
    add_present_steps(&mut run_instruction_items, &joined_range);
    add_joined_steps(&mut run_instruction_items, &joined_range);
    add_empty_loops(&mut run_instruction_items, &joined_range);
    join_arithmetic_pairs(&mut run_instruction_items, &joined_range, is_read_again);
    join_named_reads(&mut run_instruction_items, &joined_range, is_read_again);
    join_global_additions(&mut run_instruction_items, &joined_range, |counted_slot| {
        let count_index = counted_slot.checked_sub(variable_count)? as usize;
        Some(read_counts.get(count_index).copied().unwrap_or(0))
    });
    join_scope_uses(&mut run_instruction_items, &joined_range, variable_count);
    join_named_finds(&mut run_instruction_items, &joined_range, is_read_again);
    join_named_checks(&mut run_instruction_items, &joined_range, is_read_again);
    join_constant_reads(&mut run_instruction_items, &joined_range, is_read_again);
    join_present_reads(&mut run_instruction_items, &joined_range, is_read_again);
    join_additions(&mut run_instruction_items, &joined_range, is_read_again);
    join_text_compares(&mut run_instruction_items, &joined_range, is_read_again);
    join_addition_pairs(&mut run_instruction_items, &joined_range);
    join_found_calls(&mut run_instruction_items, &joined_range);
    add_loop_entries(&mut run_instruction_items, &joined_range);
    enter_loops_at_once(&mut run_instruction_items);
    run_instruction_items.into()
}

/// The bit of `null` in [`find_kind_bit`].
const NULL_KIND_BIT: u8 = 1;

/// A bit for a value's kind; 0 for no value.
#[inline(always)]
fn find_kind_bit(script_value: &ScriptValue) -> u8 {
    match script_value {
        ScriptValue::NoValue => 0,
        ScriptValue::NullValue => NULL_KIND_BIT,
        ScriptValue::BooleanValue(_) => 1 << 1,
        ScriptValue::IntegerNumber(_) => 1 << 2,
        ScriptValue::FloatNumber(_) => 1 << 3,
        ScriptValue::TextString(_) => 1 << 4,
        ScriptValue::ArrayItems(_) => 1 << 5,
    }
}

/// Adds a block's [`WholeCastPlace`]s: each `(int)` of a string made just
/// before from a whole number, into a temporary slot that only the cast
/// reads ([`find_once_read_texts`], [`find_whole_cast`]). The steps stay
/// as they are for the interpreter's loop: a step of its own there laid
/// the loop's code out anew, and `echo-values` of epics 15 and 16, which
/// have no cast, took 4 to 6% longer.
fn list_whole_casts(
    whole_cast_places: &mut Vec<WholeCastPlace>,
    block_index: usize,
    bytecode_program: &BytecodeProgram,
    variable_count: u32,
    joined_range: &Range<usize>,
) {
    let code_block = &bytecode_program.block_items[block_index];
    let once_read_items = find_once_read_texts(
        code_block,
        &bytecode_program.inline_site_items,
        variable_count,
    );
    let text_range = joined_range.start..joined_range.end.saturating_sub(1);
    for text_index in text_range {
        if once_read_items.get(text_index) == Some(&true)
            && let Some(whole_cast) = find_whole_cast(
                &code_block.instruction_items,
                &bytecode_program.constant_items,
                text_index,
            )
            && let Some(whole_place) =
                WholeCastPlace::create_place(block_index, text_index, whole_cast)
        {
            whole_cast_places.push(whole_place);
        }
    }
}

/// A string joined and then only compared with a constant string
/// ([`RunInstruction::JumpJoinedText`]): both in one step. The comparison
/// stays after it, for a join of other values.
fn join_text_compares(
    run_instruction_items: &mut [RunInstruction],
    joined_range: &Range<usize>,
    is_read_again: impl Fn(u32) -> bool,
) {
    for join_index in joined_range.start..joined_range.end.saturating_sub(1) {
        if let (
            RunInstruction::JoinTextSlot {
                target_slot,
                constant_index,
                right_slot,
            },
            RunInstruction::JumpCompareText {
                comparison_operator,
                jump_when,
                left_slot,
                constant_index: compared_index,
                target_index,
            },
        ) = (
            run_instruction_items[join_index],
            run_instruction_items[join_index + 1],
        ) && left_slot == target_slot
            && target_slot != right_slot
            && !is_read_again(target_slot)
        {
            run_instruction_items[join_index] = RunInstruction::JumpJoinedText {
                comparison_operator,
                jump_when,
                prefix_index: constant_index,
                right_slot,
                compared_index,
                target_index,
            };
        }
    }
}

/// Two additions of a whole number in a row ([`RunInstruction::AddTwice`]).
/// A pair takes the first two of three in a row; the third may start the
/// next pair.
/// The copy of a call's one value just before a call by a worked-out
/// name ([`RunInstruction::CopyThenCallFound`]): a light function runs in
/// one step, not two. The call stays, for the copy's slower way.
fn join_found_calls(run_instruction_items: &mut [RunInstruction], joined_range: &Range<usize>) {
    for copy_index in joined_range.start..joined_range.end.saturating_sub(1) {
        if let (
            RunInstruction::CopySlot {
                target_slot: argument_slot,
                source_slot,
            },
            RunInstruction::CallFoundSlots {
                target_slot,
                callee_slot,
                argument_slot: call_argument_slot,
                argument_count: 1,
                ..
            },
        ) = (
            run_instruction_items[copy_index],
            run_instruction_items[copy_index + 1],
        ) && call_argument_slot == argument_slot
        {
            run_instruction_items[copy_index] = RunInstruction::CopyThenCallFound {
                source_slot,
                argument_slot,
                target_slot,
                callee_slot,
                turns_numbers: false,
            };
        }
    }
}

fn join_addition_pairs(run_instruction_items: &mut [RunInstruction], joined_range: &Range<usize>) {
    let mut first_index = joined_range.start;
    while first_index + 1 < joined_range.end {
        if let (Some((first_slot, first_number)), Some((second_slot, second_number))) = (
            find_added_number(&run_instruction_items[first_index]),
            find_added_number(&run_instruction_items[first_index + 1]),
        ) {
            run_instruction_items[first_index] = RunInstruction::AddTwice {
                first_slot,
                first_number,
                second_slot,
                second_number,
            };
            first_index += 2;
        } else {
            first_index += 1;
        }
    }
}

/// A jump to the test at the end of a loop whose body starts just after
/// the jump, which is how a `while` starts: the test in its place
/// ([`RunInstruction::EnterLoop`]), so going in takes one step, not two.
fn add_loop_entries(run_instruction_items: &mut [RunInstruction], joined_range: &Range<usize>) {
    for jump_index in joined_range.clone() {
        let RunInstruction::JumpAlways { target_index } = run_instruction_items[jump_index] else {
            continue;
        };
        let body_index = jump_index as u32 + 1;
        // The test, and whether its jump goes into the body.
        let loop_test = match run_instruction_items.get(target_index as usize) {
            Some(&RunInstruction::JumpLoopEnd {
                compare_test,
                left_slot,
                right_value,
                then_step: SmallStep::OtherSteps,
                else_index,
                ..
            }) if else_index == body_index => Some((compare_test, left_slot, right_value)),
            test_step => CompareParts::find_compare(test_step)
                .filter(|compare_parts| compare_parts.target_index == body_index)
                .map(|compare_parts| {
                    (
                        compare_parts.compare_test,
                        compare_parts.left_slot,
                        compare_parts.right_value,
                    )
                }),
        };
        if let Some((compare_test, left_slot, right_value)) = loop_test
            && !matches!(right_value, ComparedValue::ConstantText(_))
            && target_index > body_index
        {
            run_instruction_items[jump_index] = RunInstruction::EnterLoop {
                compare_test,
                left_slot,
                right_value,
                test_index: target_index,
            };
        }
    }
}

/// `$name = <number>;` and then the jump to the test of its loop,
/// `$name < <number>` (the start of a `for` or a `while`): the test is
/// known when reading, so the copy goes on where the test would.
fn enter_loops_at_once(run_instruction_items: &mut [RunInstruction]) {
    for item_index in 0..run_instruction_items.len() {
        let RunInstruction::CopyNumber {
            target_slot,
            copied_number,
            next_index,
        } = run_instruction_items[item_index]
        else {
            continue;
        };
        if let Some(&RunInstruction::JumpIfBelow {
            variable_slot,
            limit_value,
            target_index,
        }) = run_instruction_items.get(next_index as usize)
            && variable_slot == target_slot
            && next_index as usize != item_index
        {
            let entered_index = if copied_number < limit_value {
                target_index
            } else {
                next_index + 1
            };
            if let RunInstruction::CopyNumber { next_index, .. } =
                &mut run_instruction_items[item_index]
            {
                *next_index = entered_index;
            }
        }
    }
}

/// A comparison and its jump, as the steps that join it take it.
#[derive(Clone, Copy)]
struct CompareParts {
    compare_test: CompareTest,
    left_slot: u32,
    right_value: ComparedValue,
    target_index: u32,
}

impl CompareParts {
    fn find_compare(run_instruction: Option<&RunInstruction>) -> Option<CompareParts> {
        let create_test = |comparison_operator, jump_when: bool| CompareTest {
            comparison_operator,
            jump_mask: create_jump_mask(comparison_operator, jump_when)
                | if jump_when { JUMP_WHEN_BIT } else { 0 },
        };
        match *run_instruction? {
            RunInstruction::JumpCompareSlots {
                comparison_operator,
                jump_when,
                left_slot,
                right_slot,
                target_index,
                ..
            } => Some(CompareParts {
                compare_test: create_test(comparison_operator, jump_when),
                left_slot,
                right_value: ComparedValue::SlotValue(right_slot),
                target_index,
            }),
            RunInstruction::JumpCompareNumber {
                comparison_operator,
                jump_when,
                variable_slot,
                right_number,
                target_index,
                ..
            } => Some(CompareParts {
                compare_test: create_test(comparison_operator, jump_when),
                left_slot: variable_slot,
                right_value: ComparedValue::WholeNumber(i32::try_from(right_number).ok()?),
                target_index,
            }),
            RunInstruction::JumpCompareText {
                comparison_operator,
                jump_when,
                left_slot,
                constant_index,
                target_index,
            } => Some(CompareParts {
                compare_test: create_test(comparison_operator, jump_when),
                left_slot,
                right_value: ComparedValue::ConstantText(constant_index),
                target_index,
            }),
            _ => None,
        }
    }
}

/// Comparisons that are the last `if` of a loop: the loop's end in the same
/// step, with what the `if` and its `else` do when each is one small step.
/// Then two comparisons joined by `&&` or `||`. The steps after them stay.
fn add_loop_end_steps(run_instruction_items: &mut [RunInstruction], joined_range: &Range<usize>) {
    // The steps as they were, once one is joined.
    let mut kept_items: Option<Vec<RunInstruction>> = None;
    for test_index in joined_range.clone() {
        let single_items = kept_items.as_deref().unwrap_or(run_instruction_items);
        let Some(first_compare) = CompareParts::find_compare(single_items.get(test_index)) else {
            continue;
        };
        let joined_instruction = match CompareParts::find_compare(single_items.get(test_index + 1))
        {
            Some(second_compare) => {
                join_two_compares(single_items, test_index, first_compare, second_compare)
            }
            None => None,
        };
        if let Some(joined_instruction) =
            joined_instruction.or_else(|| join_loop_end(single_items, test_index, first_compare))
        {
            if kept_items.is_none() {
                kept_items = Some(run_instruction_items.to_vec());
            }
            run_instruction_items[test_index] = joined_instruction;
        }
    }
}

/// The comparison at `test_index` with the end of its loop, when it is the
/// last `if` there.
fn join_loop_end(
    single_items: &[RunInstruction],
    test_index: usize,
    first_compare: CompareParts,
) -> Option<RunInstruction> {
    let else_index = first_compare.target_index as usize;
    // A loop of one `if` whose end adds to another variable too.
    if else_index == test_index + 2
        && let Some(turning_end) =
            LoopEnd::find_turning_end(join_two_additions(single_items, else_index).as_ref())
        && turning_end.loop_end.start_index as usize == test_index
        && !turning_end.loop_end.loop_limit.is_short_loop()
        && let then_step = SmallStep::find_small_step(
            &single_items[test_index + 1],
            turning_end.loop_end.list_loop_slots(),
        )
        && then_step != SmallStep::OtherSteps
    {
        return Some(RunInstruction::JumpLoopEnd {
            compare_test: first_compare.compare_test,
            is_turning: true,
            left_slot: first_compare.left_slot,
            right_value: first_compare.right_value,
            then_step,
            else_step: SmallStep::NoStep,
            else_index: first_compare.target_index,
            loop_end_index: first_compare.target_index,
        });
    }
    let (loop_end_index, then_count) =
        if LoopEnd::find_loop_end(single_items.get(else_index)).is_some() {
            (else_index, 1)
        } else {
            // An `else` of one step, or one step between the `if` and the end.
            (else_index + 1, 2)
        };
    let loop_end = LoopEnd::find_loop_end(single_items.get(loop_end_index))?;
    let loop_slots = loop_end.list_loop_slots();
    let else_step = match then_count {
        1 => SmallStep::NoStep,
        _ => SmallStep::find_small_step(single_items.get(else_index)?, loop_slots),
    };
    // With an `else`, the `if` ends in a jump to the loop's end, which is a
    // copy of that end by now.
    let is_whole_if = else_index == test_index + 1 + then_count
        && (then_count == 1 || single_items[else_index - 1] == single_items[loop_end_index]);
    let then_step = if is_whole_if {
        SmallStep::find_small_step(&single_items[test_index + 1], loop_slots)
    } else {
        SmallStep::OtherSteps
    };
    if else_step == SmallStep::OtherSteps
        // This one has a step of its own ([`RunInstruction::JumpCompareLoopEnd`]).
        || (matches!(first_compare.right_value, ComparedValue::WholeNumber(_))
            && (then_step, else_step) == (SmallStep::OtherSteps, SmallStep::NoStep))
    {
        return None;
    }
    Some(RunInstruction::JumpLoopEnd {
        compare_test: first_compare.compare_test,
        is_turning: loop_end.start_index as usize == test_index
            && then_step != SmallStep::OtherSteps
            && !loop_end.loop_limit.is_short_loop(),
        left_slot: first_compare.left_slot,
        right_value: first_compare.right_value,
        then_step,
        else_step,
        else_index: first_compare.target_index,
        loop_end_index: loop_end_index as u32,
    })
}

/// Two comparisons, one after the other, that are one condition: both jump
/// past the `if` (`&&`), or the first one into it (`||`).
fn join_two_compares(
    single_items: &[RunInstruction],
    test_index: usize,
    first_compare: CompareParts,
    second_compare: CompareParts,
) -> Option<RunInstruction> {
    let target_index = second_compare.target_index;
    let is_either = first_compare.target_index as usize == test_index + 2;
    if !is_either && first_compare.target_index != target_index {
        return None;
    }
    let CompareParts {
        compare_test: first_test,
        left_slot: first_left,
        right_value: first_right,
        ..
    } = first_compare;
    let CompareParts {
        compare_test: second_test,
        left_slot: second_left,
        right_value: second_right,
        ..
    } = second_compare;
    // A loop that is nothing else turns inside its step.
    if target_index as usize == test_index + 3
        && let Some(loop_end) = LoopEnd::find_loop_end(single_items.get(target_index as usize))
        && loop_end.start_index as usize == test_index
        && let then_step =
            SmallStep::find_small_step(&single_items[test_index + 2], loop_end.list_loop_slots())
        && then_step != SmallStep::OtherSteps
    {
        return Some(RunInstruction::JumpTwiceLoopEnd {
            first_test,
            second_test,
            is_either,
            first_left,
            first_right,
            second_left,
            second_right,
            then_step,
            loop_end_index: target_index,
        });
    }
    Some(RunInstruction::JumpTwice {
        first_test,
        second_test,
        is_either,
        first_left,
        first_right,
        second_left,
        second_right,
        target_index,
    })
}

/// The end of a loop just after two additions, or after one when it adds to
/// the loop's number itself, at `test_index`: the variable it tests, the
/// limit, where it jumps and where the run goes on.
fn find_loop_test(
    run_instruction: &RunInstruction,
    test_index: usize,
) -> Option<(u32, LoopLimit, u32, u32)> {
    match *run_instruction {
        RunInstruction::JumpIfBelow {
            variable_slot,
            limit_value,
            target_index,
        } => Some((
            variable_slot,
            LoopLimit::create_number(limit_value),
            target_index,
            test_index as u32 + 1,
        )),
        RunInstruction::JumpCompareSlots {
            jump_mask,
            left_slot,
            right_slot,
            target_index,
            ..
        } if jump_mask == create_jump_mask(ComparisonOperator::IsLess, true) => Some((
            left_slot,
            LoopLimit::SlotLimit(right_slot),
            target_index,
            test_index as u32 + 1,
        )),
        _ => None,
    }
}

/// The sum of these slots, from the first on, when they are whole numbers
/// and floats. Kept out of the loop, which would hold its own state on
/// the stack for it.
#[inline(never)]
fn add_slot_numbers(slot_cells: &[ScriptValue], slot_items: &[u32]) -> Option<NumberValue> {
    let mut slot_iterator = slot_items.iter();
    let mut whole_sum = 0i64;
    // A float, or a sum that no longer fits 64 bits, makes every sum after
    // it a float.
    let mut float_sum = loop {
        let Some(&added_slot) = slot_iterator.next() else {
            return Some(NumberValue::IntegerNumber(whole_sum));
        };
        match slot_cells[added_slot as usize] {
            ScriptValue::IntegerNumber(added_number) => match whole_sum.checked_add(added_number) {
                Some(sum_number) => whole_sum = sum_number,
                None => break whole_sum as f64 + added_number as f64,
            },
            // The first one is no sum: `-0.0` stays so.
            ScriptValue::FloatNumber(added_number)
                if slot_iterator.len() + 1 == slot_items.len() =>
            {
                break added_number;
            }
            ScriptValue::FloatNumber(added_number) => break whole_sum as f64 + added_number,
            _ => return None,
        }
    };
    for &added_slot in slot_iterator {
        float_sum += match slot_cells[added_slot as usize] {
            ScriptValue::IntegerNumber(added_number) => added_number as f64,
            ScriptValue::FloatNumber(added_number) => added_number,
            _ => return None,
        };
    }
    Some(NumberValue::FloatNumber(float_sum))
}

/// The most variables a [`RunInstruction::AddChain`] adds: as many as keep
/// a step at 48 bytes.
const MAX_CHAIN_SLOTS: usize = 7;

/// Sums of three variables and more, whose middle sums nothing else
/// reads: each in one step. The steps it joins stay, for values that are
/// not numbers.
fn join_additions(
    run_instruction_items: &mut [RunInstruction],
    joined_range: &Range<usize>,
    is_read_again: impl Fn(u32) -> bool,
) {
    for first_index in joined_range.clone() {
        let RunInstruction::AddSlots {
            target_slot: first_target,
            left_slot,
            right_slot,
        } = run_instruction_items[first_index]
        else {
            continue;
        };
        let mut slot_items = [0; MAX_CHAIN_SLOTS];
        (slot_items[0], slot_items[1]) = (left_slot, right_slot);
        let mut slot_count = 2;
        let mut sum_slot = first_target;
        while slot_count < MAX_CHAIN_SLOTS
            && let Some(&RunInstruction::AddSlots {
                target_slot,
                left_slot,
                right_slot,
            }) = run_instruction_items.get(first_index + slot_count - 1)
            && left_slot == sum_slot
            && right_slot != sum_slot
            && !is_read_again(sum_slot)
        {
            slot_items[slot_count] = right_slot;
            slot_count += 1;
            sum_slot = target_slot;
        }
        if slot_count > 2 {
            run_instruction_items[first_index] = RunInstruction::AddChain {
                target_slot: sum_slot,
                first_target,
                slot_items,
                slot_count: slot_count as u8,
            };
        }
    }
}

/// `defined(<name>)` and `constant(<name>)`: the step that gives the call
/// its function, the one that gives it its name (a copy of a variable, or
/// `<constant> . $right`) and the call, when nothing else reads what the
/// first two write: a [`RunInstruction::ReadConstantNamed`] at the first.
/// All three stay as they were otherwise, and the two after it stay for
/// the long way.
fn join_constant_reads(
    run_instruction_items: &mut [RunInstruction],
    joined_range: &Range<usize>,
    is_read_again: impl Fn(u32) -> bool,
) {
    for first_index in joined_range.start..joined_range.end.saturating_sub(2) {
        let RunInstruction::CopyNumber {
            target_slot: callee_slot,
            copied_number: function_number @ (DEFINED_FUNCTION | CONSTANT_FUNCTION),
            next_index,
        } = run_instruction_items[first_index]
        else {
            continue;
        };
        let (name_slot, constant_name) = match run_instruction_items[first_index + 1] {
            RunInstruction::CopySlot {
                target_slot,
                source_slot,
            } => (target_slot, ConstantName::SlotName(source_slot)),
            RunInstruction::JoinTextSlot {
                target_slot,
                constant_index,
                right_slot,
            } => (
                target_slot,
                ConstantName::JoinedName {
                    constant_index,
                    right_slot,
                },
            ),
            _ => continue,
        };
        let read_slot = match constant_name {
            ConstantName::SlotName(source_slot) => source_slot,
            ConstantName::JoinedName { right_slot, .. } => right_slot,
        };
        if let RunInstruction::CallOwnSlots {
            target_slot,
            callee_slot: called_slot,
            argument_slot,
            argument_count: 1,
        } = run_instruction_items[first_index + 2]
            && next_index as usize == first_index + 1
            && called_slot == callee_slot
            && argument_slot == name_slot
            && callee_slot != name_slot
            && read_slot != name_slot
            && read_slot != callee_slot
            && !is_read_again(callee_slot)
            && !is_read_again(name_slot)
        {
            run_instruction_items[first_index] = RunInstruction::ReadConstantNamed {
                target_slot,
                callee_slot,
                function_number,
                constant_name,
                place_index: 0,
            };
        }
    }
}

/// `function_exists(<constant> . $right)` or `is_callable(...)`, whose
/// joined name nothing else reads: a [`RunInstruction::CheckJoinedName`]
/// at the join. Both stay as they were otherwise, and the check stays for
/// a jump to it.
fn join_named_checks(
    run_instruction_items: &mut [RunInstruction],
    joined_range: &Range<usize>,
    is_read_again: impl Fn(u32) -> bool,
) {
    for join_index in joined_range.start..joined_range.end.saturating_sub(1) {
        if let (
            RunInstruction::JoinTextSlot {
                target_slot: join_slot,
                constant_index,
                right_slot,
            },
            RunInstruction::CheckFunctionNamed {
                target_slot,
                checked_operand: ValueOperand::SlotValue(name_slot),
                ..
            },
        ) = (
            run_instruction_items[join_index],
            run_instruction_items[join_index + 1],
        ) && name_slot == join_slot
            && join_slot != right_slot
            && !is_read_again(join_slot)
        {
            run_instruction_items[join_index] = RunInstruction::CheckJoinedName {
                target_slot,
                join_slot,
                constant_index,
                right_slot,
            };
        }
    }
}

/// `${<constant> . $right}` read, whose joined name nothing else reads: a
/// [`RunInstruction::ReadByJoinedName`] at the join. Both stay as they
/// were otherwise, and the read stays for a jump to it.
fn join_named_reads(
    run_instruction_items: &mut [RunInstruction],
    joined_range: &Range<usize>,
    is_read_again: impl Fn(u32) -> bool,
) {
    for join_index in joined_range.start..joined_range.end.saturating_sub(1) {
        if let (
            RunInstruction::JoinTextSlot {
                target_slot: join_slot,
                constant_index,
                right_slot,
            },
            RunInstruction::ReadByName {
                target_slot,
                name_operand: ValueOperand::SlotValue(name_slot),
                frame_index,
                ..
            },
        ) = (
            run_instruction_items[join_index],
            run_instruction_items[join_index + 1],
        ) && name_slot == join_slot
            && join_slot != right_slot
            && !is_read_again(join_slot)
        {
            run_instruction_items[join_index] = RunInstruction::ReadByJoinedName {
                target_slot,
                join_slot,
                constant_index,
                right_slot,
                frame_index,
                place_index: 0,
            };
        }
    }
}

/// The slot of the script's own variable with the plain name
/// `<left_bytes><right_number>`, by the names of the script's variables:
/// the slot found for a number is kept among the places of the arrays'
/// own hints (`find_number_hints`), by the number and where the left
/// part is; a kept slot is only tried, its name compared, so the name is
/// put together only when the slot kept is another's.
fn find_joined_global(
    variable_names: &Rc<ScopeNames>,
    left_bytes: &[u8],
    right_number: i64,
) -> Option<usize> {
    let place_hints = crate::array_items::find_number_hints();
    let mixed_word = ((left_bytes.as_ptr() as u64)
        ^ (right_number as u64).rotate_left(32)
        ^ (Rc::as_ptr(variable_names) as u64).rotate_left(29))
    .wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let place_hint =
        &place_hints[(mixed_word >> (64 - place_hints.len().trailing_zeros())) as usize];
    let hinted_slot = usize::from(place_hint.load(core::sync::atomic::Ordering::Relaxed));
    let mut integer_buffer = [0; 20];
    let right_bytes = format_integer(right_number, &mut integer_buffer);
    let name_parts = [&[], left_bytes, right_bytes];
    if variable_names.has_plain_name(hinted_slot, name_parts) {
        return Some(hinted_slot);
    }
    let name_length = left_bytes.len() + right_bytes.len();
    if name_length > JOINED_NAME_SIZE {
        return None;
    }
    let mut name_buffer = [0u8; JOINED_NAME_SIZE];
    copy_short_part(&mut name_buffer, 0, left_bytes);
    copy_short_part(&mut name_buffer, left_bytes.len(), right_bytes);
    let variable_slot = variable_names.find_slot_by_bytes(&name_buffer[..name_length])? as usize;
    if !variable_names.has_plain_name(variable_slot, name_parts) {
        return None;
    }
    place_hint.store(
        variable_slot.min(usize::from(u16::MAX)) as u16,
        core::sync::atomic::Ordering::Relaxed,
    );
    Some(variable_slot)
}

/// [`RunInstruction::AddGlobalJoined`] in the script's own slots, whose
/// names are `variable_names`: the whole number `added_number` added to
/// the whole number the variable named by the string `left_value` and
/// `right_number` holds. `None`, with nothing done, for any other values,
/// a sum that is no whole number, or a name that is no variable of the
/// script's.
fn add_joined_number(
    script_cells: &mut [ScriptValue],
    variable_names: &Rc<ScopeNames>,
    left_value: &ScriptValue,
    (right_number, added_number): (i64, i64),
) -> Option<()> {
    let ScriptValue::TextString(left_text) = left_value else {
        return None;
    };
    let global_slot = find_joined_global(variable_names, left_text.find_bytes(), right_number)?;
    let ScriptValue::IntegerNumber(held_number) = script_cells.get_mut(global_slot)? else {
        return None;
    };
    *held_number = held_number.checked_add(added_number)?;
    Some(())
}

/// `$GLOBALS[<constant> . $right] += $added`, whose joined name and sum
/// nothing else reads (`count_reads`: how many steps read a temporary
/// value, `None` for a variable): a [`RunInstruction::AddGlobalJoined`]
/// at the join. The steps stay as they were after it, for what it leaves
/// to them and for a jump to them.
fn join_global_additions(
    run_instruction_items: &mut [RunInstruction],
    joined_range: &Range<usize>,
    count_reads: impl Fn(u32) -> Option<u8>,
) {
    for join_index in joined_range.start..joined_range.end.saturating_sub(3) {
        if let (
            RunInstruction::JoinTextSlot {
                target_slot: join_slot,
                constant_index,
                right_slot,
            },
            RunInstruction::GeneralStep(CodeInstruction::ReadByName {
                target_slot: sum_slot,
                name_operand: ValueOperand::SlotValue(read_name_slot),
                frame_index: GLOBAL_FRAME,
                is_quiet: false,
                is_taken: false,
            }),
            RunInstruction::AddSlots {
                target_slot,
                left_slot,
                right_slot: added_slot,
            },
            RunInstruction::GeneralStep(CodeInstruction::WriteByName {
                name_operand: ValueOperand::SlotValue(written_name_slot),
                source_operand: ValueOperand::SlotValue(source_slot),
                frame_index: GLOBAL_FRAME,
            }),
        ) = (
            run_instruction_items[join_index],
            run_instruction_items[join_index + 1],
            run_instruction_items[join_index + 2],
            run_instruction_items[join_index + 3],
        ) && read_name_slot == join_slot
            && written_name_slot == join_slot
            && [target_slot, left_slot, source_slot] == [sum_slot; 3]
            && ![right_slot, added_slot, sum_slot].contains(&join_slot)
            && ![right_slot, added_slot].contains(&sum_slot)
            && count_reads(join_slot) == Some(2)
            && count_reads(sum_slot) == Some(2)
        {
            // The end of the sum's temporary value has nothing to end.
            let is_ended = matches!(
                run_instruction_items.get(join_index + 4),
                Some(RunInstruction::GeneralStep(CodeInstruction::UnsetSlot { variable_slot, .. }))
                    if *variable_slot == sum_slot
            );
            run_instruction_items[join_index] = RunInstruction::AddGlobalJoined {
                join_slot,
                constant_index,
                right_slot,
                added_slot,
                after_index: (join_index + 4 + usize::from(is_ended)) as u32,
            };
        }
    }
}

/// `extract(...)` of a variable with flags and a prefix written in the
/// script, a [`RunInstruction::ExtractSlot`] at the copy of the array, and
/// `count(get_defined_vars())`, a [`RunInstruction::CountVariables`] at
/// the number the step is given (`variable_count`: how many slots are
/// variables'). The steps stay as they were after it, for what it leaves
/// to them and for a jump to them.
fn join_scope_uses(
    run_instruction_items: &mut [RunInstruction],
    joined_range: &Range<usize>,
    variable_count: u32,
) {
    let find_scope_use =
        |run_instruction_items: &[RunInstruction], use_index: usize| match run_instruction_items
            .get(use_index)
        {
            Some(&RunInstruction::GeneralStep(CodeInstruction::UseScope {
                target_slot,
                scope_use,
                argument_slot,
                argument_count,
                frame_index,
            })) if use_index < joined_range.end => Some((
                scope_use,
                target_slot,
                (argument_slot, argument_count as usize),
                frame_index,
            )),
            _ => None,
        };
    // Whether the `value_count` values of the call from `first_slot` on
    // end right after it, in their order.
    let has_ends = |run_instruction_items: &[RunInstruction],
                    use_index: usize,
                    first_slot: u32,
                    value_count| {
        use_index + value_count < joined_range.end
            && (0..value_count).all(|value_index| {
                matches!(
                    run_instruction_items[use_index + 1 + value_index],
                    RunInstruction::GeneralStep(CodeInstruction::UnsetSlot {
                        variable_slot,
                        ..
                    }) if variable_slot == first_slot + value_index as u32
                )
            })
    };
    for copy_index in joined_range.clone() {
        match run_instruction_items[copy_index] {
            RunInstruction::CopySlot {
                target_slot: copy_slot,
                source_slot: array_slot,
            } if copy_slot >= variable_count && array_slot != copy_slot => {
                let mut extract_flags = 0;
                let mut prefix_index = u32::MAX;
                let mut value_count = 1;
                if let Some(&RunInstruction::CopyNumber {
                    target_slot,
                    copied_number,
                    next_index,
                }) = run_instruction_items.get(copy_index + 1)
                    && target_slot == copy_slot + 1
                    && next_index as usize == copy_index + 2
                {
                    extract_flags = copied_number;
                    value_count = 2;
                    if let Some(&RunInstruction::CopyConstant {
                        target_slot,
                        constant_index,
                    }) = run_instruction_items.get(copy_index + 2)
                        && target_slot == copy_slot + 2
                    {
                        prefix_index = constant_index;
                        value_count = 3;
                    }
                }
                // The flags the quick way takes, two of them with a
                // prefix.
                let has_known_flags = match extract_flags {
                    0 | 1 | 6 => true,
                    3 | 4 => value_count == 3,
                    _ => false,
                };
                let use_index = copy_index + value_count;
                if let Some((ScopeUse::ExtractArray, target_slot, call_values, frame_index)) =
                    find_scope_use(run_instruction_items, use_index)
                    && has_known_flags
                    && call_values == (copy_slot, value_count)
                    && !(copy_slot..copy_slot + value_count as u32).contains(&target_slot)
                    && has_ends(run_instruction_items, use_index, copy_slot, value_count)
                {
                    run_instruction_items[copy_index] = RunInstruction::ExtractSlot {
                        target_slot,
                        array_slot,
                        copy_slot,
                        prefix_index,
                        frame_index,
                        place_index: 0,
                        after_index: (use_index + 1 + value_count) as u32,
                        extract_flags: extract_flags as u8,
                    };
                }
            }
            RunInstruction::CopyNumber {
                target_slot: number_slot,
                next_index,
                ..
            } if number_slot >= variable_count && next_index as usize == copy_index + 1 => {
                if let Some((ScopeUse::ListVariables, target_slot, call_values, frame_index)) =
                    find_scope_use(run_instruction_items, copy_index + 1)
                    && call_values == (number_slot, 1)
                    && target_slot != number_slot
                    && has_ends(run_instruction_items, copy_index + 1, number_slot, 1)
                {
                    run_instruction_items[copy_index] = RunInstruction::CountVariables {
                        target_slot,
                        frame_index,
                        after_index: (copy_index + 3) as u32,
                    };
                }
            }
            _ => {}
        }
    }
}

/// A function found by `<constant> . $right`, whose joined name nothing
/// else reads: a [`RunInstruction::FindFunctionJoined`] at the join. Both
/// stay as they were otherwise, and the find stays for a jump to it.
fn join_named_finds(
    run_instruction_items: &mut [RunInstruction],
    joined_range: &Range<usize>,
    is_read_again: impl Fn(u32) -> bool,
) {
    for join_index in joined_range.start..joined_range.end.saturating_sub(1) {
        if let (
            RunInstruction::JoinTextSlot {
                target_slot: join_slot,
                constant_index,
                right_slot,
            },
            RunInstruction::FindFunctionNamed {
                target_slot,
                name_operand: ValueOperand::SlotValue(name_slot),
                find_kind,
                ..
            },
        ) = (
            run_instruction_items[join_index],
            run_instruction_items[join_index + 1],
        ) && name_slot == join_slot
            && join_slot != right_slot
            && !is_read_again(join_slot)
        {
            run_instruction_items[join_index] = RunInstruction::FindFunctionJoined {
                target_slot,
                join_slot,
                constant_index,
                right_slot,
                find_kind,
                place_index: 0,
            };
        }
    }
}

/// Two steps of `+`, `-` or `*` with a whole number, the second of the
/// first's value, which nothing else reads: a
/// [`RunInstruction::ArithmeticTwice`] at the first. Both stay as they
/// were otherwise.
fn join_arithmetic_pairs(
    run_instruction_items: &mut [RunInstruction],
    joined_range: &Range<usize>,
    is_read_again: impl Fn(u32) -> bool,
) {
    let is_plain_operator = |arithmetic_operator| {
        matches!(
            arithmetic_operator,
            ArithmeticOperator::AddOperator
                | ArithmeticOperator::SubtractOperator
                | ArithmeticOperator::MultiplyOperator
        )
    };
    for first_index in joined_range.start..joined_range.end.saturating_sub(1) {
        // An addition first is an addition step of its own; either order
        // of its two values gives the same whole number, and anything
        // else runs the first step as it is.
        let first_step = match run_instruction_items[first_index] {
            RunInstruction::AddConstant {
                target_slot,
                left_slot,
                right_number,
                ..
            } => RunInstruction::ArithmeticConstant {
                arithmetic_operator: ArithmeticOperator::AddOperator,
                target_slot,
                left_slot,
                right_number,
            },
            other_step => other_step,
        };
        if let (
            RunInstruction::ArithmeticConstant {
                arithmetic_operator: first_operator,
                target_slot: middle_slot,
                left_slot,
                right_number: first_number,
            },
            RunInstruction::ArithmeticConstant {
                arithmetic_operator: second_operator,
                target_slot,
                left_slot: second_left,
                right_number: second_number,
            },
        ) = (first_step, run_instruction_items[first_index + 1])
            && second_left == middle_slot
            && middle_slot != left_slot
            && !is_read_again(middle_slot)
            && is_plain_operator(first_operator)
            && is_plain_operator(second_operator)
        {
            run_instruction_items[first_index] = match create_added_twice(
                first_operator,
                first_number,
                second_operator,
                second_number,
            ) {
                Some((first_number, second_number)) => RunInstruction::AddTwiceTo {
                    left_slot,
                    target_slot,
                    first_number,
                    second_number,
                },
                None => RunInstruction::ArithmeticTwice {
                    first_operator,
                    second_operator,
                    left_slot,
                    target_slot,
                    first_number,
                    second_number,
                },
            };
        }
    }
}

/// The two numbers [`RunInstruction::AddTwiceTo`] adds for two steps of
/// `+` or `-`, a number taken away as its opposite; `None` for another
/// operator, or for a number with no opposite in 64 bits.
fn create_added_twice(
    first_operator: ArithmeticOperator,
    first_number: i64,
    second_operator: ArithmeticOperator,
    second_number: i64,
) -> Option<(i64, i64)> {
    let find_added = |arithmetic_operator, right_number: i64| match arithmetic_operator {
        ArithmeticOperator::AddOperator => Some(right_number),
        ArithmeticOperator::SubtractOperator => right_number.checked_neg(),
        _ => None,
    };
    Some((
        find_added(first_operator, first_number)?,
        find_added(second_operator, second_number)?,
    ))
}

/// `$name <operator> <whole number>` and a jump when it is `jump_when`.
fn create_number_jump(
    comparison_operator: ComparisonOperator,
    jump_when: bool,
    variable_slot: u32,
    right_number: i64,
    target_index: u32,
) -> RunInstruction {
    RunInstruction::JumpCompareNumber {
        comparison_operator,
        jump_when,
        jump_mask: create_jump_mask(comparison_operator, jump_when),
        variable_slot,
        right_number,
        target_index,
    }
}

/// The comparison that gives the same with its two values turned around.
fn turn_comparison(comparison_operator: ComparisonOperator) -> ComparisonOperator {
    match comparison_operator {
        ComparisonOperator::IsLess => ComparisonOperator::IsGreater,
        ComparisonOperator::IsLessOrEqual => ComparisonOperator::IsGreaterOrEqual,
        ComparisonOperator::IsGreater => ComparisonOperator::IsLess,
        ComparisonOperator::IsGreaterOrEqual => ComparisonOperator::IsLessOrEqual,
        same_operator => same_operator,
    }
}

/// A [`RunInstruction::AddTwiceLoop`] (or the
/// [`RunInstruction::StepThenLoop`] it can be) for the steps from `first_index`,
/// when they are two additions and the end of a loop.
fn join_two_additions(
    run_instruction_items: &[RunInstruction],
    first_index: usize,
) -> Option<RunInstruction> {
    let (first_slot, first_number) = find_added_number(run_instruction_items.get(first_index)?)?;
    let second_instruction = run_instruction_items.get(first_index + 1)?;
    if let RunInstruction::IncrementJumpIfBelow {
        variable_slot,
        limit_value,
        target_index,
        compare_index,
        ..
    } = *second_instruction
        && first_number == 1
        && first_slot != variable_slot
    {
        return Some(RunInstruction::StepThenLoop {
            step_slot: first_slot,
            variable_slot,
            limit_value,
            target_index,
            compare_index,
            turns_numbers: false,
        });
    }
    let ((second_slot, second_number), (variable_slot, loop_limit, target_index, end_index)) =
        match *second_instruction {
            RunInstruction::IncrementJumpIfBelow {
                variable_slot,
                limit_value,
                target_index,
                compare_index,
                ..
            } => (
                (variable_slot, 1),
                (
                    variable_slot,
                    LoopLimit::create_number(limit_value),
                    target_index,
                    compare_index + 1,
                ),
            ),
            RunInstruction::IncrementJumpSlots {
                variable_slot,
                limit_slot,
                target_index,
                compare_index,
                ..
            } => (
                (variable_slot, 1),
                (
                    variable_slot,
                    LoopLimit::SlotLimit(limit_slot),
                    target_index,
                    compare_index + 1,
                ),
            ),
            _ => (
                find_added_number(second_instruction)?,
                find_loop_test(run_instruction_items.get(first_index + 2)?, first_index + 2)?,
            ),
        };
    Some(RunInstruction::AddTwiceLoop {
        first_slot,
        first_number,
        second_slot,
        second_number,
        variable_slot,
        loop_limit,
        target_index,
        end_index,
        turns_numbers: false,
    })
}

/// Loops with nothing in them: their end, which goes to itself, turns
/// inside its step.
fn add_empty_loops(run_instruction_items: &mut [RunInstruction], joined_range: &Range<usize>) {
    for instruction_index in joined_range.clone() {
        let run_instruction = &mut run_instruction_items[instruction_index];
        let (RunInstruction::IncrementJumpIfBelow { compare_index, .. }
        | RunInstruction::IncrementJumpSlots { compare_index, .. }) = *run_instruction
        else {
            continue;
        };
        if let Some(loop_end) = LoopEnd::find_loop_end(Some(run_instruction))
            && loop_end.start_index as usize == instruction_index
        {
            *run_instruction = RunInstruction::CountLoop {
                variable_slot: loop_end.loop_slot,
                loop_limit: loop_end.loop_limit,
                end_index: compare_index + 1,
            };
        }
    }
}

/// Steps that join what `isset` as a value leaves (a test, `true`, a
/// jump and `false`) and the number of one of nphp's own functions with
/// its call. Each takes its first instruction's index; the others stay,
/// for jumps to them.
fn add_present_steps(run_instruction_items: &mut [RunInstruction], joined_range: &Range<usize>) {
    for instruction_index in joined_range.clone() {
        let joined_instruction = match run_instruction_items[instruction_index..] {
            [
                RunInstruction::JumpIfPresent {
                    checked_slot,
                    jump_when,
                    target_index,
                },
                RunInstruction::CopyConstant {
                    target_slot,
                    constant_index: first_constant,
                },
                RunInstruction::JumpAlways {
                    target_index: end_index,
                },
                RunInstruction::CopyConstant {
                    target_slot: second_slot,
                    constant_index: second_constant,
                },
                ..,
            ] if target_index as usize == instruction_index + 3
                && end_index as usize == instruction_index + 4
                && second_slot == target_slot
                && target_slot != checked_slot
                && joined_range.contains(&(instruction_index + 3)) =>
            {
                RunInstruction::ChoosePresent {
                    checked_slot,
                    jump_when,
                    target_slot,
                    first_constant,
                    second_constant,
                    end_index,
                }
            }
            [
                RunInstruction::CopyNumber {
                    target_slot: number_slot,
                    copied_number,
                    next_index,
                },
                RunInstruction::CallOwnSlots {
                    target_slot,
                    callee_slot,
                    argument_slot,
                    argument_count,
                },
                ..,
            ] if number_slot == callee_slot
                && next_index as usize == instruction_index + 1
                && joined_range.contains(&(instruction_index + 1)) =>
            {
                if argument_count == 0
                    && matches!(
                        copied_number,
                        INCLUDED_FILES_FUNCTION | REQUIRED_FILES_FUNCTION
                    )
                {
                    run_instruction_items[instruction_index] = RunInstruction::ListFilesInto {
                        target_slot,
                        callee_slot,
                        function_number: copied_number,
                    };
                    continue;
                }
                RunInstruction::CallOwnNumber {
                    target_slot,
                    callee_slot,
                    argument_slot,
                    argument_count,
                    function_number: copied_number,
                }
            }
            _ => continue,
        };
        run_instruction_items[instruction_index] = joined_instruction;
    }
}

/// `isset($list[$key])` as a value: the read of the element and the
/// [`RunInstruction::ChoosePresent`] after it in one step, when nothing
/// else reads what the read gives.
fn join_present_reads(
    run_instruction_items: &mut [RunInstruction],
    joined_range: &Range<usize>,
    is_read_again: impl Fn(u32) -> bool,
) {
    for first_index in joined_range.start..joined_range.end.saturating_sub(1) {
        if let [
            RunInstruction::ReadCharacterSlot {
                target_slot: read_slot,
                container_slot,
                offset_slot,
                read_kind: OffsetReadKind::PresentTest,
                is_key_moved,
            },
            RunInstruction::ChoosePresent {
                checked_slot,
                jump_when,
                target_slot,
                first_constant,
                second_constant,
                end_index,
            },
            ..,
        ] = run_instruction_items[first_index..]
            && read_slot == checked_slot
            && ![container_slot, offset_slot, target_slot].contains(&checked_slot)
            && !is_read_again(checked_slot)
        {
            run_instruction_items[first_index] = RunInstruction::ChoosePresentItem {
                checked_slot,
                container_slot,
                offset_slot,
                is_key_moved,
                jump_when,
                target_slot,
                first_constant,
                second_constant,
                end_index,
            };
        }
    }
}

/// Steps that join a `??`'s or a `?:`'s test and the copy just after it. The second instruction stays, for the values the fast
/// way doesn't take.
fn add_choice_steps(run_instruction_items: &mut [RunInstruction], joined_range: &Range<usize>) {
    for instruction_index in joined_range.start.max(1)..joined_range.end {
        let joined_instruction = match (
            run_instruction_items[instruction_index - 1],
            run_instruction_items[instruction_index],
        ) {
            (
                RunInstruction::JumpIfPresent {
                    checked_slot,
                    jump_when: true,
                    target_index,
                },
                RunInstruction::CopySlotJump {
                    target_slot,
                    source_slot,
                    target_index: missing_index,
                },
            ) => RunInstruction::CopyIfMissing {
                checked_slot,
                target_slot,
                source_slot,
                present_index: target_index,
                missing_index,
            },
            (
                RunInstruction::JumpIfSlot {
                    condition_slot,
                    jump_when: false,
                    target_index,
                },
                RunInstruction::CopySlotJump {
                    target_slot,
                    source_slot,
                    target_index: true_index,
                },
            ) if source_slot == condition_slot => RunInstruction::CopyIfTrue {
                condition_slot,
                target_slot,
                true_index,
                false_index: target_index,
            },
            _ => continue,
        };
        run_instruction_items[instruction_index - 1] = joined_instruction;
    }
}

/// Steps that join two instructions or more, for the code functions'
/// calls leave where they are copied in place: their values' copies,
/// a constant read just before the arithmetic that uses it, and a
/// variable's `++` just before the end of a loop. Each takes its first
/// instruction's index; the others stay, for jumps to them and for the
/// values the fast way doesn't take.
fn add_joined_steps(run_instruction_items: &mut [RunInstruction], joined_range: &Range<usize>) {
    for instruction_index in (joined_range.start + 2)..joined_range.end {
        if let (
            RunInstruction::ModuloNumber {
                target_slot,
                left_slot,
                divisor_number,
                divisor_magic,
            },
            RunInstruction::CopySlot {
                target_slot: copy_slot,
                source_slot,
            },
            RunInstruction::ModuloCompareJump {
                left_slot: second_left,
                divisor_number: second_divisor,
                divisor_magic: second_magic,
                jump_mask,
                right_number,
                target_index,
                keeps_remainder: false,
                ..
            },
        ) = (
            run_instruction_items[instruction_index - 2],
            run_instruction_items[instruction_index - 1],
            run_instruction_items[instruction_index],
        ) && source_slot == target_slot
            && second_left == copy_slot
            && copy_slot != left_slot
            && let Ok(right_number) = i32::try_from(right_number)
        {
            run_instruction_items[instruction_index - 2] = RunInstruction::ModuloCopyJump {
                target_slot,
                left_slot,
                divisor_number,
                divisor_magic,
                copy_slot,
                second_divisor,
                second_magic,
                jump_mask,
                right_number,
                target_index,
            };
        }
    }
    for instruction_index in joined_range.start.max(1)..joined_range.end {
        match (
            run_instruction_items[instruction_index - 1],
            run_instruction_items[instruction_index],
        ) {
            (
                RunInstruction::CopySlot {
                    target_slot: first_target,
                    source_slot: first_source,
                },
                RunInstruction::CopySlot {
                    target_slot: second_target,
                    source_slot: second_source,
                },
            ) => {
                run_instruction_items[instruction_index - 1] = RunInstruction::CopyTwoSlots {
                    first_target,
                    first_source,
                    second_target,
                    second_source,
                };
            }
            (
                RunInstruction::RandomFrom {
                    target_slot: random_slot,
                    low_value,
                    range_size,
                },
                RunInstruction::AddSlots {
                    target_slot,
                    left_slot,
                    right_slot,
                },
            ) if right_slot == random_slot && left_slot != random_slot => {
                run_instruction_items[instruction_index - 1] = RunInstruction::RandomAdd {
                    target_slot,
                    left_slot,
                    random_slot,
                    low_value,
                    range_size,
                };
            }
            (
                RunInstruction::ReadCached {
                    target_slot: cached_slot,
                    cache_index,
                    ..
                },
                RunInstruction::ArithmeticSlots {
                    arithmetic_operator,
                    target_slot,
                    left_slot,
                    right_slot,
                },
            ) if right_slot == cached_slot && left_slot != cached_slot => {
                run_instruction_items[instruction_index - 1] = RunInstruction::ArithmeticCached {
                    arithmetic_operator,
                    target_slot,
                    left_slot,
                    cached_slot,
                    cache_index,
                };
            }
            _ => {}
        }
    }
    for instruction_index in joined_range.clone() {
        if let Some(joined_instruction) =
            join_two_additions(run_instruction_items, instruction_index)
        {
            run_instruction_items[instruction_index] = joined_instruction;
        }
    }
}

/// How far back from its FinishCall a call's StartCall is looked for:
/// a longer call is made the long way.
const MAX_CALL_LENGTH: usize = 256;

/// A call [`find_direct_call`] makes one step.
struct DirectFound {
    direct_instruction: RunInstruction,
    start_index: usize,
    /// Whether values are worked out between the StartCall and the
    /// FinishCall: the step then stands at the FinishCall.
    is_worked_out: bool,
    /// Where the call's PassArguments are, by the value's index: the
    /// first `pass_count`.
    pass_indexes: [usize; MAX_CALL_VALUES],
    pass_count: usize,
    /// The values, by index, that are variables past the parameters,
    /// one bit each: their PassArguments become
    /// [`RunInstruction::CheckArgument`]s.
    checked_mask: u8,
}

/// How many values a call that is made one step passes, at most:
/// those past the parameters are worked out and dropped.
const MAX_CALL_VALUES: usize = 8;

/// The index of the StartCall of the call whose FinishCall is at
/// `finish_index`, and where its PassArguments are, by value: `None`
/// past [`MAX_CALL_LENGTH`] or [`MAX_CALL_VALUES`]. A call inside its
/// values has its own StartCall and FinishCall, which are skipped.
fn find_call_parts(
    instruction_items: &[CodeInstruction],
    finish_index: usize,
) -> Option<(usize, [usize; MAX_CALL_VALUES])> {
    let mut pass_indexes = [usize::MAX; MAX_CALL_VALUES];
    let mut inner_depth = 0usize;
    let first_index = finish_index.saturating_sub(MAX_CALL_LENGTH);
    for instruction_index in (first_index..finish_index).rev() {
        match instruction_items[instruction_index] {
            CodeInstruction::FinishCall { .. } => inner_depth += 1,
            CodeInstruction::StartCall { .. } if inner_depth == 0 => {
                return Some((instruction_index, pass_indexes));
            }
            CodeInstruction::StartCall { .. } => inner_depth -= 1,
            CodeInstruction::PassArgument { argument_index, .. } if inner_depth == 0 => {
                *pass_indexes.get_mut(argument_index as usize)? = instruction_index;
            }
            _ => {}
        }
    }
    None
}

/// Where the PassArgument of value `argument_index` of the call whose
/// FinishCall is at `finish_index` is, for a message.
fn find_pass_index(
    instruction_items: &[CodeInstruction],
    finish_index: usize,
    argument_index: usize,
) -> usize {
    find_call_parts(instruction_items, finish_index).map_or(finish_index, |(_, pass_indexes)| {
        pass_indexes[argument_index]
    })
}

/// The [`RunInstruction::CallDirect`] for the call whose FinishCall is at
/// `finish_index`, when it passes a slot for each parameter, at most
/// [`MAX_DIRECT_ARGUMENTS`], and the values past them are temporary
/// values or written in the script (worked out, and dropped). A value
/// read when the call is made must still be what was passed: a
/// variable's is, when nothing but PassArguments follows it; a temporary
/// value is written once.
fn find_direct_call(
    instruction_items: &[CodeInstruction],
    finish_index: usize,
    direct_call: DirectCall,
    variable_count: u32,
) -> Option<DirectFound> {
    let CodeInstruction::FinishCall {
        argument_count: finish_count,
        target_slot,
        ..
    } = instruction_items[finish_index]
    else {
        return None;
    };
    let parameter_count = direct_call.parameter_count as usize;
    let pass_count = finish_count as usize;
    // A function that keeps its call's values gets them all.
    let keeps_values = direct_call.kept_count_slot.is_some();
    let value_count = if keeps_values {
        pass_count
    } else {
        parameter_count
    };
    if value_count > MAX_DIRECT_ARGUMENTS || pass_count < direct_call.required_count as usize {
        return None;
    }
    let (start_index, pass_indexes) = find_call_parts(instruction_items, finish_index)?;
    if pass_count > MAX_CALL_VALUES
        || pass_indexes[..pass_count].contains(&usize::MAX)
        || pass_indexes[pass_count..]
            .iter()
            .any(|&pass_index| pass_index != usize::MAX)
    {
        return None;
    }
    let is_passed_last = |pass_index: usize| {
        instruction_items[pass_index + 1..finish_index]
            .iter()
            .all(|code_instruction| {
                matches!(code_instruction, CodeInstruction::PassArgument { .. })
            })
    };
    // What follows a variable's PassArgument writes temporary values
    // only: no call, `include` or `eval`, which could change it.
    let is_kept_after = |pass_index: usize| {
        instruction_items[pass_index + 1..finish_index]
            .iter()
            .all(|&code_instruction| match code_instruction {
                CodeInstruction::PassArgument { .. } => true,
                CodeInstruction::StepSlot { .. } | CodeInstruction::StepInto { .. } => false,
                _ => find_written_slot(code_instruction)
                    .is_some_and(|written_slot| written_slot >= variable_count),
            })
    };
    let mut argument_slots = [0; MAX_DIRECT_ARGUMENTS];
    let mut argument_kinds = 0u8;
    let mut checked_mask = 0u8;
    for (argument_index, &pass_index) in pass_indexes[..pass_count].iter().enumerate() {
        let CodeInstruction::PassArgument {
            argument_operand, ..
        } = instruction_items[pass_index]
        else {
            return None;
        };
        match argument_operand {
            // Past the parameters, a variable is only looked at: it may
            // have no value, which PHP warns of.
            ValueOperand::SlotValue(slot_index)
                if !keeps_values
                    && argument_index >= parameter_count
                    && slot_index < variable_count =>
            {
                checked_mask |= 1 << argument_index;
            }
            ValueOperand::SlotValue(_) if !keeps_values && argument_index >= parameter_count => {}
            ValueOperand::SlotValue(slot_index)
                if slot_index >= variable_count || is_kept_after(pass_index) =>
            {
                argument_slots[argument_index] = slot_index;
            }
            ValueOperand::ConstantValue(_) | ValueOperand::ConstantItem(_)
                if !keeps_values && argument_index >= parameter_count => {}
            ValueOperand::ConstantValue(written_number) => {
                argument_slots[argument_index] = i32::try_from(written_number).ok()? as u32;
                argument_kinds |= (ArgumentKind::WrittenNumber as u8) << (2 * argument_index);
            }
            ValueOperand::ConstantItem(constant_index) => {
                argument_slots[argument_index] = constant_index;
                argument_kinds |= (ArgumentKind::WrittenConstant as u8) << (2 * argument_index);
            }
            _ => return None,
        }
    }
    let is_worked_out = !is_passed_last(start_index) || checked_mask != 0;
    Some(DirectFound {
        direct_instruction: RunInstruction::CallDirect {
            function_block: direct_call.function_block,
            frame_size: direct_call.frame_size,
            argument_slots,
            argument_kinds,
            argument_count: value_count as u8,
            parameter_count: parameter_count as u8,
            kept_count_slot: direct_call.kept_count_slot.unwrap_or(u32::MAX),
            target_slot,
            finish_index: finish_index as u32,
        },
        start_index,
        is_worked_out,
        pass_indexes,
        pass_count,
        checked_mask,
    })
}

fn create_run_instruction(code_instruction: CodeInstruction) -> RunInstruction {
    match code_instruction {
        CodeInstruction::FindFunction {
            target_slot,
            name_operand,
            find_kind,
        } => RunInstruction::FindFunctionNamed {
            target_slot,
            name_operand,
            find_kind,
            place_index: 0,
        },
        CodeInstruction::CheckFunction {
            target_slot,
            checked_operand,
            find_kind,
        } => RunInstruction::CheckFunctionNamed {
            target_slot,
            checked_operand,
            find_kind,
        },
        CodeInstruction::CallFound {
            target_slot,
            callee_slot,
            argument_slot,
            argument_count,
        } => RunInstruction::CallFoundSlots {
            target_slot,
            callee_slot,
            argument_slot,
            argument_count,
            turns_numbers: false,
        },
        CodeInstruction::CallNamed {
            target_slot,
            callee_slot,
            argument_slot,
            named_index,
        } => RunInstruction::CallNamedSlots {
            target_slot,
            callee_slot,
            argument_slot,
            named_index,
            turns_numbers: false,
        },
        CodeInstruction::FillParameter {
            parameter_slot,
            default_operand,
        } => RunInstruction::FillSlot {
            parameter_slot,
            default_operand,
        },
        CodeInstruction::StartDefault {
            parameter_slot,
            cache_index,
            is_left_out,
            target_index,
        } => RunInstruction::FillKeptSlot {
            parameter_slot,
            cache_index,
            is_left_out,
            target_index,
        },
        CodeInstruction::ReturnValue {
            return_operand: ValueOperand::SlotValue(return_slot),
        } => RunInstruction::ReturnSlot { return_slot },
        CodeInstruction::ReturnValue { return_operand } => {
            RunInstruction::ReturnConstant { return_operand }
        }
        CodeInstruction::CompareValues {
            comparison_operator,
            target_slot,
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand: ValueOperand::ConstantValue(right_number),
        } => RunInstruction::CompareNumberInto {
            comparison_operator,
            true_mask: create_jump_mask(comparison_operator, true),
            target_slot,
            left_slot,
            right_number,
        },
        CodeInstruction::CompareValues {
            comparison_operator,
            target_slot,
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand: ValueOperand::SlotValue(right_slot),
        } => RunInstruction::CompareSlotsInto {
            comparison_operator,
            true_mask: create_jump_mask(comparison_operator, true),
            is_side_joined: false,
            target_slot,
            left_slot,
            right_slot,
        },
        CodeInstruction::JumpIfCompare {
            comparison_operator,
            jump_when,
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand: ValueOperand::SlotValue(right_slot),
            target_index,
        } => RunInstruction::JumpCompareSlots {
            comparison_operator,
            jump_when,
            jump_mask: create_jump_mask(comparison_operator, jump_when),
            left_slot,
            right_slot,
            target_index,
        },
        CodeInstruction::JumpIfCompare {
            comparison_operator,
            jump_when,
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand: ValueOperand::ConstantItem(constant_index),
            target_index,
        } => RunInstruction::JumpCompareText {
            comparison_operator,
            jump_when,
            left_slot,
            constant_index,
            target_index,
        },
        // `<whole number> + $name` and `<whole number> < $name` are
        // `$name + <whole number>` and `$name > <whole number>`.
        CodeInstruction::ArithmeticValue {
            arithmetic_operator: ArithmeticOperator::AddOperator,
            target_slot,
            left_operand: ValueOperand::ConstantValue(left_number),
            right_operand: ValueOperand::SlotValue(right_slot),
        } => RunInstruction::AddConstant {
            target_slot,
            left_slot: right_slot,
            right_number: left_number,
            is_turned: true,
        },
        CodeInstruction::JumpIfLess {
            left_operand: ValueOperand::ConstantValue(left_number),
            right_operand: ValueOperand::SlotValue(right_slot),
            target_index,
        } => create_number_jump(
            ComparisonOperator::IsGreater,
            true,
            right_slot,
            left_number,
            target_index,
        ),
        CodeInstruction::JumpIfCompare {
            comparison_operator,
            jump_when,
            left_operand: ValueOperand::ConstantValue(left_number),
            right_operand: ValueOperand::SlotValue(right_slot),
            target_index,
        } => create_number_jump(
            turn_comparison(comparison_operator),
            jump_when,
            right_slot,
            left_number,
            target_index,
        ),
        CodeInstruction::JumpIfLess {
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand: ValueOperand::SlotValue(right_slot),
            target_index,
        } => RunInstruction::JumpCompareSlots {
            comparison_operator: ComparisonOperator::IsLess,
            jump_when: true,
            jump_mask: create_jump_mask(ComparisonOperator::IsLess, true),
            left_slot,
            right_slot,
            target_index,
        },
        CodeInstruction::JumpIfValue {
            condition_operand: ValueOperand::SlotValue(condition_slot),
            jump_when,
            target_index,
        } => RunInstruction::JumpIfSlot {
            condition_slot,
            jump_when,
            target_index,
        },
        CodeInstruction::JoinValues {
            target_slot,
            left_operand: ValueOperand::ConstantItem(constant_index),
            right_operand: ValueOperand::SlotValue(right_slot),
        } => RunInstruction::JoinTextSlot {
            target_slot,
            constant_index,
            right_slot,
        },
        CodeInstruction::JoinValues {
            target_slot,
            left_operand,
            right_operand,
        } if left_operand != ValueOperand::SlotValue(target_slot)
            && let (Some(left_part), Some(right_part)) = (
                PartOperand::create_part(left_operand),
                PartOperand::create_part(right_operand),
            ) =>
        {
            RunInstruction::JoinTwoParts {
                target_slot,
                left_part,
                right_part,
            }
        }
        // Only an array has what `[$first] = <value>` takes.
        CodeInstruction::ReadOffset {
            read_kind: OffsetReadKind::ListRead,
            ..
        } => RunInstruction::ItemStep(code_instruction),
        CodeInstruction::ReadOffset {
            target_slot,
            container_operand: ValueOperand::SlotValue(container_slot),
            key_operand: ValueOperand::ConstantValue(offset_value),
            read_kind,
            ..
        } => RunInstruction::ReadCharacterAt {
            target_slot,
            container_slot,
            offset_value,
            read_kind,
        },
        CodeInstruction::ReadOffset {
            target_slot,
            container_operand: ValueOperand::SlotValue(container_slot),
            key_operand: ValueOperand::SlotValue(offset_slot),
            read_kind,
            ..
        } => RunInstruction::ReadCharacterSlot {
            target_slot,
            container_slot,
            offset_slot,
            read_kind,
            is_key_moved: false,
        },
        CodeInstruction::WriteOffset {
            result_slot: NO_RESULT_SLOT,
            container_slot,
            key_operand,
            stored_operand,
            is_moved,
        } if let Some(character_key) = CharacterKey::create_key(key_operand) => {
            RunInstruction::WriteCharacter {
                container_slot,
                character_key,
                stored_operand,
                is_moved,
            }
        }
        CodeInstruction::JoinParts {
            target_slot,
            part_items,
        } => RunInstruction::JoinParts {
            target_slot,
            part_items,
            part_count: part_items
                .iter()
                .take_while(|&&part_operand| part_operand != PartOperand::NO_PART)
                .count() as u8,
            is_target_read: part_items
                .iter()
                .any(|part_operand| part_operand.find_slot() == Some(target_slot)),
        },
        CodeInstruction::ArithmeticValue {
            arithmetic_operator: ArithmeticOperator::AddOperator,
            target_slot,
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand: ValueOperand::SlotValue(right_slot),
        } => RunInstruction::AddSlots {
            target_slot,
            left_slot,
            right_slot,
        },
        CodeInstruction::ArithmeticValue {
            arithmetic_operator: ArithmeticOperator::OrderOperator,
            target_slot,
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand: ValueOperand::SlotValue(right_slot),
        } => RunInstruction::OrderSlots {
            target_slot,
            left_slot,
            right_slot,
        },
        CodeInstruction::ArithmeticValue {
            arithmetic_operator: ArithmeticOperator::LogicXorOperator,
            target_slot,
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand: ValueOperand::SlotValue(right_slot),
        } => RunInstruction::XorSlots {
            target_slot,
            left_slot,
            right_slot,
        },
        CodeInstruction::ArithmeticValue {
            arithmetic_operator,
            target_slot,
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand: ValueOperand::SlotValue(right_slot),
        } => RunInstruction::ArithmeticSlots {
            arithmetic_operator,
            target_slot,
            left_slot,
            right_slot,
        },
        CodeInstruction::ArithmeticValue {
            arithmetic_operator: ArithmeticOperator::ModuloOperator,
            target_slot,
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand: ValueOperand::ConstantValue(right_number),
        } if let Ok(divisor_number) = u32::try_from(right_number)
            && divisor_number >= 2 =>
        {
            RunInstruction::ModuloNumber {
                target_slot,
                left_slot,
                divisor_number,
                divisor_magic: u64::MAX / u64::from(divisor_number) + 1,
            }
        }
        CodeInstruction::ArithmeticValue {
            arithmetic_operator: ArithmeticOperator::DivideOperator,
            target_slot,
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand: ValueOperand::ConstantValue(right_number),
        } if let Ok(divisor_number) = u32::try_from(right_number)
            && divisor_number >= 2 =>
        {
            RunInstruction::DivideNumber {
                target_slot,
                left_slot,
                divisor_number,
                divisor_magic: u64::MAX / u64::from(divisor_number) + 1,
            }
        }
        CodeInstruction::ArithmeticValue {
            arithmetic_operator,
            target_slot,
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand: ValueOperand::ConstantItem(constant_index),
        } => RunInstruction::ArithmeticItem {
            arithmetic_operator,
            is_turned: false,
            target_slot,
            left_slot,
            constant_index,
        },
        CodeInstruction::ArithmeticValue {
            arithmetic_operator,
            target_slot,
            left_operand: ValueOperand::ConstantItem(constant_index),
            right_operand: ValueOperand::SlotValue(left_slot),
        } => RunInstruction::ArithmeticItem {
            arithmetic_operator,
            is_turned: true,
            target_slot,
            left_slot,
            constant_index,
        },
        CodeInstruction::CopyValue {
            target_slot,
            source_operand: ValueOperand::SlotValue(source_slot),
        } => RunInstruction::CopySlot {
            target_slot,
            source_slot,
        },
        CodeInstruction::CopyValue {
            target_slot,
            source_operand: ValueOperand::ConstantItem(constant_index),
        } => RunInstruction::CopyConstant {
            target_slot,
            constant_index,
        },
        CodeInstruction::NotValue {
            target_slot,
            source_operand: ValueOperand::SlotValue(source_slot),
        } => RunInstruction::NotSlot {
            target_slot,
            source_slot,
        },
        CodeInstruction::ArithmeticValue {
            arithmetic_operator,
            target_slot,
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand: ValueOperand::ConstantValue(right_number),
        } => match arithmetic_operator {
            ArithmeticOperator::AddOperator => RunInstruction::AddConstant {
                target_slot,
                left_slot,
                right_number,
                is_turned: false,
            },
            _ => RunInstruction::ArithmeticConstant {
                arithmetic_operator,
                target_slot,
                left_slot,
                right_number,
            },
        },
        CodeInstruction::ArithmeticValue {
            arithmetic_operator,
            target_slot,
            left_operand: ValueOperand::ConstantValue(left_number),
            right_operand: ValueOperand::SlotValue(right_slot),
        } => RunInstruction::TurnedArithmetic {
            arithmetic_operator,
            target_slot,
            left_number,
            right_slot,
        },
        CodeInstruction::RandomInto {
            target_slot,
            minimum_operand: ValueOperand::ConstantValue(minimum_value),
            maximum_operand: ValueOperand::ConstantValue(maximum_value),
        } => {
            let (low_value, high_value) = if minimum_value <= maximum_value {
                (minimum_value, maximum_value)
            } else {
                (maximum_value, minimum_value)
            };
            RunInstruction::RandomFrom {
                target_slot,
                low_value,
                range_size: measure_range(low_value, high_value),
            }
        }
        CodeInstruction::JumpIfLess {
            left_operand: ValueOperand::SlotValue(variable_slot),
            right_operand: ValueOperand::ConstantValue(limit_value),
            target_index,
        } => RunInstruction::JumpIfBelow {
            variable_slot,
            limit_value,
            target_index,
        },
        CodeInstruction::JumpIfCompare {
            comparison_operator,
            jump_when,
            left_operand: ValueOperand::SlotValue(variable_slot),
            right_operand: ValueOperand::ConstantValue(right_number),
            target_index,
        } => create_number_jump(
            comparison_operator,
            jump_when,
            variable_slot,
            right_number,
            target_index,
        ),
        CodeInstruction::JumpTo { target_index } => RunInstruction::JumpAlways { target_index },
        CodeInstruction::WalkNext {
            list_slot,
            value_slot,
            key_slot,
            target_index,
        } => RunInstruction::WalkNext {
            list_slot,
            value_slot,
            key_slot,
            target_index,
            turns_numbers: false,
        },
        CodeInstruction::JumpIfPresent {
            checked_slot,
            jump_when,
            target_index,
        } => RunInstruction::JumpIfPresent {
            checked_slot,
            jump_when,
            target_index,
        },
        CodeInstruction::CountArguments {
            target_slot,
            frame_index,
        } => RunInstruction::CountArgumentsIn {
            target_slot,
            frame_index,
        },
        CodeInstruction::ReadArgument {
            target_slot,
            position_operand: ValueOperand::ConstantValue(argument_position),
            frame_index,
        } if let Ok(argument_position) = u32::try_from(argument_position) => {
            RunInstruction::ReadArgumentAt {
                target_slot,
                argument_position,
                frame_index,
            }
        }
        CodeInstruction::ReadConstant {
            target_slot,
            name_operand,
            cache_index,
        } => RunInstruction::ReadCached {
            target_slot,
            name_operand,
            cache_index,
        },
        CodeInstruction::StepSlot {
            variable_slot,
            step_direction,
        } => RunInstruction::StepAlone {
            step_direction,
            variable_slot,
        },
        CodeInstruction::EchoValue {
            echo_operand: ValueOperand::SlotValue(slot_index),
        } => RunInstruction::EchoSlot { slot_index },
        CodeInstruction::PrintText { text_index } => RunInstruction::PrintText { text_index },
        CodeInstruction::ReadByName {
            target_slot,
            name_operand,
            frame_index,
            is_quiet,
            is_taken,
        } if frame_index != GLOBAL_FRAME => RunInstruction::ReadByName {
            target_slot,
            name_operand,
            frame_index,
            is_quiet,
            is_taken,
            place_index: 0,
        },
        CodeInstruction::WriteByName {
            name_operand,
            source_operand,
            frame_index,
        } if frame_index != GLOBAL_FRAME => RunInstruction::WriteByName {
            name_operand,
            source_operand,
            frame_index,
            place_index: 0,
        },
        // The keys of a path stay as they are: the step before reads them.
        CodeInstruction::ReadOffset { .. }
        | CodeInstruction::ReadPath { .. }
        | CodeInstruction::WriteOffset { .. }
        | CodeInstruction::ChangePath { .. }
        | CodeInstruction::StartArray { .. }
        | CodeInstruction::AddElement { .. }
        | CodeInstruction::SpreadArray { .. }
        | CodeInstruction::SetPlace { .. }
        | CodeInstruction::MoveValue { .. }
        | CodeInstruction::CountItems { .. }
        | CodeInstruction::StartWalk { .. }
        | CodeInstruction::UsePointer { .. }
        | CodeInstruction::CastValue {
            cast_kind: CastKind::ArrayItems | CastKind::IntegerNumber,
            ..
        }
        | CodeInstruction::CompareValues {
            left_operand: ValueOperand::SlotValue(_),
            right_operand: ValueOperand::ConstantItem(_),
            ..
        } => RunInstruction::ItemStep(code_instruction),
        _ => RunInstruction::GeneralStep(code_instruction),
    }
}

fn find_step_slot(code_instruction: CodeInstruction) -> usize {
    match code_instruction {
        CodeInstruction::StepSlot { variable_slot, .. }
        | CodeInstruction::StepInto { variable_slot, .. } => variable_slot as usize,
        _ => 0,
    }
}

#[cfg(test)]
mod script_interpreter_tests {
    use super::{
        ComparedValue, LoopLimit, RunInstruction, RunStop, SmallStep, create_jump_mask,
        create_run_block, divide_number, is_jump_taken, run_script_program, take_remainder,
    };
    use crate::random_source::RandomSource;
    use crate::script_bytecode::{CodeInstruction, ValueOperand, compile_bytecode};
    use crate::script_reader::read_script_source;
    use crate::value_rules::{
        ComparisonOperator, NumberValue, StepDirection, ValueView, compare_values,
    };

    fn run_source_text(source_text: &str) -> Result<String, String> {
        let script_program = read_script_source(source_text.as_bytes(), "t.php")
            .map_err(|script_error| script_error.to_string())?;
        let mut output_bytes = Vec::new();
        let mut random_source = RandomSource::create_from_seed(1);
        match run_script_program(&script_program, &mut random_source, &mut output_bytes) {
            Ok(()) => Ok(String::from_utf8(output_bytes).expect("utf-8")),
            Err(RunStop::ScriptFailure(script_error)) => Err(script_error.to_string()),
            Err(RunStop::OutputFailure(io_error)) => Err(io_error.to_string()),
            Err(RunStop::ScriptExited(_) | RunStop::PhpFatal(_)) => {
                Err(String::from_utf8(output_bytes).expect("utf-8"))
            }
        }
    }

    /// A block that joins its instructions wherever they can be.
    fn create_joined_block(
        instruction_items: &[CodeInstruction],
        variable_count: u32,
        direct_call_items: &[Option<super::DirectCall>],
    ) -> Box<[RunInstruction]> {
        let joined_range = 0..instruction_items.len();
        let code_block = super::CodeBlock {
            instruction_items: instruction_items.to_vec(),
            place_items: Vec::new(),
            file_index: 0,
            frame_index: 0,
            body_function: None,
        };
        let mut run_block = create_run_block(
            &code_block,
            &[],
            (variable_count, None),
            direct_call_items,
            joined_range.clone(),
        );
        super::mark_number_loops(&mut run_block, &joined_range);
        run_block
    }

    /// A jump mask jumps when the comparison it stands for is
    /// `jump_when`.
    #[test]
    fn jumps_by_masks() {
        for comparison_operator in [
            ComparisonOperator::IsEqual,
            ComparisonOperator::NotEqual,
            ComparisonOperator::IsIdentical,
            ComparisonOperator::NotIdentical,
            ComparisonOperator::IsLess,
            ComparisonOperator::IsLessOrEqual,
            ComparisonOperator::IsGreater,
            ComparisonOperator::IsGreaterOrEqual,
        ] {
            for jump_when in [false, true] {
                let jump_mask = create_jump_mask(comparison_operator, jump_when);
                for (left_number, right_number) in [(1, 2), (2, 2), (3, 2), (i64::MIN, i64::MAX)] {
                    let is_true = compare_values(
                        comparison_operator,
                        ValueView::IntegerNumber(left_number),
                        ValueView::IntegerNumber(right_number),
                    );
                    assert_eq!(
                        is_jump_taken(jump_mask, left_number, right_number),
                        is_true == jump_when,
                        "{left_number} {comparison_operator:?} {right_number}, {jump_when}"
                    );
                }
            }
        }
    }

    /// The remainder without a division is the remainder.
    #[test]
    fn takes_remainders() {
        for divisor_number in [
            2u32,
            3,
            4,
            7,
            8,
            10,
            100,
            1000,
            1024,
            65_537,
            1 << 31,
            u32::MAX - 1,
            u32::MAX,
        ] {
            let divisor_magic = u64::MAX / u64::from(divisor_number) + 1;
            for left_number in [
                0i64,
                1,
                2,
                7,
                99,
                100,
                101,
                12_345_678,
                4_294_967_294,
                4_294_967_295,
            ] {
                assert_eq!(
                    take_remainder(left_number, divisor_number, divisor_magic),
                    Some(left_number % i64::from(divisor_number)),
                    "{left_number} % {divisor_number}"
                );
            }
            for left_number in [0i64, 1, 2, 7, 99, 100, 101, 12_345_678, 4_294_967_295] {
                let expected_value = if left_number % i64::from(divisor_number) == 0 {
                    NumberValue::IntegerNumber(left_number / i64::from(divisor_number))
                } else {
                    NumberValue::FloatNumber(left_number as f64 / f64::from(divisor_number))
                };
                assert_eq!(
                    divide_number(left_number, divisor_number, divisor_magic),
                    Some(expected_value),
                    "{left_number} / {divisor_number}"
                );
            }
            assert_eq!(take_remainder(-1, divisor_number, divisor_magic), None);
            assert_eq!(take_remainder(1 << 32, divisor_number, divisor_magic), None);
        }
    }

    /// Each answer is what `php -n` 8.5.13 prints for the same script.
    #[test]
    fn runs_like_php() {
        assert_eq!(
            run_source_text(
                "A<?php echo 1 ?>\nB<?php\techo 2;?>\r\nC<?PHP ECHO 3;\nFOR ($i = 0; $i < 2; $i++) { Echo $i; }\n$j = 5; echo $j++; echo $j;\necho RAND(3, 3);\n$k = 7 ?>\nD<?php echo $k;"
            ),
            Ok("A1B2C301563D7".into())
        );
        assert_eq!(
            run_source_text("<?php $a = $b = 4; echo $a + $b + (1 + 2);"),
            Ok("11".into())
        );
        assert_eq!(
            run_source_text("<?php for ($i = 0; $i < 3; $i++) echo $i; echo $i;"),
            Ok("0123".into())
        );
        assert_eq!(
            run_source_text("<?php for ($i = 5; $i < 3; $i++) { echo $i; }"),
            Ok("".into())
        );
        assert_eq!(
            run_source_text("<?php for ($i = 0; $i < 2; $i++) { ?>x<?php }"),
            Ok("xx".into())
        );
        assert_eq!(
            run_source_text("<?php echo 9223372036854775807; echo -1 ;"),
            Ok("9223372036854775807-1".into())
        );
    }

    /// PHP reads a variable when the instruction that uses it runs, and
    /// an assignment gives a copy: answers from `php -n` 8.5.13.
    #[test]
    fn reads_variables_when_php_does() {
        assert_eq!(
            run_source_text("<?php $a = 1; echo $a + ($a = 5);"),
            Ok("10".into())
        );
        assert_eq!(
            run_source_text("<?php $b = 1; echo ($b = 2) + $b;"),
            Ok("4".into())
        );
        assert_eq!(
            run_source_text("<?php $c = 1; echo $c + $c++;"),
            Ok("3".into())
        );
        assert_eq!(
            run_source_text("<?php $d = 1; echo $d++ + $d;"),
            Ok("3".into())
        );
        assert_eq!(
            run_source_text("<?php $b = 1; echo ($b = 1) + ($b = 2);"),
            Ok("3".into())
        );
        assert_eq!(
            run_source_text("<?php $c = 5; echo $c = $c + 1;"),
            Ok("6".into())
        );
        assert_eq!(
            run_source_text("<?php $e = 1; echo ($e = $e + 1) + $e;"),
            Ok("4".into())
        );
        assert_eq!(
            run_source_text("<?php for ($i = 0; $i < 3; $i++) { echo $i++; } echo $i;"),
            Ok("024".into())
        );
        assert_eq!(
            run_source_text("<?php echo $u + ($u = 5);"),
            Ok("10".into())
        );
        // rand() gets $a as it was when passed, 1, not 100: without the
        // copy the pick could only be 100 (the seed is fixed, and gives
        // less than 100 here).
        let picked_number: i64 = run_source_text("<?php $a = 1; echo rand($a, ($a = 100) + 0);")
            .expect("runs")
            .parse()
            .expect("a number");
        assert!((1..100).contains(&picked_number), "{picked_number}");
    }

    /// A variable that holds a whole number, then a float or a string.
    const CHANGING_TYPE_SCRIPT: &str = r#"<?php
// One variable holds a whole number, then a float or a string.
$even_count = 0;
$float_total = 0.5;
$last_label = '';
$loop_index = 0;
while ($loop_index < 1000000) {
    $loop_value = $loop_index % 100;
    if ($loop_value % 2 == 0) {
        $loop_value = $loop_value / 8;
        $float_total = $float_total + $loop_value;
        $even_count++;
    } elseif ($loop_value < 10) {
        $loop_value = 'n' . $loop_value;
        $last_label = $loop_value;
    }
    $loop_index++;
}
echo $even_count, ' ', $float_total, ' ', $last_label, "\n";
"#;

    /// `$loop_value = $loop_index % 100;` and
    /// `$loop_value % 2 == 0` are one step, with remainders without a
    /// division; the second step stays for a jump to it.
    #[test]
    fn runs_changing_types_in_faster_forms() {
        let mut script_program =
            read_script_source(CHANGING_TYPE_SCRIPT.as_bytes(), "loop_types.php").expect("valid");
        let bytecode_program = compile_bytecode(&mut script_program);
        let run_instruction_items = create_joined_block(
            &bytecode_program.block_items[0].instruction_items,
            bytecode_program.frame_items[0].variable_count,
            &[],
        );
        assert_eq!(
            run_instruction_items[5..7],
            [
                RunInstruction::ModuloTwiceJump {
                    target_slot: 4,
                    left_slot: 3,
                    divisor_number: 100,
                    divisor_magic: u64::MAX / 100 + 1,
                    second_divisor: 2,
                    second_magic: u64::MAX / 2 + 1,
                    jump_mask: 0b101,
                    right_number: 0,
                    target_index: 12,
                },
                RunInstruction::ModuloCompareJump {
                    target_slot: 5,
                    left_slot: 4,
                    divisor_number: 2,
                    divisor_magic: u64::MAX / 2 + 1,
                    jump_mask: 0b101,
                    right_number: 0,
                    target_index: 12,
                    keeps_remainder: false,
                },
            ]
        );
        // `elseif ($loop_value < 10)` jumps to the loop's end: one step.
        assert_eq!(
            run_instruction_items[12],
            RunInstruction::JumpCompareLoopEnd {
                comparison_operator: ComparisonOperator::IsLess,
                jump_when: false,
                jump_mask: 0b110,
                variable_slot: 4,
                right_number: 10,
                loop_end_index: 15,
                loop_slot: 3,
                limit_value: 1_000_000,
                loop_start_index: 5,
            }
        );
        assert_eq!(
            run_source_text(CHANGING_TYPE_SCRIPT).as_deref(),
            Ok("500000 3062500.5 n9\n")
        );
        // A step is as large as before: every step of every loop is
        // copied out of the block.
        assert_eq!(core::mem::size_of::<RunInstruction>(), 48);
        // Values the joined step can't work on (a float, a string, a
        // negative number, one above 2^32) run the two steps as they are,
        // with PHP's answers.
        assert_eq!(
            run_source_text(
                "<?php\n$i = 0;\n$out = '';\nwhile ($i < 9) {\n$w = $i;\nif ($i == 4) { $w = 7.0; }\nif ($i == 5) { $w = '13'; }\nif ($i == 6) { $w = -7; }\nif ($i == 7) { $w = 9000000000; }\n$v = $w % 5;\nif ($v % 2 == 0) { $out = $out . 'e' . $v; } else { $out = $out . 'o' . $v; }\n$i++;\n}\necho $out;"
            )
            .as_deref(),
            Ok("e0o1e2o3e2o3e-2e0o3")
        );
    }

    /// A loop of random numbers runs as three steps: rand() with its range
    /// measured, the sum of two slots, and `$i++` with the loop's test.
    #[test]
    fn runs_random_sum_in_faster_forms() {
        let mut script_program = read_script_source(
            b"<?php\n$sum = 0;\nfor ($i = 0; $i < 10000000; $i++) {\n    $sum = $sum + rand(1, 10);\n}\necho $sum;\n",
            "loop_sum.php",
        )
        .expect("valid");
        let bytecode_program = compile_bytecode(&mut script_program);
        let instruction_items = &bytecode_program.block_items[0].instruction_items;
        let run_instruction_items = create_joined_block(
            instruction_items,
            bytecode_program.frame_items[0].variable_count,
            &[],
        );
        assert_eq!(
            run_instruction_items[3..7],
            [
                // `$sum = $sum + rand(1, 10)`: one step; the addition
                // stays, for another value.
                RunInstruction::RandomAdd {
                    target_slot: 0,
                    left_slot: 0,
                    random_slot: 2,
                    low_value: 1,
                    range_size: 10
                },
                RunInstruction::AddSlots {
                    target_slot: 0,
                    left_slot: 0,
                    right_slot: 2
                },
                RunInstruction::IncrementJumpIfBelow {
                    variable_slot: 1,
                    limit_value: 10_000_000,
                    target_index: 3,
                    compare_index: 6,
                    // The whole loop is number steps.
                    turns_numbers: true
                },
                // Kept: the jump into the loop lands here.
                RunInstruction::JumpIfBelow {
                    variable_slot: 1,
                    limit_value: 10_000_000,
                    target_index: 3
                },
            ]
        );
        assert_eq!(
            run_instruction_items[2],
            RunInstruction::JumpAlways { target_index: 6 }
        );
        // rand() with its bounds the wrong way round, or all of them.
        let mut script_program =
            read_script_source(b"<?php echo rand(10, 1); echo rand(0, 0);", "t.php")
                .expect("valid");
        let bytecode_program = compile_bytecode(&mut script_program);
        let run_instruction_items = create_joined_block(
            &bytecode_program.block_items[0].instruction_items,
            bytecode_program.frame_items[0].variable_count,
            &[],
        );
        assert!(matches!(
            run_instruction_items[0],
            RunInstruction::RandomFrom {
                low_value: 1,
                range_size: 10,
                ..
            }
        ));
        assert!(matches!(
            run_instruction_items[2],
            RunInstruction::RandomFrom {
                low_value: 0,
                range_size: 1,
                ..
            }
        ));
        // `$i++` before a test of another variable stays apart.
        let other_items = create_joined_block(
            &[
                CodeInstruction::StepSlot {
                    variable_slot: 0,
                    step_direction: StepDirection::StepUp,
                },
                CodeInstruction::JumpIfLess {
                    left_operand: ValueOperand::SlotValue(1),
                    right_operand: ValueOperand::ConstantValue(3),
                    target_index: 0,
                },
            ],
            2,
            &[],
        );
        assert_eq!(
            other_items[0],
            RunInstruction::StepAlone {
                step_direction: StepDirection::StepUp,
                variable_slot: 0,
            }
        );
    }

    /// The faster forms of epic 13 (remainders, comparisons with a whole
    /// number, floats, `++` and `--`, copies) give what `php -n` 8.5.13
    /// gives for values they leave to the general way too.
    #[test]
    fn runs_typed_faster_forms_like_php() {
        assert_eq!(
            run_source_text(r#"<?php
$a = -7; $b = $a % 3; $c = 5000000000; echo $b, ' ', $c % 7, ' ', '17' % 5, ' ', 7.0 % 4, ' ', true % 2, "\n";
$a = 9; if ($a % 2 == 1) { echo 'odd'; } if ($a % 4 != 1) { echo 'no'; } else { echo 'yes'; } $s = '9'; if ($s % 2 == 1) { echo 's'; } $n = -9; if ($n % 2 == -1) { echo 'neg'; } echo "\n";
$x = 0.5; if ($x < 1) { echo 'lt'; } $y = '5'; if ($y == 5) { echo 'eq'; } $z = null; if ($z <= 0) { echo 'le'; } $w = 'abc'; if ($w > 0) { echo 'gt'; } echo "\n";
$f = 1.5; $g = $f + 2; $h = $f * $f; $k = $f - 0.5; $m = 3 / $f; $o = $f / 2; $p = 2 - $f; echo $g, ' ', $h, ' ', $k, ' ', $m, ' ', $o, ' ', $p, "\n";
$i = 9223372036854775807; $i++; echo $i, ' '; $j = -9223372036854775807 - 1; $j--; echo $j, ' '; $q = 1.5; $q++; $q--; $q--; echo $q, ' '; $r = 'a'; $r = 3; $r--; echo $r, "\n";
$t = 'text'; $u = $t; $t = 5; echo $u, $t, "\n";
"#).as_deref(),
            Ok("-1 2 2 3 1\noddyessneg\nlteqlegt\n3.5 2.25 1 2 0.75 0.5\n9.2233720368548E+18 -9.2233720368548E+18 0.5 2\ntext5\n")
        );
    }

    /// The faster forms run as the instructions they stand for.
    #[test]
    fn runs_faster_forms_like_php() {
        assert_eq!(
            run_source_text("<?php for ($i = 0; $i < 3; $i++) { echo $i; } echo $i;"),
            Ok("0123".into())
        );
        assert_eq!(
            run_source_text("<?php for ($i = 7; $i < 3; $i++) { echo $i; } echo $i;"),
            Ok("7".into())
        );
        assert_eq!(
            run_source_text("<?php $a = 2; $b = 3; $c = $a + $b; echo $c; echo rand(4, 4);"),
            Ok("54".into())
        );
        let picked_number: i64 = run_source_text("<?php echo rand(9, 3);")
            .expect("runs")
            .parse()
            .expect("a number");
        assert!((3..=9).contains(&picked_number), "{picked_number}");
        assert_eq!(
            run_source_text(
                "<?php\nfor ($i = 0; $i < 5;\n $i++) {\n $i = 9223372036854775807; }\necho $i;"
            ),
            Ok("9.2233720368548E+18".into())
        );
        assert_eq!(
            run_source_text("<?php\n$a = 1;\necho $a +\n $b;"),
            Ok("\nWarning: Undefined variable $b in t.php on line 4\n1".into())
        );
        assert_eq!(
            run_source_text("<?php\n$a = 9223372036854775807; $b = 1;\n$c = $a + $b; echo $c;"),
            Ok("9.2233720368548E+18".into())
        );
    }

    /// Floats, `true`, `false`, `null` and arithmetic: each answer is
    /// what `php -n` 8.5.13 prints.
    #[test]
    fn computes_every_type_like_php() {
        for (expression_text, php_output) in [
            ("-1.5 * 2 + 7 % 4", "0"),
            ("7 / 2", "3.5"),
            ("10 / 5", "2"),
            ("-7 % 3", "-1"),
            ("1e15", "1.0E+15"),
            ("0.1 + 0.2", "0.3"),
            ("-0.0", "-0"),
            ("true", "1"),
            ("false", ""),
            ("null", ""),
            ("true + true", "2"),
            ("null + 5", "5"),
            ("1e308 * 10", "INF"),
            ("-1e308 * 10", "-INF"),
            ("6.0 / 2", "3"),
            ("7.0 % 2", "1"),
            ("0.00001", "1.0E-5"),
            ("123456789012345.0", "1.2345678901234E+14"),
            (".5", "0.5"),
            ("5.", "5"),
            ("2 - -3", "5"),
            ("10 % 3 * 2", "2"),
            ("-9223372036854775807 - 1", "-9223372036854775808"),
            ("(-9223372036854775807 - 1) / -1", "9.2233720368548E+18"),
            ("(-9223372036854775807 - 1) % -1", "0"),
            ("True + TRUE . NULL . False . tRuE", "21"),
            ("1e25", "1.0E+25"),
            ("1.5e300 * 1e8", "1.5E+308"),
            ("5e-324", "4.9406564584125E-324"),
        ] {
            // Values written in the script: worked out before it runs.
            assert_eq!(
                run_source_text(&format!("<?php echo {expression_text};")),
                Ok(php_output.to_string()),
                "{expression_text}"
            );
        }
        // Values in variables: worked out while the script runs.
        for (script_text, php_output) in [
            ("$a = 7; $b = 2; echo $a / $b;", "3.5"),
            ("$a = 10; $b = 5; echo $a / $b, ' ', $a / $b === 2;", "2 1"),
            (
                "$a = -7; $b = 3; echo $a % $b, ' ', $a % -$b, ' ', 7 % -$b;",
                "-1 -1 1",
            ),
            (
                "$a = 1e308; $b = 10; echo $a * $b, ' ', -$a * $b;",
                "INF -INF",
            ),
            (
                "$a = 4611686018427387904; echo $a * 4;",
                "1.844674407371E+19",
            ),
            (
                "$b = -9223372036854775807; echo $b - 2;",
                "-9.2233720368548E+18",
            ),
            (
                "$m = -9223372036854775807 - 1; $m--; echo $m;",
                "-9.2233720368548E+18",
            ),
            (
                "$m = -9223372036854775807 - 1; $d = -1; echo $m / $d, ' ', $m % $d;",
                "9.2233720368548E+18 0",
            ),
            ("$t = true; $n = null; echo $t + $t, ' ', $n + 5;", "2 5"),
            (
                "$a = 7.0; $b = 2; echo $a % $b, ' ', $a / $b, ' ', $a * 2 / 7;",
                "1 3.5 2",
            ),
            ("$x = 0.1; $y = 0.2; echo $x + $y;", "0.3"),
            (
                "$a = 1e25; $b = 1.5e300; $c = 1e8; $e = 5e-324; echo $a, ' ', $b * $c, ' ', $e, ' ', .5, 5.;",
                "1.0E+25 1.5E+308 4.9406564584125E-324 0.55",
            ),
            ("echo True + TRUE, NULL . 'x', False . 'y', tRuE;", "2xy1"),
        ] {
            assert_eq!(
                run_source_text(&format!("<?php {script_text}")),
                Ok(php_output.to_string()),
                "{script_text}"
            );
        }
        assert_eq!(
            run_source_text(
                "<?php $f = 1.5; $f++; echo $f; $f--; $f--; echo $f; $n = null; $n++; echo $n;"
            ),
            Ok("2.50.51".into())
        );
        assert_eq!(
            run_source_text(
                "<?php $a = 7; $b = 2; $c = $a / $b; $d = $c * $b; echo $d; echo $a % $b;"
            ),
            Ok("71".into())
        );
        assert_eq!(
            run_source_text("<?php for ($x = 0.5; $x < 3; $x++) echo $x;"),
            Ok("0.51.52.5".into())
        );
    }

    /// Comparisons and logic: each answer is what `php -n` 8.5.13 prints.
    #[test]
    fn decides_like_php() {
        // A string written in the script joined with a variable of every
        // type, or with no value.
        assert_eq!(
            run_source_text(
                "<?php $a = -12; $b = 'xy'; $c = 1.5; $d = null; $e = true; \
                 $f = 9223372036854775807; echo 'n' . $a, '|', 'n' . $b, '|', 'n' . $c, '|', \
                 'n' . $d, '|', 'n' . $e, '|', '' . $f, '|', 5 . $a;"
            ),
            Ok("n-12|nxy|n1.5|n|n1|9223372036854775807|5-12".to_string())
        );
        assert_eq!(
            run_source_text("<?php echo 'n' . $unset_value;"),
            Ok("\nWarning: Undefined variable $unset_value in t.php on line 1\nn".into())
        );
        // An `if` at the end of a `while` whose jump runs the loop's end in
        // the same step: also on the last turn, near the largest whole
        // number, and with a float as the loop's variable.
        for (loop_start, loop_limit, php_output) in [
            ("0", "6", "0o1o2E3o4b5b"),
            (
                "9223372036854775800",
                "9223372036854775807",
                "9223372036854775800b9223372036854775801b9223372036854775802b\
                 9223372036854775803922337203685477580492233720368547758059223372036854775806",
            ),
            ("0.5", "6", "0.5o1.5o2.5o3.5o4.5b5.5b"),
        ] {
            assert_eq!(
                run_source_text(&format!(
                    "<?php $i = {loop_start}; while ($i < {loop_limit}) {{ echo $i; \
                     if ($i == 2) {{ echo 'E'; }} elseif ($i < 4) {{ echo 'o'; }} \
                     elseif ($i < 9223372036854775803) {{ echo 'b'; }} $i++; }}"
                )),
                Ok(php_output.to_string()),
                "{loop_start}"
            );
        }
        // `%` into a variable and a test of it in one step: the variable
        // keeps the remainder; a temporary value's is not kept, nor read.
        assert_eq!(
            run_source_text(
                "<?php $r = 5; $i = 0; while ($i < 7) { $r = $i % 4; if ($r == 2) { echo 'T'; } \
                 echo $r; $i++; } if ($i % 2 == 1) { echo 'o'; } echo $r;"
            ),
            Ok("01T2301T2o2".to_string())
        );
        for (expression_text, php_output) in [
            ("1 == '1e0'", "1"),
            ("1 === '1'", ""),
            ("'abc' == 0", ""),
            ("100 == '1e2'", "1"),
            ("'10' < '9'", ""),
            ("'10' < '9a'", "1"),
            ("null < -1", "1"),
            ("!0", "1"),
            ("!'0'", "1"),
            ("1 && 'a'", "1"),
            ("0 || null", ""),
            ("1.0 === 1", ""),
            ("2 > 1 && 1 >= 1 && 1 <= 1 && 1 != 2 && 1 !== '1'", "1"),
        ] {
            assert_eq!(
                run_source_text(&format!("<?php $x = {expression_text}; echo $x;")),
                Ok(php_output.to_string()),
                "{expression_text}"
            );
        }
        // Which values are true as conditions: only 0.5, '0.0', ' ' and
        // '00' here.
        assert_eq!(
            run_source_text(
                "<?php $a = 0.0; if ($a) { echo 1; } $b = '0.0'; if ($b) { echo 2; } \
                 $c = ' '; if ($c) { echo 3; } $d = -0.0; if ($d) { echo 4; } \
                 $e = '00'; if ($e) { echo 5; } $f = ''; if ($f) { echo 6; } \
                 $g = null; if ($g) { echo 7; } $h = '0'; if ($h) { echo 8; } \
                 $i = 0.5; if ($i) { echo 9; }"
            ),
            Ok("2359".into())
        );
        // The right side is left alone when the left decides.
        assert_eq!(
            run_source_text("<?php echo 0 && $nope; echo 1 || $nope;"),
            Ok("1".into())
        );
        assert_eq!(
            run_source_text("<?php\necho 1 && $nope;"),
            Ok("\nWarning: Undefined variable $nope in t.php on line 2\n".into())
        );
    }

    /// PHP's warnings, and its errors that end the script (with what
    /// `php -n` 8.5.13 prints, the script being t.php).
    #[test]
    fn warns_and_stops_like_php() {
        for (script_text, php_output) in [
            (
                "<?php\necho 1;\necho 7 /\n 0;",
                Err(
                    "1\nFatal error: Uncaught DivisionByZeroError: Division by zero in t.php:4\nStack trace:\n#0 {main}\n  thrown in t.php on line 4\n",
                ),
            ),
            (
                "<?php\n$a = 7.5;\necho 1;\necho $a % 2;",
                Ok(
                    "1\nDeprecated: Implicit conversion from float 7.5 to int loses precision in t.php on line 4\n1",
                ),
            ),
            (
                "<?php\n$n = null;\n$n--;\necho 'x';",
                Ok(
                    "\nWarning: Decrement on type null has no effect, this will change in the next major version of PHP in t.php on line 3\nx",
                ),
            ),
            (
                "<?php\n\necho $nope;",
                Ok("\nWarning: Undefined variable $nope in t.php on line 3\n"),
            ),
            (
                "<?php $n++; echo $n;",
                Ok("\nWarning: Undefined variable $n in t.php on line 1\n1"),
            ),
            ("<?php\n$q;", Ok("")),
            (
                "<?php\nfor ($i = 0;\n $i <\n $top; $i++) {}",
                Ok("\nWarning: Undefined variable $top in t.php on line 4\n"),
            ),
            (
                "<?php\n$a = 1.0; $z = 0.0;\necho $a / $z;",
                Err(
                    "\nFatal error: Uncaught DivisionByZeroError: Division by zero in t.php:3\nStack trace:\n#0 {main}\n  thrown in t.php on line 3\n",
                ),
            ),
            (
                "<?php\n$z = 0;\necho 5 % $z;",
                Err(
                    "\nFatal error: Uncaught DivisionByZeroError: Modulo by zero in t.php:3\nStack trace:\n#0 {main}\n  thrown in t.php on line 3\n",
                ),
            ),
            (
                "<?php\n$a = 1e308 * 10; $b = $a - $a;\nif ($b) { echo 2; }",
                Ok("\nWarning: unexpected NAN value was coerced to bool in t.php on line 3\n2"),
            ),
            (
                "<?php\n$a = 1e308 * 10; $b = $a - $a;\necho 1 && !$b;",
                Ok("\nWarning: unexpected NAN value was coerced to bool in t.php on line 3\n"),
            ),
            (
                "<?php\n$a = 1e308 * 10;\necho $a - $a;",
                Ok("\nWarning: unexpected NAN value was coerced to string in t.php on line 3\nNAN"),
            ),
            (
                "<?php\n$a = 1e308 * 10;\n$b = 'a' . ($a - $a);\necho $b;",
                Ok(
                    "\nWarning: unexpected NAN value was coerced to string in t.php on line 3\naNAN",
                ),
            ),
            (
                "<?php\n$a = 'abc';\necho $a + 1;",
                Err(
                    "\nFatal error: Uncaught TypeError: Unsupported operand types: string + int in t.php:3\nStack trace:\n#0 {main}\n  thrown in t.php on line 3\n",
                ),
            ),
            (
                "<?php\n$a = '5 apples';\necho $a * 2;",
                Ok("\nWarning: A non-numeric value encountered in t.php on line 3\n10"),
            ),
            (
                "<?php\n$s = '5a';\n$s++;\necho $s;",
                Ok(
                    "\nDeprecated: Increment on non-numeric string is deprecated, use str_increment() instead in t.php on line 3\n5b",
                ),
            ),
            (
                "<?php\n$b = true;\n$b++;\necho $b;",
                Ok(
                    "\nWarning: Increment on type bool has no effect, this will change in the next major version of PHP in t.php on line 3\n1",
                ),
            ),
            (
                "<?php\n$a = 1.5;\necho rand($a, 1);",
                Ok(
                    "\nDeprecated: Implicit conversion from float 1.5 to int loses precision in t.php on line 3\n1",
                ),
            ),
            (
                "<?php\n$a = 'abc';\necho rand($a, 1);",
                Err(
                    "\nFatal error: Uncaught TypeError: rand(): Argument #1 ($min) must be of type int, string given in t.php:3\nStack trace:\n#0 t.php(3): rand('abc', 1)\n#1 {main}\n  thrown in t.php on line 3\n",
                ),
            ),
            (
                "<?php\n$a = null;\necho rand($a, 0);",
                Ok(
                    "\nDeprecated: rand(): Passing null to parameter #1 ($min) of type int is deprecated in t.php on line 3\n0",
                ),
            ),
            (
                "<?php\necho rand(0,\n $w);",
                Ok(
                    "\nWarning: Undefined variable $w in t.php on line 3\n\nDeprecated: rand(): Passing null to parameter #2 ($max) of type int is deprecated in t.php on line 2\n0",
                ),
            ),
            (
                "<?php\nfunction f($v) {\n  return 1 % $v;\n}\necho f(0);",
                Err(
                    "\nFatal error: Uncaught DivisionByZeroError: Modulo by zero in t.php:3\nStack trace:\n#0 t.php(5): f(0)\n#1 {main}\n  thrown in t.php on line 3\n",
                ),
            ),
        ] {
            // Strings over 1 GiB are tested in a process of their own
            // (tests/interpreter_mode_test.rs): the limit is shared by
            // the whole process.
            let php_output: Result<String, String> =
                php_output.map(String::from).map_err(String::from);
            assert_eq!(run_source_text(script_text), php_output, "{script_text}");
        }
    }

    /// The steps of a script's own block.
    fn create_script_steps(script_source: &[u8]) -> Box<[RunInstruction]> {
        let mut script_program = read_script_source(script_source, "t.php").expect("valid");
        let bytecode_program = compile_bytecode(&mut script_program);
        create_joined_block(
            &bytecode_program.block_items[0].instruction_items,
            bytecode_program.frame_items[0].variable_count,
            &[],
        )
    }

    /// A float written in the script is read once for `+`, `-`, `*` and
    /// `/`, and a string joined only to be compared is built on the stack
    /// (improvement 13.3); both give PHP's answers for every other value,
    /// and so does a sum past the whole numbers.
    #[test]
    fn joins_float_constants_and_text_compares() {
        let mut script_program = read_script_source(
            b"<?php $a = 1; for ($i = 0; $i < 9; $i++) { $b = 1.5 - $a; $a = $b * 0.5; } echo $a;",
            "t.php",
        )
        .expect("valid");
        let bytecode_program = compile_bytecode(&mut script_program);
        let mut float_steps = create_joined_block(
            &bytecode_program.block_items[0].instruction_items,
            bytecode_program.frame_items[0].variable_count,
            &[],
        );
        super::add_number_constants(&mut float_steps, &bytecode_program.constant_items);
        // `$a + 1.5 - 1` and `$a - $b - 0.25`: each pair in one step.
        let mut pair_program = read_script_source(
            b"<?php $a = 1.5; $b = 2; for ($i = 0; $i < 9; $i++) { $c = $a + 1.5 - 1; $d = $a - $b - 0.25; } echo $c, $d;",
            "t.php",
        )
        .expect("valid");
        let pair_bytecode = compile_bytecode(&mut pair_program);
        let pair_instructions = &pair_bytecode.block_items[0].instruction_items;
        let pair_count = pair_bytecode.frame_items[0].variable_count;
        let mut pair_steps = create_joined_block(pair_instructions, pair_count, &[]);
        super::add_number_constants(&mut pair_steps, &pair_bytecode.constant_items);
        super::join_float_pairs(
            &mut pair_steps,
            (&pair_bytecode.block_items[0], &[]),
            pair_count,
            &(0..pair_instructions.len()),
        );
        assert!(pair_steps.iter().any(|run_instruction| matches!(
            run_instruction,
            RunInstruction::FloatConstantTwice { .. }
        )));
        assert!(pair_steps.iter().any(|run_instruction| matches!(
            run_instruction,
            RunInstruction::FloatSlotsThen { .. }
        )));
        assert!(float_steps.iter().any(|run_instruction| matches!(
            run_instruction,
            RunInstruction::FloatConstant {
                arithmetic_operator: crate::value_rules::ArithmeticOperator::SubtractOperator,
                is_turned: true,
                ..
            }
        )));
        let text_steps = create_script_steps(
            b"<?php $n = 0; for ($i = 0; $i < 9; $i++) { if ('0' . $i == '02') { $n++; } if ($i == 5) { $n += 2; } } echo $n;",
        );
        assert!(text_steps.iter().any(|run_instruction| matches!(
            run_instruction,
            RunInstruction::JumpJoinedText {
                comparison_operator: ComparisonOperator::IsEqual,
                ..
            }
        )));
        for (script_source, php_output) in [
            (
                "<?php $n = 0; for ($i = -3; $i < 4; $i++) { $x = $i == 3 ? '2' : ($i == 2 ? 2.0 : $i); if ('0' . $x == '02') { $n++; } if ('0' . $x === '0-2') { $n += 10; } if ('1' . $x < '10') { $n += 100; } if ('' . $x != '-1') { $n += 1000; } } echo $n;",
                "6312",
            ),
            (
                "<?php $t = ''; for ($k = 0; $k < 6; $k++) { $v = $k == 0 ? 7 : ($k == 1 ? 2.5 : ($k == 2 ? '3' : ($k == 3 ? null : ($k == 4 ? true : PHP_INT_MAX)))); $t .= ($v * 2.5) . ' ' . (1.5 - $v) . ' ' . ($v / 0.5) . ' ' . ($v + 0.25) . '|'; } echo $t; $m = PHP_INT_MAX; for ($i = 1; $i < 3; $i++) { echo ' ', $m + $i, ' ', $i + 9223372036854775807; }",
                "17.5 -5.5 14 7.25|6.25 -1 5 2.75|7.5 -1.5 6 3.25|0 1.5 0 0.25|2.5 0.5 2 1.25|2.3058430092137E+19 -9.2233720368548E+18 1.844674407371E+19 9.2233720368548E+18| 9.2233720368548E+18 9.2233720368548E+18 9.2233720368548E+18 9.2233720368548E+18",
            ),
            (
                "<?php $t = ''; for ($k = 0; $k < 5; $k++) { $v = $k == 0 ? 7 : ($k == 1 ? 2.5 : ($k == 2 ? '3' : ($k == 3 ? null : 9007199254740993))); $w = $k == 4 ? 3 : 0.5; $t .= ($v + 1.5 - 1) . ' ' . ($v - $w - 0.25) . ' ' . ($v + 0.5 + rand(0, 0)) . '|'; } echo $t;",
                "7.5 6.25 7.5|3 1.75 3|3.5 2.25 3.5|0.5 -0.75 0.5|9.007199254741E+15 9.007199254741E+15 9.007199254741E+15|",
            ),
            (
                "<?php $t = ''; $a = 1.5; for ($i = 0; $i < 5; $i++) { $s = $i == 0 ? '2' : ($i == 1 ? true : ($i == 2 ? null : ($i == 3 ? ' 2.5' : 9223372036854775807))); $t .= ($a + $s - 0.25) . ' ' . ($s - $i * 1 + 0.5) . '|'; } echo $t;",
                "3.25 2.5|2.25 0.5|1.25 -1.5|3.75 0|9.2233720368548E+18 9.2233720368548E+18|",
            ),
        ] {
            assert_eq!(
                run_source_text(script_source).as_deref(),
                Ok(php_output),
                "{script_source}"
            );
        }
    }

    /// The start of a `while` takes its test in one step, two additions in
    /// a row are one step, and a jump to a jump to a loop's end is that
    /// end; all of them with PHP's answers when other values come.
    #[test]
    fn joins_loop_entries_and_addition_pairs() {
        let while_steps = create_script_steps(
            b"<?php $t = 0; for ($i = 0; $i < 9; $i++) { $d = $i; while ($d > 0) { $t++; $d--; } } echo $t;",
        );
        assert!(while_steps.iter().any(|run_instruction| matches!(
            run_instruction,
            RunInstruction::EnterLoop {
                right_value: ComparedValue::WholeNumber(0),
                ..
            }
        )));
        assert!(while_steps.iter().any(|run_instruction| matches!(
            run_instruction,
            RunInstruction::AddTwice {
                first_number: 1,
                second_number: -1,
                ..
            }
        )));
        // The `if` that ends where another does: no step jumps to a jump.
        let if_steps = create_script_steps(
            b"<?php $t = 0; for ($i = 0; $i < 9; $i++) { if ($i % 2) { $t++; } if ('') { $t = 9; } } echo $t;",
        );
        for run_instruction in &if_steps {
            if let RunInstruction::JumpAlways { target_index } = run_instruction {
                assert!(!matches!(
                    if_steps[*target_index as usize],
                    RunInstruction::JumpAlways { .. }
                ));
            }
        }
        for (script_source, php_output) in [
            // A float, then a string, in the test of a `while`.
            (
                "<?php $n = 0; for ($i = 0; $i < 3; $i++) { $d = $i == 1 ? 2.5 : ($i == 2 ? '3' : 2); while ($d > 0) { $n++; $d--; } echo $d, ' '; } echo $n;",
                "0 -0.5 0 8",
            ),
            // Two additions on a float, a string of digits, `null`, and
            // past the largest whole number.
            (
                "<?php $a = 1; $b = 1; for ($i = 0; $i < 4; $i++) { if ($i == 1) { $a = 1.5; $b = '9'; } if ($i == 2) { $a = null; } if ($i == 3) { $b = PHP_INT_MAX; } $a++; $b++; echo $a, ' ', $b, ' '; }",
                "2 2 2.5 10 1 11 2 9.2233720368548E+18 ",
            ),
        ] {
            assert_eq!(
                run_source_text(script_source).as_deref(),
                Ok(php_output),
                "{script_source}"
            );
        }
    }

    /// The last `if` of a loop, with what it and its `else` do, joins the
    /// loop's end; so do two comparisons, and two additions. An empty loop
    /// turns inside its step.
    #[test]
    fn joins_comparisons_with_loop_ends() {
        let copy_steps = create_script_steps(
            b"<?php $m = 0; $n = 9; for ($i = 0; $i < $n; $i++) { if ($i > $m) { $m = $i; } } echo $m;",
        );
        assert!(copy_steps.iter().any(|run_instruction| matches!(
            run_instruction,
            RunInstruction::JumpLoopEnd {
                right_value: ComparedValue::SlotValue(0),
                then_step: SmallStep::CopySlot {
                    target_slot: 0,
                    source_slot: 2
                },
                else_step: SmallStep::NoStep,
                ..
            }
        )));
        let text_steps = create_script_steps(
            b"<?php $t = 0; $w = 'abc'; for ($i = 0; $i < 9; $i++) { if ($w == 'abd') { $t++; } else { $t += 2; } } echo $t;",
        );
        assert!(text_steps.iter().any(|run_instruction| matches!(
            run_instruction,
            RunInstruction::JumpLoopEnd {
                right_value: ComparedValue::ConstantText(_),
                then_step: SmallStep::AddNumber {
                    target_slot: 0,
                    added_number: 1
                },
                else_step: SmallStep::AddNumber {
                    target_slot: 0,
                    added_number: 2
                },
                ..
            }
        )));
        let twice_steps = create_script_steps(
            b"<?php $t = 0; $a = 3; for ($i = 0; $i < 9; $i++) { if ($i > $a && $i < 7) { $t++; } } echo $t;",
        );
        assert!(twice_steps.iter().any(|run_instruction| matches!(
            run_instruction,
            RunInstruction::JumpTwiceLoopEnd {
                is_either: false,
                first_right: ComparedValue::SlotValue(1),
                second_right: ComparedValue::WholeNumber(7),
                then_step: SmallStep::AddNumber { .. },
                ..
            }
        )));
        // More than one step in the `if`, or one that changes the loop's
        // number or its limit: they run on their own.
        for script_source in [
            &b"<?php $t = 0; $a = 1; $b = 2; for ($i = 0; $i < 9; $i++) { if ($a == $b) { $t++; $a++; } } echo $t;"[..],
            b"<?php $a = 1; $b = 2; for ($i = 0; $i < 9; $i++) { if ($a == $b) { $i++; } } echo $i;",
            b"<?php $a = 1; $n = 9; for ($i = 0; $i < $n; $i++) { if ($a == $i) { $n = $a; } } echo $i;",
        ] {
            let other_steps = create_script_steps(script_source);
            assert!(other_steps.iter().any(|run_instruction| matches!(
                run_instruction,
                RunInstruction::JumpLoopEnd {
                    then_step: SmallStep::OtherSteps,
                    else_step: SmallStep::NoStep,
                    ..
                }
            )));
        }
        let while_steps = create_script_steps(
            b"<?php $t = 0; $i = 0; while ($i < 9) { $i++; $t = $t - 3; } for ($i = -9; $i < -2; $i++) { } echo $t;",
        );
        assert!(while_steps.iter().any(|run_instruction| matches!(
            run_instruction,
            RunInstruction::AddTwiceLoop {
                first_slot: 1,
                first_number: 1,
                second_slot: 0,
                second_number: -3,
                variable_slot: 1,
                ..
            }
        )));
        assert!(while_steps.iter().any(|run_instruction| matches!(
            run_instruction,
            RunInstruction::CountLoop {
                variable_slot: 1,
                loop_limit: LoopLimit::NumberLimit {
                    low_half: 0xFFFF_FFFE,
                    high_half: -1
                },
                ..
            }
        )));
    }
}
