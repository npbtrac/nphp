//! Interpreter mode's instructions: a [`ScriptProgram`] turned into a
//! flat list of instructions per file, over numbered slots, as PHP's own
//! compiler does. Running a flat list is several times faster than
//! walking the program's tree, and it reads variables when PHP does:
//! when the instruction that uses them runs (`$a + ($a = 5)` is 10 in
//! PHP, with `$a` read after the assignment).
//!
//! Slots: each block runs in a frame, the script's own (every file's
//! block) or a function's (its block), whose slots are its variables
//! first, by their slot in the [`ScriptProgram`], then the temporary
//! values of its expressions.
//!
//! A call is three steps, as in PHP: [`CodeInstruction::StartCall`] makes
//! the function's frame, [`CodeInstruction::PassArgument`] gives it each
//! value as soon as it is worked out, and [`CodeInstruction::FinishCall`]
//! runs the function.

use crate::array_blocks::{ArrayKey, ArrayValue};
use crate::array_functions::{MOST_LOOKED_COUNT, takes_count};
use crate::array_items::ItemValue;
use crate::array_paths::{PathAction, cast_to_array};
use crate::extension_registry::FunctionIndex;
#[cfg(not(nphp_runtime))]
use crate::looked_results::{find_joined_parts, gives_looked};
use crate::php_messages::{E_NOTICE, E_WARNING, NoticeList};
#[cfg(not(nphp_runtime))]
use crate::quick_builds::MOST_WRITTEN_PAIRS;
use crate::reference_blocks::{AskedUse, SpreadSharing};
use crate::scope_names::{ScopeNames, find_text_key};
use crate::script_program::{
    ArgumentName, ArrayElement, AskedParameter, AssignShared, AssignTarget, CapturedValue,
    ClosureCreation, CombineOperator, FixedKind, FoundArgument, FunctionBody, FunctionParameter,
    IncludeKind, LinkedPlace, LinkedVariable, LogicOperator, MatchArm, NameMap, NamedCall,
    PatternElement, ScriptConstant, ScriptExpression, ScriptFile, ScriptFunction, ScriptProgram,
    ScriptStatement, SharedCall, SharedUse, StaticStart, SwitchCase, TemplatePart, UnsetScope,
};
use crate::shared_variables::{
    SharedScope, SharedSlotMap, list_given_slots, list_shared_variables, mark_shared_variables,
};
use crate::text_functions::takes_text_count;
use crate::type_functions::find_type_names;
use crate::value_rules::{
    ARRAY_CALL_FUNCTION, ArithmeticOperator, COMPARE_TEXTS_FUNCTION, COUNT_ALIKE_FUNCTION,
    COUNT_ARGUMENTS_FUNCTION, COUNT_BYTES_FUNCTION, COUNT_FOUND_FUNCTION, COUNT_FUNCTION,
    COUNT_REPLACED_ANY_CASE_FUNCTION, COUNT_REPLACED_FUNCTION, COUNT_START_IN_FUNCTION,
    COUNT_START_OUT_FUNCTION, COUNT_WORDS_FUNCTION, CREATE_BYTE_FUNCTION, CUT_ANY_CASE_FUNCTION,
    CUT_AT_ANY_FUNCTION, CUT_FOUND_ALIAS_FUNCTION, CUT_FOUND_FUNCTION, CUT_LAST_FUNCTION,
    CUT_TEXT_FUNCTION, CastKind, ComparisonOperator, DUMP_VALUE_FUNCTION, ENDS_TEXT_FUNCTION,
    EXPORT_VALUE_FUNCTION, FIND_ANY_CASE_FUNCTION, FIND_LAST_ANY_CASE_FUNCTION, FIND_LAST_FUNCTION,
    FIND_TEXT_FUNCTION, FIRST_ARRAY_FUNCTION, FIRST_KEY_FUNCTION, FIRST_VALUE_FUNCTION,
    FORMAT_LIST_FUNCTION, FORMAT_NUMBER_FUNCTION, FORMAT_TEXT_FUNCTION, FindKind, HAS_KEY_FUNCTION,
    HOLDS_TEXT_FUNCTION, IN_ARRAY_FUNCTION, INI_ALTER_FUNCTION, INI_RESTORE_FUNCTION,
    INI_SET_FUNCTION, IS_LIST_FUNCTION, JOIN_ITEMS_ALIAS_FUNCTION, JOIN_ITEMS_FUNCTION,
    KEY_EXISTS_FUNCTION, KeyUse, LAST_KEY_FUNCTION, LAST_VALUE_FUNCTION, LIST_ARGUMENTS_FUNCTION,
    LIST_PIECES_FUNCTION, MEASURE_ALIKE_FUNCTION, MEASURE_DISTANCE_FUNCTION,
    MERSENNE_RAND_FUNCTION, NAMED_KEY_FUNCTION, NAMED_SEARCH_FUNCTION, NumberValue,
    OWN_FUNCTION_ITEMS, OffsetReadKind, PICK_KEYS_FUNCTION, PRINT_FORMAT_FUNCTION,
    PRINT_LIST_FUNCTION, PRINT_VALUE_FUNCTION, PRODUCT_FUNCTION, ParameterPlace, PointerUse,
    READ_ARGUMENT_FUNCTION, READ_BYTE_FUNCTION, READ_FIELDS_FUNCTION, READ_TOKEN_FUNCTION,
    REGISTER_SHUTDOWN_FUNCTION, REPLACE_ANY_CASE_FUNCTION, REPLACE_PART_FUNCTION,
    REPLACE_TEXTS_FUNCTION, SCAN_TEXT_FUNCTION, SEARCH_FUNCTION, SET_HANDLER_FUNCTION,
    SET_TYPE_FUNCTION, SIZE_FUNCTION, SPLIT_TEXT_FUNCTION, SPREAD_ARRAY_CALL, SPREAD_CALL,
    STARTS_TEXT_FUNCTION, SUM_FUNCTION, ScopeUse, StepDirection, TEXT_LENGTH_FUNCTION,
    TIME_LIMIT_FUNCTION, TextNumber, UNSET_KEY_FUNCTION, UNSET_SEARCH_FUNCTION, USER_CALL_FUNCTION,
    ValueBuffer, ValueView, cast_value, check_own_count, combine_text_bytes, compare_values,
    compute_arithmetic, find_array_key, find_given_name, find_named_number, find_own_default,
    find_own_name, find_own_place, find_part_number, find_unset_part, format_value, gives_results,
    is_array_function, is_change_function, is_changing_function, is_cut_part, is_integer_range,
    is_listed_name, is_number_function, is_part_function, is_text_function, is_text_operation,
    measure_text_operation, parse_numeric_text, reads_values_late, test_condition,
};
#[cfg(not(nphp_runtime))]
use crate::value_rules::{
    COUNT_RANGE_LOOK, COUNT_RESULT_LOOK, JOINED_KEY_LOOK, KEEP_ARRAY_LOOK, MERGE_FUNCTION,
    MERGE_KEYED_JOIN, MERGE_LISTED_JOIN, READ_COLUMN_LOOK, READ_FLOATS_LOOK, READ_KEYS_LOOK,
    READ_RANGE_LOOK, READ_ROWS_LOOK, READ_VALUES_LOOK, REPLACE_ITEMS_FUNCTION, REPLACE_KEYED_JOIN,
    SUM_COUNTS_LOOK, TAKE_INNER_FUNCTION, is_array_look, is_written_join,
};
pub use crate::value_rules::{CallFailure, FRAME_MEMORY_SIZE, MAX_CALL_DEPTH};
use crate::value_types::{StrictRule, TypeSet};
use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

#[path = "direct_reader.rs"]
mod direct_reader;
pub use direct_reader::read_direct_program;

/// Where an instruction finds a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueOperand {
    /// A whole number written in the script.
    ConstantValue(i64),
    /// Another value written in the script: the program's constant item
    /// `constant_index`.
    ConstantItem(u32),
    /// A variable's or a temporary value's slot. A variable's slot may
    /// have no value yet; a temporary's always has one when it is read.
    SlotValue(u32),
}

/// How much of a variable PHP takes a side of an operation for, the least
/// first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum SideRank {
    /// A value written in the script.
    WrittenValue,
    WorkedOut,
    /// What a call gives ([`ScriptExpression::is_call_result`]).
    CallResult,
    PlainVariable,
}

/// The sides of `left <operation> right` in the order PHP looks at them: it
/// turns `*`, `&`, `|` and `^` round when the right side is more of a
/// variable than the left one, which its messages show (`1 * $list` is
/// "array * int"). They are turned by the scope the operation is written
/// in: a copy of a function's body keeps them, whatever its caller passes.
fn turn_sides(
    pair_operation: PairOperation,
    (left_rank, right_rank): (SideRank, SideRank),
    (left_compiled, right_compiled): (CompiledValue, CompiledValue),
) -> (CompiledValue, CompiledValue) {
    if left_rank < right_rank
        && matches!(
            pair_operation,
            PairOperation::ComputeArithmetic(
                ArithmeticOperator::MultiplyOperator
                    | ArithmeticOperator::BitAndOperator
                    | ArithmeticOperator::BitOrOperator
                    | ArithmeticOperator::BitXorOperator
            )
        )
    {
        (right_compiled, left_compiled)
    } else {
        (left_compiled, right_compiled)
    }
}

/// What PHP takes a side of an operation for, once it is compiled.
fn find_side_rank(script_expression: &ScriptExpression, compiled_value: CompiledValue) -> SideRank {
    match script_expression {
        ScriptExpression::VariableRead { .. } => SideRank::PlainVariable,
        _ if script_expression.is_call_result() => SideRank::CallResult,
        // They give the value a variable has now, wherever it is read.
        ScriptExpression::AssignVariable { .. }
        | ScriptExpression::AssignByName { .. }
        | ScriptExpression::AssignOffset { .. }
        | ScriptExpression::CombineAssign { .. }
        | ScriptExpression::FillAssign { .. }
        | ScriptExpression::StepVariable { .. } => SideRank::WorkedOut,
        _ if !matches!(compiled_value.value_operand, ValueOperand::SlotValue(_))
            || is_written_condition(script_expression) =>
        {
            SideRank::WrittenValue
        }
        _ => SideRank::WorkedOut,
    }
}

/// Whether it is `!`, `&&` or `||` on values written in the script only.
fn is_written_condition(script_expression: &ScriptExpression) -> bool {
    match script_expression {
        ScriptExpression::NotValue(checked_value) => {
            is_constant_expression(checked_value) || is_written_condition(checked_value)
        }
        ScriptExpression::LogicValue {
            left_value,
            right_value,
            ..
        } => [left_value, right_value].into_iter().all(|side_value| {
            is_constant_expression(side_value) || is_written_condition(side_value)
        }),
        _ => false,
    }
}

/// How many parts of a string [`CodeInstruction::JoinParts`] joins.
pub const JOINED_PART_COUNT: usize = 8;

/// The most values [`CodeInstruction::CallExtension`] gives.
pub const SHORT_ARGUMENT_COUNT: usize = MOST_LOOKED_COUNT as usize;

/// In [`CodeInstruction::CallExtension`]: the call's file has
/// `declare(strict_types=1)`.
pub const STRICT_CALL_BIT: u8 = 1 << 7;

/// In [`CodeInstruction::ChangeArray`]: the values are those of an array.
pub const SPREAD_CHANGE_BIT: u8 = 1;
/// Where the bits of a [`CodeInstruction::ChangeArray`] that takes an inner
/// array ([`TAKE_INNER_FUNCTION`]) have its place, between those two.
pub const INNER_PLACE_SHIFT: u8 = 1;
/// The places those bits have room for.
#[cfg(not(nphp_runtime))]
const INNER_PLACE_COUNT: usize = 1 << 6;

/// The values of a call that looks at them where they are
/// ([`CodeInstruction::CallExtension`], [`CodeInstruction::CallArray`]).
struct CallOperands {
    argument_items: [PartOperand; SHORT_ARGUMENT_COUNT],
    argument_count: u8,
    /// The lines of the first two that are variables, 0 for others.
    operand_lines: [u32; 2],
    call_bits: u8,
}

impl CallOperands {
    fn create_array_call(&self, function_number: i64, target_slot: u32) -> CodeInstruction {
        CodeInstruction::CallArray {
            target_slot,
            function_place: (FIRST_ARRAY_FUNCTION - function_number) as u8,
            argument_count: self.argument_count,
            call_bits: self.call_bits,
            argument_items: self.argument_items,
        }
    }
}

/// One part of [`CodeInstruction::JoinParts`] in 4 bytes, so that as many
/// as an instruction has room for are joined at once: a constant item
/// (with the top bit set), a slot, or none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartOperand(u32);

impl PartOperand {
    pub const NO_PART: PartOperand = PartOperand(u32::MAX);
    /// A float that is NAN, whose warning was given: the text `NAN`.
    pub const NAN_TEXT: PartOperand = PartOperand(u32::MAX - 1);
    /// An array, whose warning was given: the text `Array`.
    pub const ARRAY_TEXT: PartOperand = PartOperand(u32::MAX - 2);
    const CONSTANT_FLAG: u32 = 1 << 31;

    /// The part for an operand; `None` for a whole number, which is a
    /// constant item here.
    pub fn create_part(value_operand: ValueOperand) -> Option<PartOperand> {
        match value_operand {
            ValueOperand::SlotValue(slot_index) => Some(PartOperand(slot_index)),
            ValueOperand::ConstantItem(constant_index) => {
                Some(PartOperand(constant_index | PartOperand::CONSTANT_FLAG))
            }
            ValueOperand::ConstantValue(_) => None,
        }
    }

    /// The slot it is; `None` for anything else.
    #[inline(always)]
    pub fn find_slot(self) -> Option<u32> {
        (self.0 & PartOperand::CONSTANT_FLAG == 0).then_some(self.0)
    }

    /// The index of the constant item it is; past them all for no part and
    /// for the two texts above.
    #[inline(always)]
    pub fn find_constant_index(self) -> usize {
        (self.0 & !PartOperand::CONSTANT_FLAG) as usize
    }

    /// The operand; `None` for no part and for the two texts above.
    #[inline(always)]
    pub fn find_operand(self) -> Option<ValueOperand> {
        if self.0 & PartOperand::CONSTANT_FLAG == 0 {
            return Some(ValueOperand::SlotValue(self.0));
        }
        (self.0 < PartOperand::ARRAY_TEXT.0).then_some(ValueOperand::ConstantItem(
            self.0 & !PartOperand::CONSTANT_FLAG,
        ))
    }
}

/// A [`ValueOperand`] kept in 8 bytes, where 16 would make every
/// instruction larger: a whole number is a constant item too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoredOperand {
    ConstantItem(u32),
    SlotValue(u32),
}

impl StoredOperand {
    /// No value: what [`CodeInstruction::ChangePath`] does takes none.
    pub const NO_VALUE: StoredOperand = StoredOperand::ConstantItem(u32::MAX);

    pub fn find_operand(self) -> ValueOperand {
        match self {
            StoredOperand::ConstantItem(constant_index) => {
                ValueOperand::ConstantItem(constant_index)
            }
            StoredOperand::SlotValue(slot_index) => ValueOperand::SlotValue(slot_index),
        }
    }
}

/// [`CodeInstruction::CheckType`] of what a function returns.
pub const RETURNED_VALUE: u32 = u32::MAX;

/// [`CodeInstruction::WriteOffset`] with no use for what it writes.
pub const NO_RESULT_SLOT: u32 = u32::MAX;

/// The `frame_index` of a step on a variable found by its name that is
/// one of the script's own scope, whatever frame runs
/// (`$GLOBALS[<name>]`).
pub const GLOBAL_FRAME: u32 = u32::MAX;

/// The constant items from here on, which no program has, stand for the
/// names in `$GLOBALS[<name>]` while a program is compiled.
const GLOBAL_NAME_BASE: u32 = 1 << 30;

/// The index of the name such an operand stands for; `None` for any other.
fn find_global_name(name_operand: ValueOperand) -> Option<usize> {
    match name_operand {
        ValueOperand::ConstantItem(constant_index) => constant_index
            .checked_sub(GLOBAL_NAME_BASE)
            .map(|name_index| name_index as usize),
        _ => None,
    }
}

/// The frame of an include whose file has to be the one that was read
/// ([`ScriptProgram::keeps_files`]).
pub const NO_CHANGED_FRAME: u32 = u32::MAX;

/// Where an include whose file may be read again is
/// ([`CodeInstruction::IncludeFile`]): its name as written (a constant of
/// the program), its frame ([`NO_CHANGED_FRAME`] when another file stops
/// the run), its file and its line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckedPlace {
    pub name_index: u32,
    pub frame_index: u32,
    pub file_index: u32,
    pub line_number: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeInstruction {
    /// Prints text outside the tags: the program's text item `text_index`.
    PrintText {
        text_index: u32,
    },
    EchoValue {
        echo_operand: ValueOperand,
    },
    CopyValue {
        target_slot: u32,
        source_operand: ValueOperand,
    },
    /// `target = left <operator> right`.
    ArithmeticValue {
        arithmetic_operator: ArithmeticOperator,
        target_slot: u32,
        left_operand: ValueOperand,
        right_operand: ValueOperand,
    },
    /// `target = container[key]`: an array's element, or the character at
    /// `key` of a string, as a string of one byte. Anything else gives what
    /// PHP gives, with its warning; a quiet read (`??`, `isset`) gives
    /// `null` with none, and the container may be a variable with no value.
    ReadOffset {
        target_slot: u32,
        container_operand: ValueOperand,
        key_operand: ValueOperand,
        read_kind: OffsetReadKind,
        /// The next instruction compares what is read with a string of one
        /// byte ([`find_character_jump`]), and nothing else reads it.
        is_compared: bool,
    },
    /// The parts of a string with variables in it, joined at once: the
    /// string is made once, at its full length. A part with no value is
    /// warned about in its turn, at the instruction's own line.
    JoinParts {
        target_slot: u32,
        part_items: [PartOperand; JOINED_PART_COUNT],
    },
    /// A call of a function of an extension that the script names
    /// (`extension_registry.rs`), which takes few values and doesn't call
    /// the script: they are looked at where they are, none copied.
    CallExtension {
        target_slot: u32,
        function_index: FunctionIndex,
        argument_count: u8,
        /// [`STRICT_CALL_BIT`], and a bit for each value that is a
        /// temporary one, let go of after the call.
        call_bits: u8,
        argument_items: [PartOperand; SHORT_ARGUMENT_COUNT],
    },
    /// A call of a function on arrays that the script names
    /// (`array_functions.rs`), with as many values as it takes: they are
    /// looked at where they are, so no array is copied to be searched.
    CallArray {
        target_slot: u32,
        /// How far its number is below [`FIRST_ARRAY_FUNCTION`].
        function_place: u8,
        argument_count: u8,
        /// As [`CodeInstruction::CallExtension`]'s.
        call_bits: u8,
        argument_items: [PartOperand; SHORT_ARGUMENT_COUNT],
    },
    /// A call of any other function of an extension that the script names,
    /// with its values in slots of their own; one with no value was left
    /// out before one given by name.
    CallExtensionSlots {
        target_slot: u32,
        function_index: FunctionIndex,
        is_strict: bool,
        argument_slot: u32,
        argument_count: u32,
    },
    /// `target = container[key][key]...`, two keys or more: they are the
    /// `key_count` [`CodeInstruction::PathKey`]s that follow. The arrays
    /// on the way are looked in where they are: none is shared, so that
    /// writing in one later copies nothing.
    ReadPath {
        target_slot: u32,
        container_operand: ValueOperand,
        read_kind: OffsetReadKind,
        key_count: u32,
    },
    /// Changes what is at the end of a path in the variable or temporary
    /// value `container_slot`, which may have no value: `$list[key][] =
    /// source`, `$list[key]++`, `unset($list[key])`. The keys are the
    /// `key_count` [`CodeInstruction::PathKey`]s that follow. The value it
    /// has goes to `result_slot`, unless it is [`NO_RESULT_SLOT`].
    ChangePath {
        result_slot: u32,
        container_slot: u32,
        stored_operand: StoredOperand,
        path_action: PathAction,
        key_count: u32,
        is_moved: bool,
    },
    /// A key of the [`CodeInstruction::ReadPath`] or
    /// [`CodeInstruction::ChangePath`] before it, which reads it; never
    /// run by itself. `None` for `[]`.
    PathKey {
        key_operand: Option<ValueOperand>,
    },
    /// `target = []`, with room for `element_count` elements: a table
    /// when `has_keys` (one of the keys written is a string that is no
    /// whole number), a list to start with otherwise, as PHP's array is.
    /// 0 elements: one with a key, which makes the array's block.
    /// What [`CodeInstruction::AddElement`] adds to.
    StartArray {
        target_slot: u32,
        element_count: u32,
        has_keys: bool,
    },
    /// `<key> => <source>` or `<source>` of an array being made in the
    /// temporary value `target_slot`.
    AddElement {
        target_slot: u32,
        source_operand: ValueOperand,
        key_operand: Option<ValueOperand>,
        is_moved: bool,
    },
    /// `...<source>` of an array being made in the temporary value
    /// `target_slot`: the elements of the source's. `later_count`: how
    /// many elements are written after it; `is_call`: the array is of the
    /// values of a call.
    SpreadArray {
        target_slot: u32,
        source_operand: ValueOperand,
        later_count: u32,
        is_call: bool,
    },
    /// The element at a place of an array being made in the temporary value
    /// `target_slot`, a copy of a constant with every key in its place.
    SetPlace {
        target_slot: u32,
        source_operand: ValueOperand,
        place_index: u32,
        is_moved: bool,
    },
    /// `target = source`, a temporary value which has none after.
    MoveValue {
        target_slot: u32,
        source_slot: u32,
    },
    /// `target = count(source)`, or `sizeof(source)`.
    CountItems {
        target_slot: u32,
        source_operand: ValueOperand,
        is_size_name: bool,
        is_moved: bool,
    },
    /// `$list[key] = source`, in the variable or temporary value
    /// `container_slot`, which may have no value. What is written goes to
    /// `result_slot`, unless it is [`NO_RESULT_SLOT`].
    WriteOffset {
        result_slot: u32,
        container_slot: u32,
        key_operand: ValueOperand,
        stored_operand: StoredOperand,
        is_moved: bool,
    },
    /// A warning or a deprecation of how a file is written: the program's
    /// text item `text_index`, of `error_level`.
    GiveNotice {
        error_level: u32,
        text_index: u32,
    },
    /// `target = left . right`.
    JoinValues {
        target_slot: u32,
        left_operand: ValueOperand,
        right_operand: ValueOperand,
    },
    /// `target = left <comparison> right`: `true` or `false`.
    CompareValues {
        comparison_operator: ComparisonOperator,
        target_slot: u32,
        left_operand: ValueOperand,
        right_operand: ValueOperand,
    },
    /// `target = !source`.
    NotValue {
        target_slot: u32,
        source_operand: ValueOperand,
    },
    /// `target = (int)source` and the other casts.
    CastValue {
        cast_kind: CastKind,
        target_slot: u32,
        source_operand: ValueOperand,
    },
    /// `unset($name)`: the variable has no value any more. For a variable
    /// of a copied body, when the body ends (`keeps_room`), which is
    /// written before it is read again: a small list of its own may stay
    /// there with no value in it, for the next call to fill.
    UnsetSlot {
        variable_slot: u32,
        keeps_room: bool,
    },
    /// `unset($$name)`: the variable of the frame `frame_index` whose name
    /// is the text of `name_operand`, if there is one.
    UnsetByName {
        name_operand: ValueOperand,
        frame_index: u32,
    },
    /// `$name++` or `$name--` whose value isn't used.
    StepSlot {
        variable_slot: u32,
        step_direction: StepDirection,
    },
    /// `target = $name++` or `$name--`: the value before.
    StepInto {
        target_slot: u32,
        variable_slot: u32,
        step_direction: StepDirection,
    },
    /// `target = rand(min, max)`.
    RandomInto {
        target_slot: u32,
        minimum_operand: ValueOperand,
        maximum_operand: ValueOperand,
    },
    /// `target = include '<name>'`: runs the program's file
    /// `file_index`; `target` gets the value of its `return`, or 1. With
    /// `include_once` and `require_once`, a file that ran already (by any path) doesn't run again,
    /// and `target` gets `true`.
    IncludeFile {
        file_index: u32,
        target_slot: u32,
        include_kind: IncludeKind,
        /// In interpreter mode, where the include is, for a file that
        /// changed since it was read.
        checked_place: Option<CheckedPlace>,
    },
    JumpTo {
        target_index: u32,
    },
    /// Goes to `target_index` when `left <comparison> right` is
    /// `jump_when`.
    JumpIfCompare {
        comparison_operator: ComparisonOperator,
        jump_when: bool,
        left_operand: ValueOperand,
        right_operand: ValueOperand,
        target_index: u32,
    },
    /// Goes to `target_index` when the value counts as `jump_when`.
    JumpIfValue {
        condition_operand: ValueOperand,
        jump_when: bool,
        target_index: u32,
    },
    /// Goes to `target_index` when the variable or temporary value in
    /// `checked_slot` has a value that isn't `null` (`jump_when`: `??`), or
    /// when it has none or is `null` (not `jump_when`: `isset`); one with
    /// no value gives no warning.
    JumpIfPresent {
        checked_slot: u32,
        jump_when: bool,
        target_index: u32,
    },
    /// Goes to `target_index` when a slot of the frame that runs has a
    /// reference: one from `first_slot` on whose bit of `slot_bits` is set.
    /// Without `starts_loop` none had one before the last statement.
    /// `count_slot` has how many references there were when it last found
    /// none ([`crate::reference_blocks::count_links`]).
    #[cfg(not(nphp_runtime))]
    JumpIfShared {
        starts_loop: bool,
        looks_for_handler: bool,
        first_slot: u32,
        slot_bits: u64,
        count_slot: u32,
        target_index: u32,
    },
    /// Goes to `target_index` when left < right.
    JumpIfLess {
        left_operand: ValueOperand,
        right_operand: ValueOperand,
        target_index: u32,
    },
    /// Starts a call of the program's function `function_index`: a new
    /// frame, with no values yet. Stops the script when no file declares
    /// the function.
    StartCall {
        function_index: u32,
    },
    /// Gives the call started last its value `argument_index`: the
    /// parameter of that index gets a copy; a value past the last
    /// parameter is only read.
    PassArgument {
        function_index: u32,
        argument_index: u32,
        argument_operand: ValueOperand,
        /// A temporary value read for the last time: moved, not shared.
        is_moved: bool,
    },
    /// Runs the function of the call started last, which got
    /// `argument_count` values, and puts what it gives in `target_slot`.
    /// Stops the script when it got fewer values than it has parameters,
    /// or when calls nest deeper than [`MAX_CALL_DEPTH`].
    FinishCall {
        function_index: u32,
        argument_count: u32,
        target_slot: u32,
        /// Whether a parameter before the last value has none yet: the
        /// function gives it its default value.
        leaves_gap: bool,
    },
    /// Ends the function that runs: the call gives the value of
    /// `return_operand`.
    ReturnValue {
        return_operand: ValueOperand,
    },
    /// No arm of a `match` takes the value of `subject_operand` (`null`
    /// for a variable with no value): PHP's error.
    StopUnmatched {
        subject_operand: ValueOperand,
    },
    /// `return` at the top level of a file (or of the code `eval` runs):
    /// ends it, and its include (or `eval`) gives a copy of the value of
    /// `return_operand`; the script's own file ends the script.
    ReturnFromFile {
        return_operand: ValueOperand,
    },
    /// `target = eval(code)`: reads the text of `code_operand` as PHP
    /// code and runs it in the frame `frame_index` (the scope that runs),
    /// which shares its variables. The code's messages name the file
    /// `file_index` and `line_number`, the line of the `eval`.
    EvalCode {
        target_slot: u32,
        code_operand: ValueOperand,
        frame_index: u32,
        file_index: u32,
        line_number: u32,
    },
    /// `target = include <path>`: reads the file the text of
    /// `path_operand` names when it runs, and runs it in the frame
    /// `frame_index`, as [`CodeInstruction::EvalCode`] runs its code.
    IncludePath {
        target_slot: u32,
        path_operand: ValueOperand,
        frame_index: u32,
        file_index: u32,
        line_number: u32,
        include_kind: IncludeKind,
    },
    /// Switches on a function an included file declares, when its
    /// `include` runs, or one declared inside an `if`, a loop or a
    /// function, when its declaration does; stops the script when its
    /// name is taken already (the file is included a second time).
    DeclareFunction {
        function_index: u32,
    },
    /// `target = current(source)` and the others of an array's own pointer.
    /// Those that move it change the array where it is: `source` is a slot
    /// then, whose variable may have no value.
    UsePointer {
        target_slot: u32,
        source_operand: ValueOperand,
        pointer_use: PointerUse,
        is_moved: bool,
    },
    /// `next(<value>)` or `array_push(<value>, ...)` of a value that is no
    /// variable: PHP's error, for the function of this number.
    RefuseReference {
        function_number: i32,
    },
    /// `target = array_push(changed, ...)` and the others that change the
    /// array of a variable (`array_builders.rs`), whose slot, or a
    /// reference to it, is `changed_slot`; it may have no value. The
    /// values after it are in slots of their own, from `argument_slot` on,
    /// and are gone after the call; or in one array there
    /// ([`SPREAD_CHANGE_BIT`]). `target_slot` may be [`NO_RESULT_SLOT`].
    ChangeArray {
        target_slot: u32,
        changed_slot: u32,
        argument_slot: u32,
        argument_count: u32,
        /// How far its number is below [`FIRST_ARRAY_FUNCTION`].
        function_place: u8,
        /// [`STRICT_CALL_BIT`] and [`SPREAD_CHANGE_BIT`]; or a place
        /// ([`INNER_PLACE_SHIFT`]).
        call_bits: u8,
    },
    /// `name(<value>)` of a value that is no variable, for a parameter
    /// `&$name`: PHP's error.
    RefuseArgument {
        function_index: u32,
        parameter_index: u32,
    },
    /// The same of a variable nphp can't give so yet, or (`is_call`) of a
    /// function that calls another.
    RefuseUnbuilt {
        is_call: bool,
    },
    /// The start of a `foreach` over `source`: the array, or `[]` with
    /// PHP's warning for any other value, goes into `list_slot`, and the
    /// first place to look at into the slot after it.
    StartWalk {
        list_slot: u32,
        source_operand: ValueOperand,
        is_moved: bool,
    },
    /// The next turn of a `foreach` over the array in `list_slot`: gives
    /// `value_slot` the next element's value and `key_slot` its key (or
    /// [`NO_RESULT_SLOT`]), and jumps; goes on after the last one.
    WalkNext {
        list_slot: u32,
        value_slot: u32,
        key_slot: u32,
        target_index: u32,
    },
    /// Goes to `target_index` when the program's function `function_index`
    /// isn't switched on: a call of a name that several bodies have looks
    /// at them one by one ([`BlockCompiler::compile_program_call`]).
    JumpUnlessDeclared {
        function_index: u32,
        target_index: u32,
    },
    /// Goes to `target_index` when the temporary value in `checked_slot`
    /// isn't an array.
    JumpUnlessArray {
        checked_slot: u32,
        target_index: u32,
    },
    /// Goes to `target_index` when `checked_slot` holds no closure of the
    /// program's function `function_index`, or one that lacks a value: a
    /// call of a value that is most likely that function
    /// ([`BlockCompiler::compile_value_calls`]). `is_named`: the function
    /// has a name (`name(...)`).
    #[cfg(not(nphp_runtime))]
    JumpUnlessClosure {
        checked_slot: u32,
        function_index: u32,
        is_named: bool,
        target_index: u32,
    },
    /// Stops the script when the program's function `function_index` isn't
    /// switched on: the start of a call whose body is copied.
    CheckDeclared {
        function_index: u32,
    },
    /// `target = $$name`: the variable of the frame `frame_index` whose
    /// name is the text of `name_operand`. One with no value gives `null`,
    /// with PHP's warning unless `is_quiet` (`$$name ??= ...`). With
    /// `is_taken`, an array is moved: the variable has `[]` until the
    /// [`Self::WriteByName`] after its change gives it back, so that it is
    /// changed where it is, with no copy.
    ReadByName {
        target_slot: u32,
        name_operand: ValueOperand,
        frame_index: u32,
        is_quiet: bool,
        is_taken: bool,
    },
    /// `$$name = source`: the variable of the frame `frame_index` whose
    /// name is the text of `name_operand` gets a copy of the value, and is
    /// made when the frame has none of that name.
    WriteByName {
        name_operand: ValueOperand,
        source_operand: ValueOperand,
        frame_index: u32,
    },
    /// `target = $GLOBALS['name']`, a variable of the script's own scope,
    /// known when the script is read: as [`Self::ReadByName`].
    ReadGlobal {
        target_slot: u32,
        global_slot: u32,
        is_quiet: bool,
        is_taken: bool,
    },
    /// The variable of the frame `frame_index` whose name is the text of
    /// `name_operand`, made with `null` when it has no value: `linked_slot`
    /// gets its reference, or, with `is_stored`, it gets the one that is
    /// there, which goes (or the value, when that is no reference). With a
    /// `checked_slot`, not [`NO_RESULT_SLOT`], only for a name that is a
    /// string and that of no variable of the frame `own_frame`, the one
    /// that runs: the slot says whether it is, and nothing else happens
    /// for another.
    LinkByName {
        linked_slot: u32,
        name_operand: ValueOperand,
        frame_index: u32,
        is_stored: bool,
        checked_slot: u32,
        own_frame: u32,
    },
    /// `$GLOBALS['name'] = source`.
    WriteGlobal {
        global_slot: u32,
        source_operand: ValueOperand,
    },
    /// `unset($GLOBALS['name'])`.
    UnsetGlobal {
        global_slot: u32,
    },
    /// `global $name`, of a variable that is the script's own for the whole
    /// function: `null` when it has no value.
    FillGlobal {
        global_slot: u32,
    },
    /// `global $name` or `static $name`: [`Self::ShareSlot`], with the
    /// source in the script's own frame.
    ShareGlobal {
        target_slot: u32,
        global_slot: u32,
    },
    /// `target = $name`, a variable of the frame used with `&`, which may
    /// have a reference: as [`Self::ReadByName`].
    ReadShared {
        target_slot: u32,
        variable_slot: u32,
        frame_index: u32,
        is_quiet: bool,
        is_taken: bool,
    },
    /// `$name = source`, a variable used with `&`: its reference's value
    /// changes, when it has one.
    WriteShared {
        variable_slot: u32,
        source_operand: ValueOperand,
    },
    /// The start of a `foreach` by reference: over the array of the
    /// variable in `walked_slot`, or, when that is `list_slot`, of the
    /// variable whose reference is there, or a value with no variable. The
    /// slot after `list_slot` is the loop's record (`walk_records.rs`).
    StartSharedWalk {
        list_slot: u32,
        walked_slot: u32,
    },
    /// The next turn of a `foreach` by reference: as [`Self::WalkNext`],
    /// but `value_slot` becomes the element itself.
    WalkShared {
        list_slot: u32,
        walked_slot: u32,
        value_slot: u32,
        key_slot: u32,
        target_index: u32,
    },
    /// Before the turns of a `foreach` by reference that only calculate
    /// with numbers, which change the elements where they are and need no
    /// reference: `plain_slot` gets the first element. On to
    /// `target_index`, the [`Self::WalkShared`], when it is no number, or
    /// one of the slots the turns read has none.
    StartPlainWalk {
        list_slot: u32,
        walked_slot: u32,
        plain_slot: u32,
        read_slots: [u32; MAX_PLAIN_READS],
        target_index: u32,
    },
    /// The end of such a turn: `plain_slot` goes to its element, and gets
    /// the next one, whose turn starts at `target_index`. When that is no
    /// number, or there is none, the element of this turn becomes the
    /// reference `value_slot` has, and the [`Self::WalkShared`] after this
    /// goes on.
    TurnPlainWalk {
        list_slot: u32,
        walked_slot: u32,
        value_slot: u32,
        plain_slot: u32,
        target_index: u32,
    },
    /// The end of a `foreach` by reference, by any way out of it.
    EndSharedWalk {
        list_slot: u32,
    },
    /// Before `...$name` is read, with `source_slot` (or
    /// [`NO_RESULT_SLOT`]): the variable's elements that the call takes by
    /// reference become references; the call's values before them are in
    /// `array_slot`, if any. Before the call, with none: the array of its
    /// values in `array_slot` gets them as the function takes them.
    ShareSpread {
        array_slot: u32,
        source_slot: u32,
        sharing_source: SharingSource,
    },
    /// Asks the function whose number is in `callee_slot` about a parameter,
    /// when it is one of other code than the program's
    /// ([`crate::shared_arguments::describe_sharing`]): 1 goes to
    /// `target_slot` when it takes a reference, 0 when it doesn't or is the
    /// program's own. `asked_use` says what else is done with a yes.
    AskParameter {
        target_slot: u32,
        callee_slot: u32,
        asked_place: AskedPlace,
        asked_use: AskedUse,
    },
    /// What a call gave, in `source_slot`: a reference becomes that of
    /// `target_slot`, any other value goes to that variable; with
    /// [`NO_RESULT_SLOT`] for it, it stays where it is. Any other value
    /// gives the notice, when `text_index` says one.
    BindResult {
        target_slot: u32,
        source_slot: u32,
        text_index: Option<u32>,
    },
    /// `$target = &$source`: the source's value becomes that of a
    /// reference (`null` when it has none), which both have from now on.
    ShareSlot {
        target_slot: u32,
        source_slot: u32,
    },
    /// `target = $GLOBALS`: a new array of the script's own variables.
    ListGlobals {
        target_slot: u32,
    },
    /// `target = compact(...)`, `extract(...)` or `get_defined_vars()`,
    /// with the values of the `argument_count` slots from
    /// `argument_slot`, on the variables of the frame `frame_index`.
    UseScope {
        target_slot: u32,
        scope_use: ScopeUse,
        argument_slot: u32,
        argument_count: u32,
        frame_index: u32,
    },
    /// `compact('name')` of a variable of the scope that may have no
    /// value: its element goes to the array being made in `target_slot`,
    /// or PHP warns.
    CompactSlot {
        target_slot: u32,
        variable_slot: u32,
        name_operand: ValueOperand,
    },
    /// Finds the function the value of `name_operand` names, for a call
    /// by name (`$name(...)`, `call_user_func`): its number (as
    /// [`crate::value_rules::find_named_function`] gives it) goes to
    /// `target_slot`. Stops the script when no function can be called.
    FindFunction {
        target_slot: u32,
        name_operand: ValueOperand,
        find_kind: FindKind,
    },
    /// Calls the function whose number is in `callee_slot`, with the
    /// values of the `argument_count` slots from `argument_slot`, and puts
    /// what it gives in `target_slot`. `call_user_func` finds the
    /// function its first value names, and calls it with the others.
    CallFound {
        target_slot: u32,
        callee_slot: u32,
        argument_slot: u32,
        argument_count: u32,
    },
    /// A step of a closure (epic 19, story 5), whose value goes into
    /// `target_slot`.
    UseClosure {
        target_slot: u32,
        closure_step: ClosureStep,
    },
    /// `target = function_exists(<value>)` or `is_callable(<value>)`.
    CheckFunction {
        target_slot: u32,
        checked_operand: ValueOperand,
        find_kind: FindKind,
    },
    /// `target = <NAME>`: the constant named by the text `name_operand`
    /// (a constant item), kept by the site `cache_index` once it is read:
    /// a constant never changes. Stops the script when no `define` has
    /// made it.
    ReadConstant {
        target_slot: u32,
        name_operand: ValueOperand,
        cache_index: u32,
    },
    /// The start of `@`: the level of errors reported goes into
    /// `saved_slot`, and only the errors that end the script are
    /// reported from now on.
    SilenceStart {
        saved_slot: u32,
    },
    /// The end of `@`: the level kept in `saved_slot` comes back, unless
    /// the script changed it meanwhile (as PHP's `ZEND_END_SILENCE`).
    SilenceEnd {
        saved_slot: u32,
    },
    /// `target = __FILE__` or `__DIR__`: the program's place path
    /// `place_index` ([`BytecodeProgram::place_path_items`]).
    LoadPlacePath {
        target_slot: u32,
        place_index: u32,
    },
    /// Gives the parameter `parameter_slot` its default value, one written
    /// in the script, when the call gave it none. A function's block starts
    /// with those of its parameters that have one, in order.
    FillParameter {
        parameter_slot: u32,
        default_operand: ValueOperand,
    },
    /// The start of a default value that is worked out: goes to
    /// `target_index` when the call gave the parameter `parameter_slot` a
    /// value, and when `cache_index` keeps the default value, which the
    /// parameter gets. The steps up to there work it out. In a call whose
    /// body is copied, the call gave no value (`is_left_out`), whatever
    /// the slot has from the copy's last turn.
    StartDefault {
        parameter_slot: u32,
        cache_index: u32,
        is_left_out: bool,
        target_index: u32,
    },
    /// The end of a default value that was worked out, in
    /// `parameter_slot`: `cache_index` keeps it for the calls after this
    /// one, but for a string or an array, which PHP works out each time.
    KeepDefault {
        parameter_slot: u32,
        cache_index: u32,
    },
    /// `target = source`, as a value of the types of a parameter of the
    /// function `function_index`, or of what it returns: a value of another
    /// type is converted by PHP's rules, or stops the script
    /// ([`crate::value_types::convert_typed_value`]). The instruction's
    /// line is the parameter's, or that of the `return`.
    CheckType {
        target_slot: u32,
        source_operand: ValueOperand,
        type_set: TypeSet,
        strict_rule: StrictRule,
        /// A temporary value read for the last time: moved, not shared.
        is_moved: bool,
        function_index: u32,
        /// The parameter, by index, or [`RETURNED_VALUE`].
        parameter_index: u32,
    },
    /// Stops the script: the function `function_index` ends with no
    /// `return`, which its type (`returned_type`) doesn't allow. The
    /// instruction's line is the function's last.
    StopReturn {
        function_index: u32,
        returned_type: TypeSet,
    },
    /// Stops the script when the function found in `callee_slot` has no
    /// parameter with the name `name_index` of the call `named_index`
    /// ([`BytecodeProgram::named_call_items`]), or the call gave it a value
    /// already.
    CheckName {
        callee_slot: u32,
        named_index: u32,
        name_index: u32,
    },
    /// A [`CodeInstruction::CallFound`] whose last values have names: the
    /// call `named_index`, whose values are those from `argument_slot`.
    CallNamed {
        target_slot: u32,
        callee_slot: u32,
        argument_slot: u32,
        named_index: u32,
    },
    /// Stops the script: the text `name_index` (a constant item) names no
    /// parameter of the function a call names, or one that has a value
    /// already (`is_repeated`).
    StopName {
        name_index: u32,
        is_repeated: bool,
    },
    /// Stops the script: the call started last gave its function values up
    /// to `argument_count`, but none to the parameter `parameter_index`,
    /// which has no default value.
    StopMissing {
        function_index: u32,
        argument_count: u32,
        parameter_index: u32,
    },
    /// Stops the script when the call gave no value to a parameter of the
    /// function that runs, and so too few
    /// ([`BytecodeProgram::few_block_items`]).
    CheckGiven {
        function_index: u32,
        parameter_index: u32,
    },
    /// Goes on in the block of the function `function_index`, which runs
    /// in the same frame: the end of a block that gave the parameters a
    /// call leaves out before its last value their default values
    /// ([`BytecodeProgram::skipped_block_items`]).
    EnterBody {
        function_index: u32,
    },
    /// `target = func_num_args()`, in a frame of the layout
    /// `frame_index`; stops the script outside a function.
    CountArguments {
        target_slot: u32,
        frame_index: u32,
    },
    /// `target = func_get_args()`, in a frame of the layout `frame_index`,
    /// or, at the start of a function, `...$target` of its parameters: the
    /// values of its call from `first_position` on, as they are now.
    ListArguments {
        target_slot: u32,
        frame_index: u32,
        first_position: u32,
        /// `&...$rest`: references stay so.
        keeps_references: bool,
    },
    /// `target = func_get_arg(<position>)`, in a frame of the layout
    /// `frame_index`; stops the script outside a function, or for a
    /// position the call didn't give.
    ReadArgument {
        target_slot: u32,
        position_operand: ValueOperand,
        frame_index: u32,
    },
}

impl CodeInstruction {
    /// Gives `visit_number` each whole number of the script the step
    /// holds, in order ([`crate::eval_code_store::KeptCode`]).
    #[inline(always)]
    pub(crate) fn visit_numbers(&mut self, visit_number: &mut dyn FnMut(&mut i64)) {
        let operand_items = match self {
            CodeInstruction::EchoValue { echo_operand } => [Some(echo_operand), None],
            CodeInstruction::CopyValue { source_operand, .. }
            | CodeInstruction::CheckType { source_operand, .. }
            | CodeInstruction::NotValue { source_operand, .. }
            | CodeInstruction::WriteGlobal { source_operand, .. }
            | CodeInstruction::WriteShared { source_operand, .. }
            | CodeInstruction::SetPlace { source_operand, .. }
            | CodeInstruction::SpreadArray { source_operand, .. }
            | CodeInstruction::StartWalk { source_operand, .. }
            | CodeInstruction::UsePointer { source_operand, .. }
            | CodeInstruction::CastValue { source_operand, .. } => [Some(source_operand), None],
            CodeInstruction::FillParameter {
                default_operand, ..
            } => [Some(default_operand), None],
            CodeInstruction::PassArgument {
                argument_operand, ..
            } => [Some(argument_operand), None],
            CodeInstruction::ReturnValue { return_operand }
            | CodeInstruction::ReturnFromFile { return_operand } => [Some(return_operand), None],
            CodeInstruction::ReadOffset {
                container_operand,
                key_operand,
                ..
            } => [Some(container_operand), Some(key_operand)],
            CodeInstruction::WriteOffset { key_operand, .. } => [Some(key_operand), None],
            CodeInstruction::PathKey { key_operand } => [key_operand.as_mut(), None],
            CodeInstruction::AddElement {
                source_operand,
                key_operand,
                ..
            } => [Some(source_operand), key_operand.as_mut()],
            CodeInstruction::ArithmeticValue {
                left_operand,
                right_operand,
                ..
            }
            | CodeInstruction::JoinValues {
                left_operand,
                right_operand,
                ..
            }
            | CodeInstruction::CompareValues {
                left_operand,
                right_operand,
                ..
            }
            | CodeInstruction::JumpIfCompare {
                left_operand,
                right_operand,
                ..
            }
            | CodeInstruction::JumpIfLess {
                left_operand,
                right_operand,
                ..
            } => [Some(left_operand), Some(right_operand)],
            _ => [None, None],
        };
        for value_operand in operand_items.into_iter().flatten() {
            if let ValueOperand::ConstantValue(step_number) = value_operand {
                visit_number(step_number);
            }
        }
    }

    /// Where an instruction that gives a value puts it.
    fn set_target(&mut self, wanted_slot: u32) {
        match self {
            CodeInstruction::CopyValue { target_slot, .. }
            | CodeInstruction::ArithmeticValue { target_slot, .. }
            | CodeInstruction::ReadOffset { target_slot, .. }
            | CodeInstruction::ReadPath { target_slot, .. }
            | CodeInstruction::CountItems { target_slot, .. }
            | CodeInstruction::UsePointer { target_slot, .. }
            | CodeInstruction::JoinParts { target_slot, .. }
            | CodeInstruction::CallExtension { target_slot, .. }
            | CodeInstruction::CallArray { target_slot, .. }
            | CodeInstruction::ChangeArray { target_slot, .. }
            | CodeInstruction::CallExtensionSlots { target_slot, .. }
            | CodeInstruction::JoinValues { target_slot, .. }
            | CodeInstruction::CompareValues { target_slot, .. }
            | CodeInstruction::CastValue { target_slot, .. }
            | CodeInstruction::StepInto { target_slot, .. }
            | CodeInstruction::RandomInto { target_slot, .. }
            | CodeInstruction::IncludePath { target_slot, .. }
            | CodeInstruction::ReadByName { target_slot, .. }
            | CodeInstruction::ReadGlobal { target_slot, .. }
            | CodeInstruction::ReadShared { target_slot, .. }
            | CodeInstruction::ListGlobals { target_slot }
            | CodeInstruction::UseScope { target_slot, .. }
            | CodeInstruction::CallFound { target_slot, .. }
            | CodeInstruction::CallNamed { target_slot, .. }
            | CodeInstruction::CheckFunction { target_slot, .. }
            | CodeInstruction::UseClosure { target_slot, .. }
            | CodeInstruction::ReadConstant { target_slot, .. }
            | CodeInstruction::LoadPlacePath { target_slot, .. } => *target_slot = wanted_slot,
            _ => unreachable!("the instruction gives no value"),
        }
    }
}

/// Who says what a call with `...$values` gives by reference
/// ([`crate::reference_blocks::SpreadSharing`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharingSource {
    /// The bytes of one of the program's strings.
    WrittenText(u32),
    /// The function whose number is in the slot, when it is one of other
    /// code, called in this way.
    FoundCallee { callee_slot: u32, sharing_way: u8 },
}

/// The parameter a [`CodeInstruction::AskParameter`] asks about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskedPlace {
    PlaceNumber(u32),
    /// The one with the name that is this string of the program's.
    NamedText(u32),
    /// Anything the function takes or gives by reference.
    AnyPlace,
}

/// What a [`CodeInstruction::UseClosure`] does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClosureStep {
    /// Makes a closure of the function `function_index` with the values
    /// of the `value_count` slots from `first_slot`, which it takes: one
    /// may have none.
    CreateClosure {
        function_index: u32,
        first_slot: u32,
        value_count: u32,
        /// Whether the function is one of code that arrived while the
        /// script runs.
        is_arriving: bool,
    },
    /// `name(...)`: a closure of the function whose number is in
    /// `callee_slot`, or the closure itself that it is.
    GiveFunction { callee_slot: u32 },
    /// `name(...)` of the program's function `function_index`, which is on
    /// from the start: nothing is looked for.
    #[cfg(not(nphp_runtime))]
    NameFunction { function_index: u32 },
    /// A copy of the variable in `source_slot`, or no value when it has
    /// none.
    CopyIfSet { source_slot: u32 },
    /// Makes the value in the target one with a reference of its own.
    WrapValue,
    /// The number of the program's function that the number in
    /// `callee_slot` calls: a closure's has one of its own.
    ReadNumber { callee_slot: u32 },
    /// The start of a closure's function: the value `value_index` of the
    /// closure that is called. `is_set`: it has one for sure.
    TakeValue { value_index: u32, is_set: bool },
    /// The same of the closure in `closure_slot`, in the copy of its
    /// function's body: a `use (&$name)` gives the reference.
    #[cfg(not(nphp_runtime))]
    CopyTaken { closure_slot: u32, value_index: u32 },
}

impl CallFailure {
    /// The message, the same in both modes.
    pub fn create_message(
        self,
        function_name: &str,
        (argument_count, parameter_count): (u32, u32),
        other_place: Option<(&str, u32)>,
    ) -> String {
        let mut error_message = String::new();
        let _ = self.write_message(
            function_name.as_bytes(),
            (argument_count, parameter_count),
            other_place.map(|(place_file, place_line)| (place_file.as_bytes(), place_line)),
            &mut error_message,
        );
        error_message
    }
}

/// The lines of an instruction, for error messages: its own, and the
/// lines of the variables it reads, in the order of its operands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InstructionPlace {
    pub instruction_line: u32,
    pub operand_lines: [u32; 2],
    /// For an instruction of a function's body that a call copied into
    /// its caller: the call, by its index in
    /// [`BytecodeProgram::inline_site_items`] plus 1; 0 for none.
    pub inline_site: u32,
}

impl InstructionPlace {
    /// The line of a step: its own, or else that of the first value it
    /// reads that has one; 0 for none. Where the time limit stops a
    /// script (epic 16, story 6).
    pub fn find_step_line(self) -> u32 {
        [self.instruction_line]
            .into_iter()
            .chain(self.operand_lines)
            .find(|&line_number| line_number != 0)
            .unwrap_or(0)
    }
}

/// A call whose function's body is copied into its caller: what a stack
/// trace shows for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineSite {
    pub function_index: u32,
    pub call_line: u32,
    /// Where the body's slots start in the caller's frame.
    pub slot_offset: u32,
    /// Where each parameter's value is: its own slot, or the value it
    /// reads where it is.
    pub parameter_operands: Vec<ValueOperand>,
    /// The call of `call_user_func` that makes this one, when it gives
    /// values by name: a trace shows it too.
    pub user_call: Option<Box<UserCall>>,
    /// The copied call whose body makes this one, by its index plus 1; 0
    /// for none.
    pub outer_site: u32,
}

/// A call of `call_user_func` that names its function in the script and
/// gives values by name, as a stack trace shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserCall {
    /// The function's name, as the call writes it.
    pub callback_name: Vec<u8>,
    /// The parameter each of its other values is for, by index, and the
    /// value's name (empty for none), in the order they are written.
    pub value_items: Vec<(u32, String)>,
}

/// One file's instructions, or one function's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeBlock {
    pub instruction_items: Vec<CodeInstruction>,
    /// The place of each instruction, by index.
    pub place_items: Vec<InstructionPlace>,
    /// The file the instructions come from, for messages.
    pub file_index: usize,
    /// The frame the block runs in, by its index in `frame_items`.
    pub frame_index: usize,
    /// The function whose body the block is; `None` for a file's block,
    /// which may run in a function's frame too.
    pub body_function: Option<usize>,
}

/// The slots of a frame: the script's own, or a function's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameLayout {
    /// How many slots are variables (the first ones).
    pub variable_count: u32,
    /// Variables and temporary values together.
    pub slot_count: u32,
    /// The function whose frame it is; `None` for the script's own.
    pub function_index: Option<usize>,
    /// For a frame whose variables are found by name (`$$name`): the
    /// slot, after the temporary values, where the variables made by
    /// name are kept. Compiled code keeps a pointer there; interpreter
    /// mode leaves it empty and keeps them aside.
    pub name_store_slot: Option<u32>,
    /// For a function's frame that asks for the values of its call
    /// (`func_num_args`, `func_get_arg`): the first of two slots, after
    /// the temporary values: how many values the call gave, then (in
    /// compiler mode) where those past the parameters are kept.
    /// Interpreter mode keeps those at the frame's end.
    pub argument_list_slot: Option<u32>,
}

/// The variables of a frame that surely have a value when each
/// instruction of a block starts, as [`find_set_variables`] works them
/// out: a variable read there needs no look for PHP's "Undefined
/// variable" warning.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SetVariableMap {
    /// 64 variables to a word.
    word_count: usize,
    /// `word_count` words per instruction, by index.
    word_items: Vec<u64>,
}

impl SetVariableMap {
    /// Whether the variable in `slot_index` surely has a value when the
    /// instruction `instruction_index` starts.
    pub fn is_set_before(&self, instruction_index: usize, slot_index: u32) -> bool {
        let slot_index = slot_index as usize;
        let word_index = slot_index / 64;
        word_index < self.word_count
            && self
                .word_items
                .get(instruction_index * self.word_count + word_index)
                .is_some_and(|&set_word| set_word & (1 << (slot_index % 64)) != 0)
    }
}

/// What a call gives a function found when it runs: values with no name,
/// then values with one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedArguments {
    pub positional_count: u32,
    /// The names of the values after them, in order.
    pub argument_names: Vec<String>,
}

/// A path `__FILE__` or `__DIR__` gives ([`CodeInstruction::LoadPlacePath`]):
/// the file's or folder's, then the text joined to it in the script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceItem {
    pub place_text: String,
    pub added_bytes: Vec<u8>,
}

/// The whole program's instructions.
#[derive(Debug, Clone, PartialEq)]
pub struct BytecodeProgram {
    /// One block per file of the [`ScriptProgram`], by the same index,
    /// then one per declared function.
    pub block_items: Vec<CodeBlock>,
    /// The frames: the script's own first, then one per declared
    /// function.
    pub frame_items: Vec<FrameLayout>,
    /// Each function's block, by the function's index; `None` when no
    /// file declares it.
    pub function_block_items: Vec<Option<usize>>,
    /// The block a call with too few values runs instead, for a function
    /// some of whose parameters have a type: PHP checks the values it has
    /// before it stops. `None` for a function that needs none, or that
    /// nothing calls so.
    pub few_block_items: Vec<Option<usize>>,
    /// The block a call with names runs first when it leaves out
    /// parameters before its last value: PHP works out the default values
    /// of those, in order, before it checks any type, and those of the
    /// parameters after the last value each before its own check. `None`
    /// for a function whose checks come after them anyway, or that nothing
    /// calls so.
    pub skipped_block_items: Vec<Option<usize>>,
    /// Whether each function, by index, is on when the script starts: the
    /// script's own file's are, but for those declared inside an `if`, a
    /// loop or a function; these, and an included file's, are switched on
    /// when their declaration runs ([`CodeInstruction::DeclareFunction`]).
    pub function_start_items: Vec<bool>,
    /// The texts outside the tags, for [`CodeInstruction::PrintText`].
    pub text_items: Vec<Vec<u8>>,
    /// The values written in the script, for [`ValueOperand::ConstantItem`].
    pub constant_items: Vec<ScriptConstant>,
    /// How many places read a constant by its name, each keeping it once
    /// read ([`CodeInstruction::ReadConstant`]).
    pub constant_site_count: u32,
    /// The paths `__FILE__` and `__DIR__` give, for
    /// [`CodeInstruction::LoadPlacePath`]: each once.
    pub place_path_items: Vec<PlaceItem>,
    /// The calls whose function's body is copied into the caller
    /// ([`InstructionPlace::inline_site`]).
    pub inline_site_items: Vec<InlineSite>,
    /// Whether one of its functions can reach the script's own variables:
    /// through `$GLOBALS`, or by running code that arrives, which can.
    pub reaches_globals: bool,
    /// The script's own variables its functions write through `$GLOBALS`;
    /// `None` when they may write any of them.
    pub outside_slot_items: Option<Vec<u32>>,
    /// The values of the calls that give some by name to a function found
    /// when they run ([`CodeInstruction::CallNamed`]).
    pub named_call_items: Vec<NamedArguments>,
    /// Whether the script may set a time limit while it runs (epic 16,
    /// story 6): it calls `set_time_limit`, `ini_set`, `ini_alter` or
    /// `ini_restore`, or code that could (a function by a worked-out
    /// name, `call_user_func`, `eval`, an include of a worked-out path).
    /// A compiled program whose script can't, and that starts with no
    /// limit, has no look for the time.
    pub may_limit_time: bool,
    /// What a compiled program needs of nphp's extensions.
    #[cfg(not(nphp_runtime))]
    pub extension_needs: crate::extension_needs::ExtensionNeeds,
}

impl BytecodeProgram {
    /// Whether one of its steps makes a reference (`&`): an element of an
    /// array can be one only then.
    #[allow(dead_code)]
    pub(crate) fn makes_references(&self) -> bool {
        self.block_items.iter().any(|code_block| {
            code_block.instruction_items.iter().any(|instruction| {
                matches!(
                    instruction,
                    CodeInstruction::ShareSlot { .. }
                        | CodeInstruction::ShareGlobal { .. }
                        | CodeInstruction::LinkByName { .. }
                        | CodeInstruction::ShareSpread { .. }
                        | CodeInstruction::BindResult { .. }
                        | CodeInstruction::StartSharedWalk { .. }
                ) || matches!(instruction, CodeInstruction::ChangePath { path_action, .. }
                    if path_action.is_sharing())
            })
        })
    }

    /// Whether it is `other_program` but for the steps of its block: both
    /// are only code outside functions, so what the functions' blocks and
    /// the calls copied from them have is not there.
    pub(crate) fn is_same_beside_steps(&self, other_program: &BytecodeProgram) -> bool {
        let ([left_block], [right_block]) = (&self.block_items[..], &other_program.block_items[..])
        else {
            return false;
        };
        left_block.place_items == right_block.place_items
            && self.inline_site_items.is_empty()
            && other_program.inline_site_items.is_empty()
            && left_block.file_index == right_block.file_index
            && self.frame_items == other_program.frame_items
            && self.text_items == other_program.text_items
            && self.constant_items == other_program.constant_items
            && self.constant_site_count == other_program.constant_site_count
            && self.place_path_items == other_program.place_path_items
            && self.reaches_globals == other_program.reaches_globals
            && self.outside_slot_items == other_program.outside_slot_items
            && self.named_call_items == other_program.named_call_items
            && self.may_limit_time == other_program.may_limit_time
    }

    /// The names of a frame's variables, by slot.
    pub fn find_variable_names<'program>(
        &self,
        script_program: &'program ScriptProgram,
        frame_index: usize,
    ) -> &'program Rc<ScopeNames> {
        match self.frame_items[frame_index].function_index {
            None => &script_program.variable_names,
            Some(function_index) => {
                &script_program.function_items[function_index]
                    .function_body
                    .as_ref()
                    .expect("a frame's function is declared")
                    .variable_names
            }
        }
    }

    /// Whether a declared function asks for its call's values, and keeps
    /// them ([`FrameLayout::argument_list_slot`]).
    pub fn keeps_argument_list(&self, function_index: u32) -> bool {
        self.find_argument_list_slot(function_index).is_some()
    }

    /// The slot where a declared function's frame keeps how many values
    /// its call gave, when it asks for them.
    pub fn find_argument_list_slot(&self, function_index: u32) -> Option<u32> {
        self.find_function_frame(function_index)?.argument_list_slot
    }

    /// How many parameters a declared function has.
    pub fn find_parameter_count(&self, script_program: &ScriptProgram, function_index: u32) -> u32 {
        script_program.function_items[function_index as usize]
            .function_body
            .as_ref()
            .map_or(0, |function_body| {
                function_body.parameter_items.len() as u32
            })
    }

    /// How many of its first parameters a call must give a value.
    pub fn find_required_count(&self, script_program: &ScriptProgram, function_index: u32) -> u32 {
        script_program.function_items[function_index as usize]
            .function_body
            .as_ref()
            .map_or(0, |function_body| function_body.count_required() as u32)
    }

    /// The layout of a declared function's frame.
    fn find_function_frame(&self, function_index: u32) -> Option<&FrameLayout> {
        let function_block = self.function_block_items[function_index as usize]?;
        Some(&self.frame_items[self.block_items[function_block].frame_index])
    }
}

/// Turns `script_program` into instructions. The statements of its files
/// go as they are read, so that both are never there whole.
pub fn compile_bytecode(script_program: &mut ScriptProgram) -> BytecodeProgram {
    let mut shared_slot_map = list_shared_variables(script_program);
    let variable_count = script_program.variable_names.count_names() as u32;
    let mut block_compiler = BlockCompiler::create_compiler(variable_count);
    #[cfg(not(nphp_runtime))]
    if script_program.makes_closures && !script_program.is_arriving_code {
        block_compiler.closure_sources = Some(Rc::new(
            crate::closure_sources::ClosureSources::read_program(script_program),
        ));
    }
    block_compiler.static_start = variable_count;
    block_compiler.outside_end = variable_count + script_program.static_count as u32;
    block_compiler.unset_scope = script_program.unset_scope.clone();
    block_compiler.strict_file_items = script_program
        .file_items
        .iter()
        .map(|script_file| script_file.is_strict)
        .collect();
    block_compiler.uses_eval = script_program.uses_eval;
    block_compiler.has_closures = script_program.makes_closures
        || script_program.uses_eval
        || script_program.is_arriving_code;
    block_compiler.keeps_files = script_program.keeps_files;
    block_compiler.makes_arriving = script_program.is_arriving_code;
    block_compiler.changes_outside = script_program.uses_eval
        || script_program.is_arriving_code
        || script_program.uses_globals
            && script_program.finds_variables_by_name
            && !script_program.links_known_names;
    block_compiler.has_references = script_program
        .function_items
        .iter()
        .filter_map(|script_function| script_function.function_body.as_ref())
        .any(FunctionBody::has_references);
    let mut looked_items = list_looked_bodies(script_program);
    block_compiler.call_target_items = script_program
        .function_items
        .iter()
        .zip(&mut looked_items)
        .map(|(script_function, body_items)| {
            let call_index = script_function.call_index;
            let is_on_from_start = script_program.function_items[call_index].is_on_from_start();
            let is_found_by_name = !is_on_from_start
                && (script_function.is_contested || script_function.first_name.is_some());
            CallTarget {
                function_index: call_index as u32,
                is_on_from_start,
                looked_name: is_found_by_name.then(|| script_function.find_first_name().into()),
                body_items: core::mem::take(body_items),
            }
        })
        .collect();
    block_compiler.called_function_items = script_program
        .function_items
        .iter()
        .map(|script_function| {
            // A closure's is never one a call names.
            let function_body = script_function
                .function_body
                .as_ref()
                .filter(|_| !script_function.is_unnamed || cfg!(not(nphp_runtime)))?;
            Some(CalledFunction {
                parameter_names: function_body
                    .list_parameter_names()
                    .map(String::from)
                    .collect(),
                default_values: function_body
                    .parameter_items
                    .iter()
                    .map(|function_parameter| function_parameter.default_value.clone())
                    .collect(),
                cache_items: vec![None; function_body.parameter_items.len()],
                parameter_types: function_body
                    .parameter_items
                    .iter()
                    .map(|function_parameter| {
                        (
                            function_parameter.declared_type,
                            function_parameter.line_number,
                        )
                    })
                    .collect(),
                returned_type: function_body.returned_type,
                required_count: function_body.count_required(),
                is_on_from_start: script_function.is_on_from_start(),
                is_unnamed: script_function.is_unnamed,
            })
        })
        .collect();
    block_compiler.spread_name_items = script_program
        .function_items
        .iter()
        .zip(&block_compiler.call_target_items)
        .map(|(script_function, call_target)| {
            (script_function.is_spread_called && !call_target.is_on_from_start)
                .then(|| String::from(script_function.find_first_name()))
        })
        .collect();
    block_compiler.global_slot_items = script_program.global_slot_items.clone();
    if let Some(shared_scope) = shared_slot_map.find_scope(None) {
        block_compiler.shared_global_slots = script_program
            .global_slot_items
            .iter()
            .copied()
            .filter(|&global_slot| shared_scope.may_share(global_slot as usize))
            .collect();
    }
    block_compiler.shares_globals = script_program.sharing_scopes.contains(&None);
    block_compiler.named_read_slots = script_program.changes_named_items.then(Vec::new);
    // The bodies are not the script's frame, though they have its index.
    block_compiler.is_arriving_code = true;
    block_compiler.inline_body_items =
        find_inline_bodies(script_program, &mut shared_slot_map, &mut block_compiler);
    for (scope_function, shared_scope) in shared_slot_map.list_scopes() {
        let copies_calls = shared_scope.settle_calls(|function_index, argument_count| {
            block_compiler.copies_sharing_call(function_index, argument_count)
        });
        // A copy changes the variables where they are.
        if copies_calls {
            let unset_scope = match *scope_function {
                Some(function_index) => script_program.function_items[function_index as usize]
                    .function_body
                    .as_mut()
                    .map(|function_body| &mut function_body.unset_scope),
                None => Some(&mut script_program.unset_scope),
            };
            if let Some(unset_scope) = unset_scope {
                unset_scope.changes_in_place = true;
            }
        }
    }
    mark_shared_variables(script_program, &shared_slot_map);
    block_compiler.shared_slot_map = Rc::new(shared_slot_map);
    #[cfg(not(nphp_runtime))]
    if script_program.shares_names {
        block_compiler.named_read_slots = script_program.changes_named_items.then(Vec::new);
        block_compiler.linked_body_items = find_linked_bodies(script_program, &mut block_compiler);
    }
    block_compiler.named_read_slots = script_program.changes_named_items.then(Vec::new);
    block_compiler.is_arriving_code = script_program.is_arriving_code;
    block_compiler.slot_count = block_compiler.outside_end;
    block_compiler.static_start_items = core::mem::take(&mut script_program.static_start_items);
    block_compiler.variable_count = variable_count;
    block_compiler.unset_scope = script_program.unset_scope.clone();
    block_compiler.written_names =
        (!script_program.is_arriving_code).then(|| Rc::clone(&script_program.variable_names));
    // A file's block keeps the file's index; it runs in the frame of the
    // scope that includes it, whose temporary values it shares.
    let file_count = script_program.file_items.len();
    let mut file_block_items: Vec<Option<CodeBlock>> = vec![None; file_count];
    block_compiler.compile_file_blocks(
        &mut script_program.file_items,
        None,
        0,
        &mut file_block_items,
    );
    // Code from `eval` in a function finds them by name too.
    let name_store_slot = (script_program.finds_variables_by_name
        || script_program.uses_eval
        || !block_compiler.shared_global_slots.is_empty())
    .then(|| block_compiler.allocate_temporary());
    let mut frame_items = vec![FrameLayout {
        variable_count,
        slot_count: block_compiler.slot_count,
        function_index: None,
        name_store_slot,
        argument_list_slot: None,
    }];
    let mut function_body_items = Vec::new();
    let mut function_block_items = vec![None; script_program.function_items.len()];
    for (function_index, script_function) in script_program.function_items.iter().enumerate() {
        let Some(function_body) = &script_function.function_body else {
            continue;
        };
        let variable_count = function_body.variable_names.count_names() as u32;
        let frame_index = frame_items.len();
        block_compiler.slot_count = variable_count;
        block_compiler.variable_count = variable_count;
        block_compiler.unset_scope = function_body.unset_scope.clone();
        block_compiler.written_names = Some(Rc::clone(&function_body.variable_names));
        block_compiler.current_file_index = function_body.file_index;
        block_compiler.current_frame_index = frame_index as u32;
        block_compiler.current_function = Some(function_index as u32);
        #[cfg(not(nphp_runtime))]
        {
            block_compiler.source_scope = Some(function_index as u32);
        }
        // Before a check of a parameter can call another closure.
        block_compiler.take_captured(function_body);
        block_compiler.compile_parameters(function_index as u32, &function_body.parameter_items);
        block_compiler.compile_body((function_index as u32, function_body), false);
        let mut body_block = block_compiler.take_block(function_body.file_index, frame_index);
        body_block.body_function = Some(function_index);
        function_block_items[function_index] = Some(file_count + function_body_items.len());
        function_body_items.push(body_block);
        block_compiler.compile_file_blocks(
            &mut script_program.file_items,
            Some(function_index),
            frame_index,
            &mut file_block_items,
        );
        let name_store_slot = function_body
            .finds_variables_by_name
            .then(|| block_compiler.allocate_temporary());
        // A call of a function with default values may give fewer values
        // than it has parameters: a stack trace shows those it gave.
        let has_defaults = function_body.count_required() < function_body.parameter_items.len();
        let argument_list_slot = (function_body.keeps_argument_list || has_defaults).then(|| {
            let count_slot = block_compiler.allocate_temporary();
            block_compiler.allocate_temporary();
            count_slot
        });
        frame_items.push(FrameLayout {
            variable_count,
            slot_count: block_compiler.slot_count,
            function_index: Some(function_index),
            name_store_slot,
            argument_list_slot,
        });
    }
    let mut block_items: Vec<CodeBlock> = file_block_items
        .into_iter()
        .map(|file_block| file_block.expect("every file's scope is the script's or a function's"))
        .collect();
    block_items.extend(function_body_items);
    let few_block_items = add_few_blocks(
        script_program,
        &mut block_compiler,
        &mut block_items,
        &mut frame_items,
    );
    let skipped_block_items = add_skipped_blocks(
        script_program,
        &mut block_compiler,
        &mut block_items,
        &mut frame_items,
    );
    let function_start_items = script_program
        .function_items
        .iter()
        .map(ScriptFunction::is_on_from_start)
        .collect();
    let outside_slot_items = find_outside_slots(script_program, &block_items);
    let is_arriving = |code_instruction: &CodeInstruction| {
        matches!(
            code_instruction,
            CodeInstruction::EvalCode { .. } | CodeInstruction::IncludePath { .. }
        )
    };
    let reaches_globals = script_program.uses_globals
        || script_program.static_count != 0
        || block_items
            .iter()
            .filter(|code_block| code_block.frame_index != 0)
            .any(|code_block| code_block.instruction_items.iter().any(is_arriving));
    BytecodeProgram {
        reaches_globals,
        outside_slot_items,
        block_items,
        frame_items,
        function_block_items,
        few_block_items,
        skipped_block_items,
        function_start_items,
        text_items: block_compiler.text_items,
        constant_items: block_compiler.constant_items,
        constant_site_count: block_compiler.constant_site_count,
        place_path_items: block_compiler.place_path_items,
        inline_site_items: block_compiler.inline_site_items,
        named_call_items: block_compiler.named_call_items,
        may_limit_time: block_compiler.may_limit_time || script_program.uses_eval,
        #[cfg(not(nphp_runtime))]
        extension_needs: block_compiler.extension_needs,
    }
}

/// A step on a variable found by its name, on the variable of the frame in
/// `variable_slot`, which is used with `&`. `unset` ends its use of the
/// reference: the others keep it.
fn create_shared_step(code_instruction: CodeInstruction, variable_slot: u32) -> CodeInstruction {
    match code_instruction {
        CodeInstruction::ReadByName {
            target_slot,
            frame_index,
            is_quiet,
            is_taken,
            ..
        } => CodeInstruction::ReadShared {
            target_slot,
            variable_slot,
            frame_index,
            is_quiet,
            is_taken,
        },
        CodeInstruction::WriteByName { source_operand, .. } => CodeInstruction::WriteShared {
            variable_slot,
            source_operand,
        },
        CodeInstruction::UnsetByName { .. } => CodeInstruction::UnsetSlot {
            variable_slot,
            keeps_room: false,
        },
        other_instruction => other_instruction,
    }
}

/// The values of `mt_rand(<minimum>, <maximum>)` when they are two whole
/// numbers from 0 up, written in the script in their order: then it gives
/// what `rand` gives, with no error to report.
fn find_written_range(argument_items: &[ScriptExpression]) -> Option<[ValueOperand; 2]> {
    let [
        ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(minimum_value)),
        ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(maximum_value)),
    ] = argument_items
    else {
        return None;
    };
    (0..=*maximum_value)
        .contains(minimum_value)
        .then_some([minimum_value, maximum_value].map(|&value| ValueOperand::ConstantValue(value)))
}

/// [`BytecodeProgram::outside_slot_items`]. Code that arrives may write
/// any variable.
fn find_outside_slots(
    script_program: &ScriptProgram,
    block_items: &[CodeBlock],
) -> Option<Vec<u32>> {
    if script_program.uses_eval {
        return None;
    }
    let mut outside_slots = Vec::new();
    if !script_program.uses_globals && script_program.static_count == 0 {
        return Some(outside_slots);
    }
    for code_instruction in block_items
        .iter()
        .filter(|code_block| code_block.frame_index != 0)
        .flat_map(|code_block| &code_block.instruction_items)
    {
        match *code_instruction {
            CodeInstruction::WriteGlobal { global_slot, .. }
            | CodeInstruction::UnsetGlobal { global_slot }
            | CodeInstruction::FillGlobal { global_slot }
            | CodeInstruction::ShareGlobal { global_slot, .. }
            | CodeInstruction::ReadGlobal {
                global_slot,
                is_taken: true,
                ..
            } if !outside_slots.contains(&global_slot) => outside_slots.push(global_slot),
            CodeInstruction::WriteByName {
                frame_index: GLOBAL_FRAME,
                ..
            }
            | CodeInstruction::UnsetByName {
                frame_index: GLOBAL_FRAME,
                ..
            }
            | CodeInstruction::ReadByName {
                frame_index: GLOBAL_FRAME,
                is_taken: true,
                ..
            } => return None,
            CodeInstruction::LinkByName {
                frame_index: GLOBAL_FRAME,
                ..
            } => {
                if script_program.sharing_scopes.contains(&None) {
                    return None;
                }
                for &linked_slot in &script_program.linked_global_slots {
                    if !outside_slots.contains(&linked_slot) {
                        outside_slots.push(linked_slot);
                    }
                }
            }
            _ => {}
        }
    }
    Some(outside_slots)
}

/// Adds the blocks for calls with too few values
/// ([`BytecodeProgram::few_block_items`]), each with a frame laid out as
/// its function's. Gives each function's, by index.
fn add_few_blocks(
    script_program: &ScriptProgram,
    block_compiler: &mut BlockCompiler,
    block_items: &mut Vec<CodeBlock>,
    frame_items: &mut Vec<FrameLayout>,
) -> Vec<Option<usize>> {
    let mut few_block_items = vec![None; script_program.function_items.len()];
    // The parameters that may be the first with no value, after one with a
    // type.
    let needs_block = |function_index: usize| {
        script_program.function_items[function_index]
            .function_body
            .as_ref()
            .is_some_and(|function_body| {
                let required_count = function_body.count_required();
                function_body.parameter_items[..required_count.saturating_sub(1)]
                    .iter()
                    .any(|function_parameter| function_parameter.declared_type.is_some())
            })
    };
    if !(0..few_block_items.len()).any(needs_block) {
        return few_block_items;
    }
    let mut is_any_called = script_program.uses_eval;
    let mut is_few_items = vec![false; few_block_items.len()];
    for code_instruction in block_items
        .iter()
        .flat_map(|code_block| &code_block.instruction_items)
    {
        match *code_instruction {
            CodeInstruction::CallFound { .. } | CodeInstruction::CallNamed { .. } => {
                is_any_called = true;
            }
            CodeInstruction::FinishCall {
                function_index,
                argument_count,
                ..
            } => {
                is_few_items[function_index as usize] |= script_program.function_items
                    [function_index as usize]
                    .function_body
                    .as_ref()
                    .is_some_and(|function_body| {
                        (argument_count as usize) < function_body.count_required()
                    });
            }
            _ => {}
        }
    }
    for (function_index, script_function) in script_program.function_items.iter().enumerate() {
        let Some(function_body) = &script_function.function_body else {
            continue;
        };
        if !needs_block(function_index) || !(is_any_called || is_few_items[function_index]) {
            continue;
        }
        let Some(mut frame_layout) = frame_items.iter().find_map(|frame_layout| {
            (frame_layout.function_index == Some(function_index)).then_some(*frame_layout)
        }) else {
            continue;
        };
        let temporary_end = frame_layout
            .name_store_slot
            .or(frame_layout.argument_list_slot)
            .unwrap_or(frame_layout.slot_count);
        frame_layout.name_store_slot = None;
        // Its checks of parameters by reference use the last temporary
        // values of the function's own block, before what its frame keeps of
        // the call. There are as many at least: that block has those checks.
        let checked_count = function_body
            .parameter_items
            .iter()
            .filter(|function_parameter| function_parameter.is_checked_apart())
            .count() as u32;
        block_compiler.slot_count = temporary_end - checked_count;
        block_compiler.variable_count = frame_layout.variable_count;
        block_compiler.current_file_index = function_body.file_index;
        block_compiler.current_frame_index = frame_items.len() as u32;
        block_compiler.current_function = Some(function_index as u32);
        block_compiler.compile_given_checks(function_index as u32, function_body);
        let mut few_block = block_compiler.take_block(function_body.file_index, frame_items.len());
        few_block.body_function = Some(function_index);
        few_block_items[function_index] = Some(block_items.len());
        block_items.push(few_block);
        frame_items.push(frame_layout);
    }
    few_block_items
}

/// Where the two values `call_user_func_array` takes are among the values
/// of a call, the first `positional_count` of which have no name, in
/// PHP's order; `None` when the call doesn't give each of them once.
fn find_array_places(positional_count: usize, name_items: &[ArgumentName]) -> Option<[u32; 2]> {
    let mut value_places = [None; 2];
    for (value_index, value_place) in value_places.iter_mut().enumerate() {
        *value_place = (value_index < positional_count).then_some(value_index as u32);
    }
    if positional_count + name_items.len() != value_places.len() {
        return None;
    }
    for (name_index, argument_name) in name_items.iter().enumerate() {
        let Some(ParameterPlace::KnownParameter(parameter_index)) =
            find_own_place(ARRAY_CALL_FUNCTION, argument_name.argument_name.as_bytes())
        else {
            return None;
        };
        let value_place = value_places.get_mut(parameter_index as usize)?;
        if value_place.is_some() {
            return None;
        }
        *value_place = Some((positional_count + name_index) as u32);
    }
    Some([value_places[0]?, value_places[1]?])
}

/// Whether the value `name_index` of those with names, in a call of
/// nphp's own function `own_number` named in the script, goes to a
/// parameter with no value yet: then nothing is left to check when it
/// runs.
fn is_own_name_right(
    own_number: i64,
    positional_count: usize,
    name_items: &[ArgumentName],
    name_index: usize,
) -> bool {
    let argument_name = &name_items[name_index].argument_name;
    let is_free = match find_own_place(own_number, argument_name.as_bytes()) {
        Some(ParameterPlace::KnownParameter(parameter_index)) => {
            parameter_index as usize >= positional_count
        }
        Some(ParameterPlace::RestValue) => true,
        None => false,
    };
    is_free
        && name_items[..name_index]
            .iter()
            .all(|earlier_name| earlier_name.argument_name != *argument_name)
}

/// The function of an extension that a name written in the script gives:
/// always there, so it is found when the script is compiled.
#[cfg(not(nphp_runtime))]
fn find_extension_function(name_value: &ScriptExpression) -> Option<FunctionIndex> {
    let ScriptExpression::ConstantValue(ScriptConstant::TextBytes(name_bytes)) = name_value else {
        return None;
    };
    let bare_name = name_bytes.strip_prefix(b"\\").unwrap_or(name_bytes);
    crate::extension_registry::find_lower_function(&bare_name.to_ascii_lowercase())
}

/// The parameter each value of a call of an extension's function goes to,
/// when the names of the last values are right: then nothing is left to
/// check when the call runs. `None` for a name PHP refuses.
#[cfg(not(nphp_runtime))]
fn place_extension_names(
    function_index: FunctionIndex,
    argument_count: usize,
    name_items: &[ArgumentName],
) -> Option<Vec<u32>> {
    let positional_count = argument_count - name_items.len();
    let mut place_items: Vec<u32> = (0..positional_count as u32).collect();
    for argument_name in name_items {
        let parameter_index = crate::extension_registry::find_parameter(
            function_index,
            argument_name.argument_name.as_bytes(),
        )? as u32;
        if place_items.contains(&parameter_index) {
            return None;
        }
        place_items.push(parameter_index);
    }
    Some(place_items)
}

/// The number of one of nphp's own functions that a name written in the
/// script gives (`define`, `call_user_func`), when it is one that a call
/// by name finds as it is.
fn find_own_number(name_value: &ScriptExpression) -> Option<i64> {
    // One of the looks, which have no name (`looked_results.rs`).
    #[cfg(not(nphp_runtime))]
    if let ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(look_number)) = name_value
        && is_array_look(*look_number)
    {
        return Some(*look_number);
    }
    let ScriptExpression::ConstantValue(ScriptConstant::TextBytes(name_bytes)) = name_value else {
        return None;
    };
    find_named_own(name_bytes)
}

/// Where the array a function changes is.
#[derive(Clone, Copy)]
enum ChangedPlace {
    /// A variable's slot; the reference there is seen through.
    OwnSlot(u32),
    /// A temporary value: an element's reference, or what a call gave.
    HeldSlot(u32),
    /// A variable of this name, whose value is taken out of it for the
    /// call and given back.
    NamedVariable(ValueOperand),
}

/// Which value each parameter of nphp's own function has in a call with
/// names, by its place among the call's, and PHP's own for those left out
/// before one that is given; `None` for a call PHP stops.
#[allow(clippy::type_complexity)]
fn place_named_values(
    function_number: i64,
    argument_items: &[ScriptExpression],
    name_items: &[ArgumentName],
) -> Option<(Vec<Option<usize>>, Vec<(usize, ScriptExpression)>)> {
    if has_spread(argument_items) {
        return None;
    }
    let positional_count = argument_items.len() - name_items.len();
    let mut place_items: Vec<Option<usize>> = (0..positional_count).map(Some).collect();
    for (name_index, argument_name) in name_items.iter().enumerate() {
        let ParameterPlace::KnownParameter(parameter_index) =
            find_own_place(function_number, argument_name.argument_name.as_bytes())?
        else {
            return None;
        };
        let parameter_index = parameter_index as usize;
        if place_items.len() <= parameter_index {
            place_items.resize(parameter_index + 1, None);
        }
        if place_items[parameter_index].is_some() {
            return None;
        }
        place_items[parameter_index] = Some(positional_count + name_index);
    }
    let mut default_items = Vec::new();
    for (parameter_index, value_place) in place_items.iter().enumerate() {
        if value_place.is_some() {
            continue;
        }
        let default_constant = match find_own_default(function_number, parameter_index as u32) {
            Ok(ValueView::NullValue) => ScriptConstant::NullValue,
            Ok(ValueView::BooleanValue(boolean_value)) => {
                ScriptConstant::BooleanValue(boolean_value)
            }
            Ok(ValueView::IntegerNumber(integer_value)) => {
                ScriptConstant::IntegerNumber(integer_value)
            }
            Ok(ValueView::TextBytes(text_bytes)) => ScriptConstant::TextBytes(text_bytes.to_vec()),
            _ => return None,
        };
        default_items.push((
            parameter_index,
            ScriptExpression::ConstantValue(default_constant),
        ));
    }
    check_own_count(function_number, place_items.len() as u32).ok()?;
    Some((place_items, default_items))
}

/// The function of a call that changes the array of its first value, when
/// that is written there: neither is one of `...$values`.
fn find_array_change(script_expression: &ScriptExpression) -> Option<i64> {
    let ScriptExpression::CallByName {
        name_value,
        argument_items,
        find_kind: FindKind::VariableCall,
        is_named: true,
        ..
    } = script_expression
    else {
        return None;
    };
    let first_value = argument_items.first()?;
    find_own_number(name_value).filter(|&function_number| {
        is_changing_function(function_number)
            && !matches!(first_value, ScriptExpression::SpreadValue { .. })
    })
}

/// A part of what `sprintf` formats: text, or the next value as a string or
/// as a whole number.
enum FormatPart {
    PlainText(Vec<u8>),
    TextValue,
    WholeValue,
}

/// Whether PHP makes a string with variables in it of a call of `sprintf`
/// with this format: it then reads a variable only once all the values
/// are worked out.
pub fn is_joined_format(function_number: i64, format_bytes: &[u8], argument_count: usize) -> bool {
    function_number == FORMAT_TEXT_FUNCTION
        && argument_count > 1
        && split_plain_format(format_bytes).is_some_and(|format_parts| {
            let value_parts = format_parts
                .iter()
                .filter(|format_part| !matches!(format_part, FormatPart::PlainText(_)));
            value_parts.count() == argument_count - 1
        })
}

/// The parts of a format that has only `%s`, `%d` and `%%`; `None` for any
/// other.
fn split_plain_format(format_bytes: &[u8]) -> Option<Vec<FormatPart>> {
    let mut format_parts = Vec::new();
    let mut plain_bytes = Vec::new();
    let mut left_bytes = format_bytes.iter();
    while let Some(&format_byte) = left_bytes.next() {
        let value_part = match (format_byte, left_bytes.as_slice().first()) {
            (b'%', Some(b's')) => FormatPart::TextValue,
            (b'%', Some(b'd')) => FormatPart::WholeValue,
            (b'%', Some(b'%')) => {
                left_bytes.next();
                plain_bytes.push(b'%');
                continue;
            }
            (b'%', _) => return None,
            _ => {
                plain_bytes.push(format_byte);
                continue;
            }
        };
        left_bytes.next();
        if !plain_bytes.is_empty() {
            format_parts.push(FormatPart::PlainText(core::mem::take(&mut plain_bytes)));
        }
        format_parts.push(value_part);
    }
    if !plain_bytes.is_empty() {
        format_parts.push(FormatPart::PlainText(plain_bytes));
    }
    Some(format_parts)
}

/// The number of a function that gives more than its result, such as
/// `sscanf` with variables, which a call by name has instead of a name
/// (`create_text_scan`).
fn find_scan_number(name_value: &ScriptExpression) -> Option<i64> {
    match name_value {
        ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(own_number))
            if gives_results(*own_number) =>
        {
            Some(*own_number)
        }
        _ => None,
    }
}

/// The number of nphp's own function a call by name can call, by its name.
pub fn find_named_own(name_bytes: &[u8]) -> Option<i64> {
    OWN_FUNCTION_ITEMS
        .iter()
        .find(|(own_name, own_number)| {
            own_name.as_bytes().eq_ignore_ascii_case(name_bytes)
                && *own_number != COUNT_ARGUMENTS_FUNCTION
                && *own_number != READ_ARGUMENT_FUNCTION
                && *own_number != LIST_ARGUMENTS_FUNCTION
        })
        .map(|(_, own_number)| *own_number)
}

/// The number of `func_num_args`, `func_get_arg` or `func_get_args`, which
/// are steps of their own, called with a wrong number of values: PHP's
/// error.
fn find_miscounted_number(name_value: &ScriptExpression, argument_count: u32) -> Option<i64> {
    let ScriptExpression::ConstantValue(ScriptConstant::TextBytes(name_bytes)) = name_value else {
        return None;
    };
    [
        COUNT_ARGUMENTS_FUNCTION,
        READ_ARGUMENT_FUNCTION,
        LIST_ARGUMENTS_FUNCTION,
    ]
    .into_iter()
    .find(|own_number| {
        find_own_name(*own_number)
            .is_some_and(|own_name| own_name.as_bytes().eq_ignore_ascii_case(name_bytes))
    })
    .filter(|own_number| check_own_count(*own_number, argument_count).is_err())
}

/// A check of a type to compile ([`CodeInstruction::CheckType`]).
struct CheckedType {
    source_operand: ValueOperand,
    target_slot: u32,
    type_set: TypeSet,
    strict_rule: StrictRule,
    /// The function, and the parameter or [`RETURNED_VALUE`].
    checked_place: (u32, u32),
    instruction_place: InstructionPlace,
}

/// The variable, or the element of one, a value is read from, as what a
/// function that takes it by reference changes; `None` for any other value.
pub fn find_changed_target(script_expression: &ScriptExpression) -> Option<AssignTarget> {
    let mut key_items = Vec::new();
    let mut offset_line = 0;
    let mut current_value = script_expression;
    loop {
        match current_value {
            ScriptExpression::ReadOffset {
                container_value,
                key_value,
                line_number,
                ..
            } => {
                key_items.push(Some((**key_value).clone()));
                offset_line = offset_line.max(*line_number);
                current_value = container_value;
            }
            ScriptExpression::VariableRead { variable_slot, .. } => {
                return Some(add_target_keys(
                    AssignTarget::VariableSlot(*variable_slot),
                    key_items,
                    offset_line,
                ));
            }
            ScriptExpression::VariableByName {
                name_value,
                line_number,
            } => {
                return Some(add_target_keys(
                    AssignTarget::NamedVariable {
                        name_value: name_value.clone(),
                        line_number: *line_number,
                    },
                    key_items,
                    offset_line,
                ));
            }
            _ => return None,
        }
    }
}

/// The variables and elements `sscanf` gives what it reads, when they are
/// ones it can be given one after the other: none is there twice, or in a
/// key of another, and a key is only written or a variable.
pub fn find_scan_targets(given_items: &[ScriptExpression]) -> Option<Vec<AssignTarget>> {
    // As many as a call can have.
    if given_items.len() > 253 {
        return None;
    }
    let mut assign_targets = Vec::with_capacity(given_items.len());
    let mut plain_slots = Vec::new();
    let mut element_slots = Vec::new();
    let mut key_slots = Vec::new();
    for given_value in given_items {
        let assign_target = find_changed_target(given_value)?;
        match &assign_target {
            AssignTarget::VariableSlot(variable_slot) => {
                if plain_slots.contains(variable_slot) {
                    return None;
                }
                plain_slots.push(*variable_slot);
            }
            AssignTarget::TextOffset {
                base_target,
                key_items,
                ..
            } => {
                let AssignTarget::VariableSlot(base_slot) = **base_target else {
                    return None;
                };
                let mut has_variable_key = false;
                for key_value in key_items {
                    match key_value {
                        Some(ScriptExpression::ConstantValue(_)) => {}
                        Some(ScriptExpression::VariableRead { variable_slot, .. }) => {
                            has_variable_key = true;
                            key_slots.push(*variable_slot);
                        }
                        _ => return None,
                    }
                }
                // Two of the same array are the same or one in the other
                // only when their written keys are.
                let is_repeated = element_slots.contains(&base_slot)
                    && (has_variable_key
                        || !key_slots.is_empty()
                        || assign_targets.iter().any(|other_target| {
                            shares_written_keys(other_target, base_slot, key_items)
                        }));
                if is_repeated {
                    return None;
                }
                element_slots.push(base_slot);
            }
            _ => return None,
        }
        assign_targets.push(assign_target);
    }
    let is_mixed = plain_slots
        .iter()
        .any(|plain_slot| element_slots.contains(plain_slot) || key_slots.contains(plain_slot))
        || element_slots
            .iter()
            .any(|element_slot| key_slots.contains(element_slot));
    (!is_mixed).then_some(assign_targets)
}

/// Whether an element of this array has these written keys, or one of the two
/// is in the other.
fn shares_written_keys(
    other_target: &AssignTarget,
    base_slot: usize,
    key_items: &[Option<ScriptExpression>],
) -> bool {
    let AssignTarget::TextOffset {
        base_target,
        key_items: other_keys,
        ..
    } = other_target
    else {
        return false;
    };
    matches!(**base_target, AssignTarget::VariableSlot(other_slot) if other_slot == base_slot)
        && other_keys
            .iter()
            .zip(key_items)
            .all(|(other_key, key_value)| match (other_key, key_value) {
                (
                    Some(ScriptExpression::ConstantValue(ScriptConstant::TextBytes(other_bytes))),
                    Some(ScriptExpression::ConstantValue(ScriptConstant::TextBytes(key_bytes))),
                ) => other_bytes == key_bytes,
                (
                    Some(ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(
                        other_number,
                    ))),
                    Some(ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(
                        key_number,
                    ))),
                ) => other_number == key_number,
                // `'1'` is the key 1.
                _ => true,
            })
}

/// A variable with the keys after it, given from the last to the first.
fn add_target_keys(
    base_target: AssignTarget,
    mut key_items: Vec<Option<ScriptExpression>>,
    line_number: u32,
) -> AssignTarget {
    if key_items.is_empty() {
        return base_target;
    }
    key_items.reverse();
    AssignTarget::TextOffset {
        base_target: Box::new(base_target),
        key_items,
        line_number,
    }
}

/// A value an expression gave, and the line of the variable it reads, if
/// it is one.
#[derive(Debug, Clone, Copy)]
struct CompiledValue {
    value_operand: ValueOperand,
    read_line: u32,
}

impl CompiledValue {
    /// Whether it is a temporary value, which what takes it reads for the
    /// last time: it is moved there, not shared, so that an array has no
    /// use left that would make the next write to it copy it all.
    fn is_moved(self) -> bool {
        self.read_line == 0 && matches!(self.value_operand, ValueOperand::SlotValue(_))
    }
}

/// A variable a step names in another way than by a slot of its own.
#[derive(Debug, Clone, Copy)]
enum KnownPlace {
    /// One of the script's own, by its slot there (`$GLOBALS['name']`).
    ScriptGlobal(u32),
    /// One that has a value, and may have a reference (`global`, `static`).
    LinkedVariable(u32),
    /// One of the frame's that is used with `&`.
    OwnShared(u32, bool),
}

struct BlockCompiler {
    text_items: Vec<Vec<u8>>,
    constant_items: Vec<ScriptConstant>,
    /// The key of each constant item ([`find_constant_key`]), by index.
    constant_key_items: Vec<u64>,
    /// Where each constant item is, by its key, once there are
    /// [`MAPPED_CONSTANT_COUNT`].
    constant_index_map: NameMap<u64, u32>,
    slot_count: u32,
    /// How many slots of the scope being compiled are variables.
    variable_count: u32,
    instruction_items: Vec<CodeInstruction>,
    place_items: Vec<InstructionPlace>,
    /// Each function's body as a call copies it into its caller, by the
    /// function's index; `None` for a function a call runs.
    inline_body_items: Vec<Option<InlineBody>>,
    /// The bodies whose variables used with `&` are references in the copy
    /// too ([`find_linked_bodies`]), by the same index.
    #[cfg(not(nphp_runtime))]
    linked_body_items: Vec<Option<InlineBody>>,
    /// The last such copy's way out ([`BlockCompiler::compile_linked_call`]).
    #[cfg(not(nphp_runtime))]
    name_guard: Option<NameGuard>,
    /// Of the loop whose variables have no reference: `count_slot` of each
    /// [`CodeInstruction::JumpIfShared`].
    #[cfg(not(nphp_runtime))]
    link_count_slot: u32,
    /// The file of the block being compiled.
    current_file_index: usize,
    /// The frame the block being compiled runs in.
    current_frame_index: u32,
    /// The function whose block is compiled, by index.
    current_function: Option<u32>,
    /// How many places read a constant by its name, so far.
    constant_site_count: u32,
    /// The paths `__FILE__` and `__DIR__` give, so far.
    place_path_items: Vec<PlaceItem>,
    /// The calls whose function's body is copied, so far.
    inline_site_items: Vec<InlineSite>,
    /// The calls by name that give values by name, so far.
    named_call_items: Vec<NamedArguments>,
    /// What a call that gives values by name needs of each function, by
    /// index; `None` for one no file declares.
    called_function_items: Vec<Option<CalledFunction>>,
    /// The functions with a parameter of each name, by index: listed when
    /// the first call by name gives a value a name.
    parameter_function_map: Option<NameMap<String, Vec<u32>>>,
    /// What a call of each function runs, by the function's index.
    call_target_items: Vec<CallTarget>,
    /// For each function, by index: the name a call of it with
    /// `...<value>` finds it by when it runs, before its values are worked
    /// out; `None` for one that exists from the script's start.
    spread_name_items: Vec<Option<String>>,
    /// Whether the block being compiled is a function's body.
    is_compiling_body: bool,
    /// The variable an array written in the script is being compiled
    /// for, in a statement that only gives it that array
    /// ([`Self::compile_template`]).
    kept_array_slot: Option<u32>,
    /// Where the last call copied with one `return`, of a variable of its
    /// own, copies that variable, and the variable's slot
    /// ([`Self::find_given_slot`]).
    given_variable: Option<(usize, u32)>,
    /// Where a call's value goes that nothing reads.
    unused_slot: Option<u32>,
    /// [`BytecodeProgram::may_limit_time`], so far.
    may_limit_time: bool,
    #[cfg(not(nphp_runtime))]
    extension_needs: crate::extension_needs::ExtensionNeeds,
    /// The variables of the block being compiled that surely have a value
    /// where the next instruction runs: given one by a statement earlier
    /// on every path to it. A variable stays in it to the end of the
    /// branch or loop body it was given its value in, or to what can take
    /// its value away ([`Self::forget_unset`]).
    /// After a loop or a `switch` that `break` or `continue` leaves, and
    /// at a label, those that some way there lacks are taken out.
    surely_set_slots: Vec<u32>,
    /// The jumps out of each loop and `switch` being compiled, the
    /// innermost last.
    level_items: Vec<LevelJumps>,
    /// Where each label of the block is, and the jumps that wait for it.
    label_place_map: NameMap<usize, LabelPlace>,
    /// The number of the `foreach` that comes next
    /// ([`ScriptStatement::ShareWalk`]), and the list's slot of each.
    #[cfg(not(nphp_runtime))]
    next_walk_number: Option<usize>,
    #[cfg(not(nphp_runtime))]
    walk_slot_map: NameMap<usize, u32>,
    /// The names of variables that are read and then written, which
    /// wait to be made strings: the temporary value each will be in, and
    /// the value it is made from ([`BlockCompiler::compile_steady_name`]).
    waiting_name_items: Vec<(u32, ValueOperand)>,
    /// The reads of variables used with `&` that wait for the step that
    /// uses them ([`BlockCompiler::compile_late`]), each with the temporary
    /// value it is for.
    late_read_items: Vec<(u32, CodeInstruction, InstructionPlace)>,
    /// Which variables of the scope being compiled can lose their values.
    unset_scope: UnsetScope,
    /// The names of the variables of the scope whose code is compiled,
    /// each with its slot; `None` for code that arrived, whose scope has
    /// more than its own.
    written_names: Option<Rc<ScopeNames>>,
    /// The variables used with `&`, in every scope.
    shared_slot_map: Rc<SharedSlotMap>,
    /// The names of the script's own variables that `$GLOBALS[<name>]`
    /// gives, by the index their operand has ([`GLOBAL_NAME_BASE`]), and
    /// the slot of one written in the script.
    global_name_items: Vec<(CompiledValue, Option<KnownPlace>)>,
    /// [`ScriptProgram::global_slot_items`].
    global_slot_items: Vec<u32>,
    /// Those of them that are used with `&`, or may be.
    shared_global_slots: Vec<u32>,
    /// Whether any of the script's own variables may have a reference.
    shares_globals: bool,
    /// Whether code of another scope may change any variable of the frame
    /// 0: by a name that is worked out, or in code that arrives. If not,
    /// it changes only those of `global_slot_items` and `static` ones.
    changes_outside: bool,
    /// [`ScriptProgram::keeps_files`].
    keeps_files: bool,
    /// The slots of the script's own frame that functions reach: from here
    /// on are those of `static` variables, up to `outside_end`.
    static_start: u32,
    outside_end: u32,
    static_start_items: Vec<StaticStart>,
    /// Whether the frame 0 isn't the script's own scope, for sure: it is
    /// that of whatever runs the code that arrived.
    is_arriving_code: bool,
    /// The temporary slots values were read into by name, in the statement
    /// being compiled; `None` in a program that writes no element of such
    /// a variable ([`ScriptProgram::changes_named_items`]).
    named_read_slots: Option<Vec<u32>>,
    /// What each value of the program may call, when it makes closures.
    #[cfg(not(nphp_runtime))]
    closure_sources: Option<Rc<crate::closure_sources::ClosureSources>>,
    /// The function whose variables the code being compiled has, for them.
    #[cfg(not(nphp_runtime))]
    source_scope: Option<u32>,
    /// Whether a call of a value isn't copied because no body is known yet.
    #[cfg(not(nphp_runtime))]
    lacks_bodies: bool,
    /// Whether the values of a call being compiled are those of one that is
    /// found when it runs: the calls in them are not copied, or each level
    /// of calls would be there twice as often.
    #[cfg(not(nphp_runtime))]
    is_general_call: bool,
    /// How many steps of the body being compiled are such calls'.
    #[cfg(not(nphp_runtime))]
    general_count: usize,
    /// The closure whose function the next copied body is of.
    #[cfg(not(nphp_runtime))]
    taken_closure: Option<u32>,
    /// The same closure, while the copy of its body is made
    /// ([`Self::take_waiting_values`]).
    #[cfg(not(nphp_runtime))]
    waiting_closure: Option<u32>,
    /// [`ScriptProgram::is_arriving_code`].
    makes_arriving: bool,
    /// Whether each file, by index, has `declare(strict_types=1)`.
    strict_file_items: Vec<bool>,
    /// Whether code that arrives while the script runs can call its
    /// functions.
    uses_eval: bool,
    /// Whether a value called may be a closure.
    has_closures: bool,
    /// The slots of the values given with `|>` that are being passed,
    /// innermost last.
    piped_slots: Vec<u32>,
    /// Whether some function has a parameter by reference.
    has_references: bool,
    /// The call compiled next is one of a function the program declares in
    /// a branch, and gives values: other code may have declared the name's
    /// function with `&`, which is refused.
    refuses_outside: bool,
    /// What a call with `...` that is compiled next takes by reference
    /// ([`SpreadCall`](crate::script_program::SpreadCall)).
    spread_sharing: Option<SpreadSources>,
    /// The function whose body is compiled, by index, and the type of what
    /// it returns; the body for calls to copy when the last is `true`.
    returned_check: Option<(u32, TypeSet, bool)>,
    /// What is known of the types of the values the slots hold.
    known_types: KnownTypes,
    /// The arrays written in the script that variables were just given
    /// ([`KnownArray`]), the newest last.
    known_array_items: Vec<KnownArray>,
    /// Whether what is being compiled is a statement that only works a
    /// value out, echoes or gives it: the only ones that look at
    /// [`Self::known_array_items`], or add to them.
    keeps_known_arrays: bool,
    /// The variable the statement being compiled gives a value, when
    /// that is all it does, until its value is compiled.
    root_assign_slot: Option<u32>,
    /// Whether the statement being compiled changes no variable before
    /// it gives its value: an element of a known array is then read
    /// from the variable it came from when it is used, with no copy.
    is_statement_steady: bool,
    /// How many instructions the block had after the last call copied
    /// whose body ends with an array it made, moved where the call's
    /// value goes, and that no jump leads into
    /// ([`Self::pass_built_elements`]).
    built_array_end: usize,
}

/// The types of the values that the slots of a block surely have where
/// the next instruction runs: a check of a type that holds already isn't
/// made. Each is known from the instruction that writes it to the next
/// place where a jump over it goes.
#[derive(Default)]
struct KnownTypes {
    /// By slot: the instruction that wrote it, by index, and the types;
    /// none when they aren't known.
    slot_items: Vec<(usize, TypeSet)>,
    /// The slots written, with the instruction, in the order they were.
    written_items: Vec<(usize, u32)>,
}

impl KnownTypes {
    /// The types the value of an operand surely has one of; every type when
    /// that isn't known.
    fn find_slot_types(&self, slot_index: u32) -> TypeSet {
        match self.slot_items.get(slot_index as usize) {
            Some(&(_, slot_types)) if !slot_types.is_empty_set() => slot_types,
            _ => TypeSet::MIXED_TYPE,
        }
    }

    /// The instruction `instruction_index` writes a value of one of
    /// `slot_types` in a slot.
    fn note_slot(&mut self, instruction_index: usize, slot_index: u32, slot_types: TypeSet) {
        let slot_index = slot_index as usize;
        let is_known = slot_types != TypeSet::MIXED_TYPE;
        if slot_index >= self.slot_items.len() {
            if !is_known {
                return;
            }
            self.slot_items
                .resize(slot_index + 1, (0, TypeSet::NO_TYPE));
        }
        if is_known {
            self.slot_items[slot_index] = (instruction_index, slot_types);
            self.written_items
                .push((instruction_index, slot_index as u32));
        } else {
            self.slot_items[slot_index] = (0, TypeSet::NO_TYPE);
        }
    }

    /// A jump at `jump_index` goes to the next instruction: what those
    /// after it wrote isn't known there.
    fn forget_after(&mut self, jump_index: usize) {
        while let Some(&(instruction_index, slot_index)) = self.written_items.last() {
            if instruction_index <= jump_index {
                break;
            }
            self.written_items.pop();
            let slot_item = &mut self.slot_items[slot_index as usize];
            if slot_item.0 == instruction_index {
                *slot_item = (0, TypeSet::NO_TYPE);
            }
        }
    }

    /// Nothing is known any more: a jump back goes to the next instruction,
    /// or the last could change any variable.
    fn forget_all(&mut self) {
        for (_, slot_index) in self.written_items.drain(..) {
            self.slot_items[slot_index as usize] = (0, TypeSet::NO_TYPE);
        }
    }
}

/// How many slots the turns of a [`CodeInstruction::StartPlainWalk`] read
/// at most, and how many instructions each has.
pub const MAX_PLAIN_READS: usize = 5;
#[cfg(not(nphp_runtime))]
const MAX_PLAIN_LENGTH: usize = 32;

/// What [`copy_plain_body`] makes of a loop's body.
#[cfg(not(nphp_runtime))]
struct PlainBody {
    /// Each with the place in the body it comes from; a jump goes to the
    /// place in this list.
    instruction_items: Vec<(CodeInstruction, usize)>,
    /// The variables that need a number first; [`NO_RESULT_SLOT`] for none.
    read_slots: [u32; MAX_PLAIN_READS],
}

/// The body of a `foreach` by reference with its variable, the reference
/// in `value_slot`, in `plain_slot` as any other variable: `None` for a body
/// that does more than add, subtract, multiply, step, copy and compare
/// numbers. With numbers to start with, nothing it does can give a warning
/// or run other code, so nothing sees that the variable is no reference.
/// Its jumps go forward, to its own instructions or its end.
#[cfg(not(nphp_runtime))]
#[cold]
#[inline(never)]
fn copy_plain_body(
    body_items: &[CodeInstruction],
    body_index: u32,
    ([list_slot, walked_slot, value_slot, plain_slot], variable_count): ([u32; 4], u32),
    is_float_constant: impl Fn(u32) -> bool,
) -> Option<PlainBody> {
    if body_items.is_empty() || body_items.len() > MAX_PLAIN_LENGTH {
        return None;
    }
    let mut read_slots = [NO_RESULT_SLOT; MAX_PLAIN_READS];
    let mut read_count = 0;
    let mut instruction_items: Vec<(CodeInstruction, usize)> = Vec::new();
    // Where each of the body's own comes in the copy, and its end.
    let mut moved_items = Vec::with_capacity(body_items.len() + 1);
    let is_target = |item_index: usize| {
        body_items.iter().any(|&code_instruction| {
            find_jump_target(code_instruction) == Some(body_index + item_index as u32)
        })
    };
    for (item_index, &code_instruction) in body_items.iter().enumerate() {
        moved_items.push(instruction_items.len() as u32);
        let copied_instruction = match code_instruction {
            CodeInstruction::ReadShared {
                target_slot,
                variable_slot,
                ..
            } if variable_slot == value_slot => CodeInstruction::CopyValue {
                target_slot,
                source_operand: ValueOperand::SlotValue(plain_slot),
            },
            CodeInstruction::WriteShared {
                variable_slot,
                source_operand,
            } if variable_slot == value_slot => CodeInstruction::CopyValue {
                target_slot: plain_slot,
                source_operand,
            },
            CodeInstruction::ArithmeticValue {
                arithmetic_operator:
                    ArithmeticOperator::AddOperator
                    | ArithmeticOperator::SubtractOperator
                    | ArithmeticOperator::MultiplyOperator,
                ..
            }
            | CodeInstruction::CopyValue { .. }
            | CodeInstruction::StepSlot { .. }
            | CodeInstruction::StepInto { .. }
            | CodeInstruction::JumpTo { .. }
            | CodeInstruction::JumpIfLess { .. }
            | CodeInstruction::JumpIfCompare { .. } => code_instruction,
            // The end of a temporary number has nothing to end.
            CodeInstruction::UnsetSlot { variable_slot, .. } if variable_slot >= variable_count => {
                continue;
            }
            _ => return None,
        };
        if let Some(target_index) = find_jump_target(copied_instruction)
            && !(body_index + item_index as u32 + 1..=body_index + body_items.len() as u32)
                .contains(&target_index)
        {
            return None;
        }
        // `$value += $step`: read, changed and written, as one.
        if let CodeInstruction::CopyValue {
            target_slot: written_slot,
            source_operand: ValueOperand::SlotValue(sum_slot),
        } = copied_instruction
            && written_slot == plain_slot
            && let [
                ..,
                (
                    CodeInstruction::CopyValue {
                        target_slot: copy_slot,
                        source_operand: ValueOperand::SlotValue(copied_slot),
                    },
                    read_index,
                ),
                (
                    CodeInstruction::ArithmeticValue {
                        arithmetic_operator,
                        target_slot,
                        left_operand: ValueOperand::SlotValue(left_slot),
                        right_operand,
                    },
                    change_index,
                ),
            ] = instruction_items[..]
            && [copy_slot, target_slot, left_slot] == [sum_slot; 3]
            && copied_slot == plain_slot
            && right_operand != ValueOperand::SlotValue(sum_slot)
            && matches!(
                body_items.get(item_index + 1),
                Some(&CodeInstruction::UnsetSlot { variable_slot, .. }) if variable_slot == sum_slot
            )
            && !(read_index + 1..=item_index + 1).any(is_target)
        {
            let joined_length = instruction_items.len() - 2;
            instruction_items.truncate(joined_length);
            instruction_items.push((
                CodeInstruction::ArithmeticValue {
                    arithmetic_operator,
                    target_slot: plain_slot,
                    left_operand: ValueOperand::SlotValue(plain_slot),
                    right_operand,
                },
                change_index,
            ));
            continue;
        }
        instruction_items.push((copied_instruction, item_index));
    }
    moved_items.push(instruction_items.len() as u32);
    for (copied_instruction, _) in &mut instruction_items {
        for read_operand in list_plain_operands(*copied_instruction)
            .into_iter()
            .flatten()
        {
            match read_operand {
                ValueOperand::ConstantValue(_) => {}
                ValueOperand::ConstantItem(constant_index) if is_float_constant(constant_index) => {
                }
                ValueOperand::ConstantItem(_) => return None,
                ValueOperand::SlotValue(read_slot) if read_slot == plain_slot => {}
                // A temporary value is one the body made, of numbers.
                ValueOperand::SlotValue(read_slot) if read_slot >= variable_count => {}
                ValueOperand::SlotValue(read_slot) => {
                    if read_slots[..read_count].contains(&read_slot) {
                        continue;
                    }
                    *read_slots.get_mut(read_count)? = read_slot;
                    read_count += 1;
                }
            }
        }
        let written_slots = [
            find_written_slot(*copied_instruction),
            match *copied_instruction {
                CodeInstruction::StepSlot { variable_slot, .. }
                | CodeInstruction::StepInto { variable_slot, .. } => Some(variable_slot),
                _ => None,
            },
        ];
        if written_slots.into_iter().flatten().any(|written_slot| {
            [list_slot, list_slot + 1, walked_slot, value_slot].contains(&written_slot)
        }) {
            return None;
        }
        if let CodeInstruction::JumpTo { target_index }
        | CodeInstruction::JumpIfLess { target_index, .. }
        | CodeInstruction::JumpIfCompare { target_index, .. } = copied_instruction
        {
            *target_index = moved_items[(*target_index - body_index) as usize];
        }
    }
    Some(PlainBody {
        instruction_items,
        read_slots,
    })
}

/// The values an instruction of a [`PlainBody`] reads.
#[cfg(not(nphp_runtime))]
fn list_plain_operands(code_instruction: CodeInstruction) -> [Option<ValueOperand>; 2] {
    match code_instruction {
        CodeInstruction::ArithmeticValue {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::JumpIfLess {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::JumpIfCompare {
            left_operand,
            right_operand,
            ..
        } => [Some(left_operand), Some(right_operand)],
        CodeInstruction::CopyValue { source_operand, .. } => [Some(source_operand), None],
        CodeInstruction::StepSlot { variable_slot, .. }
        | CodeInstruction::StepInto { variable_slot, .. } => {
            [Some(ValueOperand::SlotValue(variable_slot)), None]
        }
        _ => [None, None],
    }
}

/// How far back the making of an array that is taken apart at once is
/// looked for, in instructions.
const MAX_BUILT_DISTANCE: usize = 32;

/// How many instructions after a variable is given an array written in
/// the script its elements are still known.
const MAX_KNOWN_DISTANCE: usize = 96;

/// How many arrays are known at once: the oldest is forgotten first.
const MAX_KNOWN_ARRAYS: usize = 6;

/// How many elements a known array has at most, those of the arrays
/// inside it counted.
const MAX_KNOWN_ELEMENTS: usize = 16;

/// How deep the arrays inside a known array go.
const MAX_KNOWN_DEPTH: usize = 3;

/// An array a variable was given by a statement of its own, whose
/// elements are each written in the script, read from a variable that
/// surely has a value, or such an array again: `$pair = [$left, 2]`.
/// While the instructions after it change neither the variable nor those
/// its elements came from, and none jumps or is jumped to, what the array
/// holds is known where the script reads it: `$pair[0]` is `$left`,
/// `count($pair)` is 2, `[...$pair, 3]` is `[$left, 2, 3]`, and
/// `add_pair(...$pair)` is `add_pair($left, 2)`. Nothing is kept when
/// the program runs: this is known while its code is compiled.
struct KnownArray {
    variable_slot: u32,
    /// How many instructions the block had when the variable got it.
    start_index: usize,
    element_items: Vec<ArrayElement>,
    /// The variables its elements were read from.
    read_slots: Vec<u32>,
}

/// Whether an instruction that runs after a variable was given a known
/// array leaves it, and the variables its elements came from, as they
/// were.
fn is_keeping_array(known_array: &KnownArray, code_instruction: CodeInstruction) -> bool {
    let Some(changed_slots) = list_changed_slots(code_instruction) else {
        return false;
    };
    changed_slots.into_iter().flatten().all(|changed_slot| {
        changed_slot != known_array.variable_slot && !known_array.read_slots.contains(&changed_slot)
    })
}

/// The slots an instruction changes, when it changes nothing else and
/// runs no code of the script, jumps nowhere and stops nothing; `None`
/// for any other, which may change any variable.
fn list_changed_slots(code_instruction: CodeInstruction) -> Option<[Option<u32>; 2]> {
    match code_instruction {
        CodeInstruction::PrintText { .. }
        | CodeInstruction::EchoValue { .. }
        | CodeInstruction::PathKey { .. } => Some([None, None]),
        CodeInstruction::StepInto {
            target_slot,
            variable_slot,
            ..
        } => Some([Some(target_slot), Some(variable_slot)]),
        CodeInstruction::MoveValue {
            target_slot,
            source_slot,
        } => Some([Some(target_slot), Some(source_slot)]),
        CodeInstruction::SetPlace { target_slot, .. }
        | CodeInstruction::StartArray { target_slot, .. }
        | CodeInstruction::AddElement { target_slot, .. }
        | CodeInstruction::SpreadArray { target_slot, .. } => Some([Some(target_slot), None]),
        CodeInstruction::UnsetSlot { variable_slot, .. } => Some([Some(variable_slot), None]),
        // What reaches the script's own variables through `$GLOBALS`, or
        // asks for a frame's variables (epic 18, story 6): any of them
        // may be another after it.
        CodeInstruction::ReadGlobal { .. }
        | CodeInstruction::WriteGlobal { .. }
        | CodeInstruction::UnsetGlobal { .. }
        | CodeInstruction::FillGlobal { .. }
        | CodeInstruction::ShareGlobal { .. }
        | CodeInstruction::LinkByName { .. }
        | CodeInstruction::WriteShared { .. }
        | CodeInstruction::ShareSlot { .. }
        | CodeInstruction::ShareSpread { .. }
        | CodeInstruction::AskParameter { .. }
        | CodeInstruction::BindResult { .. }
        | CodeInstruction::StartSharedWalk { .. }
        | CodeInstruction::WalkShared { .. }
        | CodeInstruction::StartPlainWalk { .. }
        | CodeInstruction::TurnPlainWalk { .. }
        | CodeInstruction::EndSharedWalk { .. }
        | CodeInstruction::ListGlobals { .. }
        | CodeInstruction::UseScope { .. }
        | CodeInstruction::CompactSlot { .. } => None,
        other_instruction => {
            find_written_slot(other_instruction).map(|written_slot| [Some(written_slot), None])
        }
    }
}

/// The bytes of a key written in an array that is a string no number is
/// read from, so that PHP keeps it a string: `None` for any other key.
fn find_plain_key(key_value: &ScriptExpression) -> Option<&[u8]> {
    let ScriptExpression::ConstantValue(ScriptConstant::TextBytes(key_bytes)) = key_value else {
        return None;
    };
    match key_bytes.first() {
        Some(first_byte) if first_byte.is_ascii_alphabetic() || *first_byte == b'_' => {
            Some(key_bytes)
        }
        _ => None,
    }
}

/// Whether every element of an array written in the script has a key
/// that stays a string, each a different one (`true`), or none has a
/// key (`false`); `None` for any other array, and for one with `...`.
fn find_key_kind(element_items: &[ArrayElement]) -> Option<bool> {
    if element_items
        .iter()
        .any(|array_element| array_element.is_spread)
    {
        return None;
    }
    if element_items
        .iter()
        .all(|array_element| array_element.key_value.is_none())
    {
        return Some(false);
    }
    for (element_index, array_element) in element_items.iter().enumerate() {
        let key_bytes = find_plain_key(array_element.key_value.as_ref()?)?;
        let is_repeated = element_items[..element_index]
            .iter()
            .any(|earlier_element| {
                earlier_element.key_value.as_ref().and_then(find_plain_key) == Some(key_bytes)
            });
        if is_repeated {
            return None;
        }
    }
    Some(true)
}

/// The element of a known array that a key written in the script reads.
fn find_known_element<'element>(
    element_items: &'element [ArrayElement],
    key_value: &ScriptExpression,
) -> Option<&'element ArrayElement> {
    let ScriptExpression::ConstantValue(key_constant) = key_value else {
        return None;
    };
    match key_constant {
        ScriptConstant::IntegerNumber(key_number) => {
            let array_element = element_items.get(usize::try_from(*key_number).ok()?)?;
            array_element.key_value.is_none().then_some(array_element)
        }
        ScriptConstant::TextBytes(key_bytes) => element_items.iter().find(|array_element| {
            array_element.key_value.as_ref().and_then(find_plain_key) == Some(&key_bytes[..])
        }),
        _ => None,
    }
}

/// The parameters of a function that calls name.
struct CalledFunction {
    parameter_names: Vec<String>,
    /// The default value of each, if it has one.
    default_values: Vec<Option<ScriptExpression>>,
    /// Where the default value of each that is worked out is kept, once a
    /// block works it out: one place, for the function's own block and for
    /// the calls that are copied.
    cache_items: Vec<Option<u32>>,
    /// The type of each, if it has one, and its line.
    parameter_types: Vec<(Option<TypeSet>, u32)>,
    /// The type of what it returns, if it has one.
    returned_type: Option<TypeSet>,
    /// How many of the first ones a call must give a value.
    required_count: usize,
    /// Whether the function exists from the script's start: whatever else
    /// declares its name stops the script.
    is_on_from_start: bool,
    /// [`crate::script_program::ScriptFunction::is_unnamed`].
    is_unnamed: bool,
}

/// A call of a value whose likely functions are compiled
/// ([`BlockCompiler::compile_value_calls`]).
#[cfg(not(nphp_runtime))]
struct ValueCall {
    /// The value, worked out.
    name_compiled: CompiledValue,
    /// The jumps to the call's end.
    end_jumps: Vec<usize>,
}

/// Where a call's values go: the parameter of each, by its place in the
/// list, in the order the values are written.
struct ArgumentPlaces {
    position_items: Vec<u32>,
    /// How many of its first parameters the call reaches: up to the last
    /// it gives a value.
    argument_count: u32,
    /// The value whose name no parameter has, or one that has a value
    /// already (`true`): the call stops once it is worked out.
    failed_name: Option<(usize, bool)>,
    /// The first parameter below `argument_count` with no value and no
    /// default value.
    missing_parameter: Option<u32>,
}

/// A function small and simple enough that a call copies its body into
/// the caller's block, as PHP's own optimizer can: no call, `include` or
/// jump in it, `return` only at its end, at most [`MAX_INLINE_SIZE`]
/// instructions, and no variable read before the body gives it a value,
/// so no failure in it names one of its variables. It is the script's
/// own file's, as its callers, so a failure in it names the right file
/// and line. Calls copied this way don't count in [`MAX_CALL_DEPTH`].
#[derive(Debug, Clone)]
struct InlineBody {
    function_index: u32,
    function_name: Box<str>,
    instruction_items: Vec<CodeInstruction>,
    place_items: Vec<InstructionPlace>,
    /// The function's slots: its parameters first.
    slot_count: u32,
    /// How many of them are variables.
    variable_count: u32,
    parameter_count: u32,
    /// The default value of each parameter, by index.
    default_items: Vec<InlineDefault>,
    /// Whether the body changes each parameter, by index.
    written_parameter_items: Vec<bool>,
    /// The variables that hold an array the body made or changed, when it
    /// ends: a copy lets go of them there, as the end of a call does.
    released_slots: Vec<u32>,
    /// The others that may hold an array or a string that its caller's
    /// variables hold too, when it ends.
    copied_slots: Vec<u32>,
    /// Whether the body jumps, or has a `return` before its end: then
    /// each `return` is a copy and a jump to the copy's end.
    has_paths: bool,
    /// Its file, by index, when it calls one of nphp's own functions, or
    /// one by name, which follow the `strict_types` of the file.
    rule_file_index: Option<usize>,
    /// The list of the call's values the body asks for, when it has one.
    listed_arguments: Option<ListedArguments>,
    /// Whether the body changes a variable of the script's own scope by
    /// `$GLOBALS`: a variable the call passes may be that one, so each is
    /// copied when it is passed.
    changes_globals: bool,
    /// Those variables, by slot; `None` when one is found by its name.
    changed_slots: Option<Vec<u32>>,
    /// The slot of the script's own frame that says whether the function's
    /// `static` variables have the first values it works out: the body is
    /// what comes after them, and a call before they are there is made.
    first_value_slot: Option<u32>,
    /// The parameters `&$name`, by index: the copy uses the variables the
    /// call gives, with no reference.
    shared_parameters: Vec<u32>,
    /// Whether it gives an element of one of those itself
    /// ([`trim_giving_body`]), by its last [`CodeInstruction::ChangePath`].
    gives_element: bool,
    /// What a closure's function has from its closure.
    taken_items: Vec<TakenValue>,
    /// What makes it one of [`BlockCompiler::linked_body_items`].
    #[cfg(not(nphp_runtime))]
    linked_body: Option<LinkedBody>,
}

/// What a body has whose copy keeps references in its own slots, and lets
/// go of them when it ends.
#[cfg(not(nphp_runtime))]
#[derive(Debug, Clone)]
struct LinkedBody {
    /// Its variables with a reference: the parameters `&$name`, which the
    /// call gives one, and that of `name_link`.
    linked_slots: Vec<u32>,
    /// The `global $$name;` it starts with (`plain_names.rs`), when it has
    /// one: the copy runs only for a name that is none of its own.
    name_link: Option<NameLink>,
}

#[cfg(not(nphp_runtime))]
#[derive(Debug, Clone, Copy)]
struct NameLink {
    /// The parameter with the name.
    name_slot: u32,
    linked_slot: u32,
    line_number: u32,
    /// The layout of the function's frames.
    own_frame: u32,
}

/// Where a copy that starts with a [`NameLink`] goes for any other name:
/// to a call with the same values.
#[cfg(not(nphp_runtime))]
struct NameGuard {
    guard_jump: usize,
    branch_start: BranchStart,
    /// The call's values, each with whether nothing reads it later.
    value_items: Vec<(ValueOperand, bool)>,
}

#[cfg(not(nphp_runtime))]
impl InlineBody {
    /// Whether a call gives this parameter a reference, which the copy
    /// keeps in its own slot.
    fn links_parameter(&self, parameter_index: usize) -> bool {
        self.linked_body
            .as_ref()
            .is_some_and(|linked_body| linked_body.linked_slots.contains(&(parameter_index as u32)))
    }

    /// Whether the body's `global $$name;` has its name from this parameter,
    /// which the copy then has in its own slot.
    fn names_with(&self, parameter_index: usize) -> bool {
        self.linked_body
            .as_ref()
            .and_then(|linked_body| linked_body.name_link)
            .is_some_and(|name_link| name_link.name_slot as usize == parameter_index)
    }
}

/// A variable of a closure's function that a copy of its body gives the
/// value the closure has for it.
#[derive(Debug, Clone, Copy)]
struct TakenValue {
    variable_slot: u32,
    /// The value's place in the closure.
    value_index: u32,
    /// Whether it is a reference: `use (&$name)`, or a `static` variable.
    is_reference: bool,
}

/// `...$rest` or `func_get_args()` in a body that a call copies, which
/// only reads the list's elements by numbers written in the script and
/// counts them: the copy reads each from where the call has the value,
/// and makes no list.
#[derive(Debug, Clone, Copy)]
struct ListedArguments {
    /// The variable the list is in.
    list_slot: u32,
    /// The place of the call's first value in it.
    first_position: u32,
    /// How many values the body reads from it, at least: the call must
    /// give that many, since a missing one warns.
    needed_count: u32,
}

/// What a body that can be copied asks of the list of its call's values
/// ([`ListedArguments`]): `Ok(None)` when it has no such list, `Err`
/// when it has one that a copy can't do without.
fn find_listed_arguments(
    instruction_items: &[CodeInstruction],
) -> Result<Option<ListedArguments>, ()> {
    let mut listed_arguments: Option<ListedArguments> = None;
    for &code_instruction in instruction_items {
        if let CodeInstruction::ListArguments {
            target_slot,
            first_position,
            ..
        } = code_instruction
        {
            if listed_arguments.is_some() {
                return Err(());
            }
            listed_arguments = Some(ListedArguments {
                list_slot: target_slot,
                first_position,
                needed_count: 0,
            });
        }
    }
    let Some(mut listed_arguments) = listed_arguments else {
        return Ok(None);
    };
    let list_slot = listed_arguments.list_slot;
    for &code_instruction in instruction_items {
        match code_instruction {
            CodeInstruction::ListArguments { .. } => {}
            CodeInstruction::ReadOffset {
                target_slot,
                container_operand: ValueOperand::SlotValue(container_slot),
                key_operand: ValueOperand::ConstantValue(key_number),
                read_kind: OffsetReadKind::PlainRead,
                ..
            } if container_slot == list_slot => {
                let needed_count = u32::try_from(key_number)
                    .ok()
                    .and_then(|key_number| key_number.checked_add(1));
                let (Some(needed_count), true) = (needed_count, target_slot != list_slot) else {
                    return Err(());
                };
                listed_arguments.needed_count = listed_arguments.needed_count.max(needed_count);
            }
            CodeInstruction::CountItems {
                target_slot,
                source_operand: ValueOperand::SlotValue(source_slot),
                ..
            } if source_slot == list_slot && target_slot != list_slot => {}
            // The others a body with such a list may have: those whose
            // slots are all known here.
            CodeInstruction::CopyValue { .. }
            | CodeInstruction::ArithmeticValue { .. }
            | CodeInstruction::JoinValues { .. }
            | CodeInstruction::JoinParts { .. }
            | CodeInstruction::CompareValues { .. }
            | CodeInstruction::NotValue { .. }
            | CodeInstruction::CastValue { .. }
            | CodeInstruction::CheckType { .. }
            | CodeInstruction::ReadOffset { .. }
            | CodeInstruction::CountItems { .. }
            | CodeInstruction::RandomInto { .. }
            | CodeInstruction::EchoValue { .. }
            | CodeInstruction::PrintText { .. }
            | CodeInstruction::ReturnValue { .. } => {
                let is_using_list = find_written_slot(code_instruction) == Some(list_slot)
                    || list_read_slots(code_instruction).contains(&Some(list_slot));
                if is_using_list {
                    return Err(());
                }
            }
            _ => return Err(()),
        }
    }
    Ok(Some(listed_arguments))
}

impl InlineBody {
    /// Whether each instruction is a `return` of the temporary value that
    /// the one before it writes, which no jump leads past.
    fn list_given_values(step_items: &[CopiedStep], temporary_start: u32) -> Vec<bool> {
        let mut given_items: Vec<bool> = (0..step_items.len())
            .map(|body_index| {
                let CodeInstruction::ReturnValue {
                    return_operand: ValueOperand::SlotValue(return_slot),
                } = step_items[body_index].0
                else {
                    return false;
                };
                return_slot >= temporary_start
                    && body_index
                        .checked_sub(1)
                        .map(|before_index| step_items[before_index].0)
                        .is_some_and(|before_instruction| {
                            find_written_slot(before_instruction) == Some(return_slot)
                                && change_target(before_instruction, return_slot).is_some()
                        })
            })
            .collect();
        for target_index in step_items
            .iter()
            .filter_map(|&(code_instruction, _)| find_jump_target(code_instruction))
        {
            if let Some(is_given) = given_items.get_mut(target_index as usize) {
                *is_given = false;
            }
        }
        given_items
    }
}

/// The default value of a parameter, for a call that is copied.
#[derive(Debug, Clone, Copy, PartialEq)]
enum InlineDefault {
    /// The parameter has none, or one too long to copy: a call that needs
    /// it isn't copied.
    NoValue,
    /// One written in the script.
    WrittenValue(ValueOperand),
    /// One worked out where the call is copied.
    WorkedOut,
}

impl CalledFunction {
    /// Where the `value_count` values of a call go, the last of which have
    /// these names.
    fn place_arguments(&self, value_count: usize, name_items: &[ArgumentName]) -> ArgumentPlaces {
        let positional_count = value_count - name_items.len();
        let mut argument_places = ArgumentPlaces::list_in_order(positional_count);
        for (name_index, argument_name) in name_items.iter().enumerate() {
            let found_position = self
                .parameter_names
                .iter()
                .position(|parameter_name| *parameter_name == argument_name.argument_name)
                .map(|parameter_index| parameter_index as u32);
            let is_repeated = found_position.is_some_and(|parameter_index| {
                argument_places.position_items.contains(&parameter_index)
            });
            // The values after one that stops the call are never read.
            if (found_position.is_none() || is_repeated) && argument_places.failed_name.is_none() {
                argument_places.failed_name = Some((positional_count + name_index, is_repeated));
            }
            let parameter_index = found_position.unwrap_or(0);
            argument_places.position_items.push(parameter_index);
            argument_places.argument_count =
                argument_places.argument_count.max(parameter_index + 1);
        }
        argument_places.missing_parameter = (0..self.required_count as u32)
            .take_while(|&parameter_index| parameter_index < argument_places.argument_count)
            .find(|parameter_index| !argument_places.position_items.contains(parameter_index));
        argument_places
    }
}

impl ArgumentPlaces {
    /// Values with no names: each goes to the next parameter.
    fn list_in_order(value_count: usize) -> ArgumentPlaces {
        ArgumentPlaces {
            position_items: (0..value_count as u32).collect(),
            argument_count: value_count as u32,
            failed_name: None,
            missing_parameter: None,
        }
    }

    /// Whether nothing stops the call before it runs, but for too few
    /// values.
    fn is_complete(&self) -> bool {
        self.failed_name.is_none() && self.missing_parameter.is_none()
    }
}

impl InlineBody {
    /// Whether each parameter the call gives no value has a default value
    /// that can be copied. One left out before the last value given must
    /// have a written one: a stack trace shows it.
    fn has_defaults_for(&self, argument_places: &ArgumentPlaces) -> bool {
        // The list of the call's values is read from where they are: in
        // the order they are written, and as many as the body reads.
        if let Some(listed_arguments) = self.listed_arguments {
            let position_items = &argument_places.position_items;
            let is_ordered =
                (0..)
                    .zip(position_items)
                    .all(|(written_index, &parameter_index): (u32, &u32)| {
                        written_index == parameter_index
                    });
            let listed_count =
                (position_items.len() as u32).saturating_sub(listed_arguments.first_position);
            if !is_ordered || listed_count < listed_arguments.needed_count {
                return false;
            }
        }
        self.default_items
            .iter()
            .enumerate()
            .all(|(parameter_index, default_item)| {
                argument_places
                    .position_items
                    .contains(&(parameter_index as u32))
                    || match default_item {
                        InlineDefault::NoValue => false,
                        InlineDefault::WrittenValue(_) => true,
                        InlineDefault::WorkedOut => {
                            parameter_index >= argument_places.argument_count as usize
                        }
                    }
            })
    }
}

/// How many variables that surely have a value a scope with an `unset` (or
/// code that arrives) is followed for, at most.
const MAX_WATCHED_VARIABLES: usize = 256;

/// What surely has a value where a branch starts
/// ([`BlockCompiler::enter_branch`]).
struct BranchStart {
    set_length: usize,
    /// The variables themselves, when some can lose their values.
    set_slots: Option<Vec<u32>>,
}

/// The jumps of `break` and `continue` out of a loop or a `switch`, to
/// aim once it is compiled.
#[derive(Default)]
struct LevelJumps {
    leave_jumps: Vec<usize>,
    continue_jumps: Vec<usize>,
    /// The array a `foreach` goes over, which a way out of it lets go of.
    walked_slot: Option<u32>,
    /// Whether that loop is one by reference
    /// ([`CodeInstruction::WalkShared`]).
    is_shared_walk: bool,
}

/// A `foreach` whose body is being compiled.
struct ArrayWalk {
    is_shared_walk: bool,
    /// The slot that has the array of one by reference
    /// ([`CodeInstruction::StartSharedWalk`]).
    walked_slot: u32,
    list_slot: u32,
    value_slot: u32,
    key_slot: u32,
    start_jump: usize,
    body_index: u32,
    branch_start: BranchStart,
    line_number: u32,
}

/// Where a label is, once the compiler is there, and the jumps of the
/// `goto`s before it.
#[derive(Default)]
struct LabelPlace {
    place_index: Option<u32>,
    waiting_jumps: Vec<usize>,
}

/// What a call of a function runs.
struct CallTarget {
    /// The function, by index, when the call doesn't look for a name.
    function_index: u32,
    /// Whether that function exists from the script's start: whatever
    /// else declares its name stops the script.
    is_on_from_start: bool,
    /// The name, as the script writes it first, when only the moment of
    /// the call says which function has it.
    looked_name: Option<Box<str>>,
    /// The functions the program declares with the name, by index, when
    /// none is on from the start.
    body_items: Vec<u32>,
}

/// How many instructions a body a call copies may have, at most.
const MAX_INLINE_SIZE: usize = 16;

/// How many parameters with a type a function that a call copies may have,
/// at most: what a stack trace shows is kept for each.
const MAX_COPIED_CHECKS: usize = 8;

/// How many functions of one name a call looks at before it finds the
/// function by its name, and how many a call by a worked-out name compares
/// what it found with, at most.
const MAX_LOOKED_BODIES: usize = 4;
/// How many functions may have a parameter of the first name a call by
/// name gives, at most, for the call to try those it may find: each such
/// call goes through them when it is compiled.
const MAX_NAMED_FUNCTIONS: usize = 64;
/// How many instructions the calls of those before the last may have, at
/// most: the call's values are worked out in each.
const MAX_LOOKED_STEPS: usize = 64;

/// The functions with each name a call uses, by index, where the script's
/// own file doesn't declare it at its top level.
fn list_looked_bodies(script_program: &ScriptProgram) -> Vec<Vec<u32>> {
    let function_items = &script_program.function_items;
    let mut looked_items = vec![Vec::new(); function_items.len()];
    let mut called_name_map = NameMap::default();
    for (function_index, script_function) in function_items.iter().enumerate() {
        if script_function.is_called
            && !function_items[script_function.call_index].is_on_from_start()
        {
            called_name_map.insert(
                script_function.function_name.to_ascii_lowercase(),
                function_index,
            );
        }
    }
    if called_name_map.is_empty() {
        return looked_items;
    }
    for (function_index, script_function) in function_items.iter().enumerate() {
        if script_function.function_body.is_some()
            && let Some(&name_index) =
                called_name_map.get(&script_function.function_name.to_ascii_lowercase())
        {
            looked_items[name_index].push(function_index as u32);
        }
    }
    looked_items
}

/// The functions with a parameter of each name, by index.
fn list_parameter_functions(
    called_function_items: &[Option<CalledFunction>],
) -> NameMap<String, Vec<u32>> {
    let mut parameter_function_map: NameMap<String, Vec<u32>> = NameMap::default();
    for (function_index, called_function) in (0..).zip(called_function_items) {
        let Some(called_function) = called_function else {
            continue;
        };
        if called_function.is_unnamed {
            continue;
        }
        for parameter_name in &called_function.parameter_names {
            parameter_function_map
                .entry(parameter_name.clone())
                .or_default()
                .push(function_index);
        }
    }
    parameter_function_map
}

/// The body a call of the function at `function_index` copies here, if it
/// has one. A compiled program copies none of code from `eval` or a file it
/// finds when it runs: few such functions are called again and again by the
/// very code that declares them, and what copies them is 35 KiB of code.
fn view_copied_body(
    body_items: &[Option<InlineBody>],
    function_index: usize,
) -> Option<&InlineBody> {
    if cfg!(nphp_runtime) {
        return None;
    }
    body_items.get(function_index)?.as_ref()
}

/// The body a call copies, for each function by index.
fn find_inline_bodies(
    script_program: &ScriptProgram,
    #[cfg_attr(nphp_runtime, allow(unused_mut))] shared_slot_map: &mut SharedSlotMap,
    block_compiler: &mut BlockCompiler,
) -> Vec<Option<InlineBody>> {
    if cfg!(nphp_runtime) {
        return core::iter::repeat_with(|| None)
            .take(script_program.function_items.len())
            .collect();
    }
    let may_change_in_place = script_program.unset_scope.may_change_in_place()
        || script_program.function_items.iter().any(|script_function| {
            script_function
                .function_body
                .as_ref()
                .is_some_and(|function_body| function_body.unset_scope.may_change_in_place())
        });
    let mut looked_body_items = vec![false; script_program.function_items.len()];
    for call_target in &block_compiler.call_target_items {
        for &body_index in &call_target.body_items {
            looked_body_items[body_index as usize] = true;
        }
    }
    #[cfg_attr(nphp_runtime, allow(unused_mut))]
    let mut nesting_items = vec![false; script_program.function_items.len()];
    #[cfg_attr(nphp_runtime, allow(unused_mut))]
    let mut inline_body_items: Vec<Option<InlineBody>> = nesting_items
        .iter_mut()
        .enumerate()
        .map(|(function_index, is_nesting)| {
            create_inline_body(
                script_program,
                (function_index, looked_body_items[function_index]),
                shared_slot_map.find_scope(Some(function_index as u32)),
                (may_change_in_place, is_nesting),
                #[cfg(not(nphp_runtime))]
                None,
                block_compiler,
            )
        })
        .collect();
    // Then those that call a function whose body is copied, with that body
    // in theirs.
    #[cfg(not(nphp_runtime))]
    if nesting_items.contains(&true) && inline_body_items.iter().any(Option::is_some) {
        block_compiler.inline_body_items = inline_body_items.clone();
        for (function_index, is_nesting) in nesting_items.iter_mut().enumerate() {
            if !*is_nesting {
                continue;
            }
            let scope_key = Some(function_index as u32);
            if let Some(shared_scope) = shared_slot_map.change_scope(scope_key) {
                shared_scope.settle_calls(|called_index, argument_count| {
                    block_compiler.copies_sharing_call(called_index, argument_count)
                });
            }
            let nesting_body = create_inline_body(
                script_program,
                (function_index, looked_body_items[function_index]),
                shared_slot_map.find_scope(scope_key),
                (may_change_in_place, is_nesting),
                #[cfg(not(nphp_runtime))]
                None,
                block_compiler,
            );
            // One is too long with the calls in it, and stays without.
            if nesting_body.is_some() {
                inline_body_items[function_index] = nesting_body;
            }
        }
    }
    inline_body_items
}

/// The body that a call copies which gives a function variables that are
/// references, or whose function starts with `global $$name;`, for each
/// function by index. The program's uses of shared variables are marked.
#[cfg(not(nphp_runtime))]
fn find_linked_bodies(
    script_program: &ScriptProgram,
    block_compiler: &mut BlockCompiler,
) -> Vec<Option<InlineBody>> {
    let shared_slot_map = Rc::clone(&block_compiler.shared_slot_map);
    let mut looked_body_items = vec![false; script_program.function_items.len()];
    for call_target in &block_compiler.call_target_items {
        for &body_index in &call_target.body_items {
            looked_body_items[body_index as usize] = true;
        }
    }
    let mut find_body = |(function_index, is_looked_for): (usize, bool)| {
        let shared_scope = shared_slot_map.find_scope(Some(function_index as u32))?;
        let script_function = &script_program.function_items[function_index];
        let function_body = script_function.function_body.as_ref()?;
        if script_function.is_unnamed
            || function_body.gives_reference
            || function_body.rest_line.is_some()
        {
            return None;
        }
        let parameter_items = &function_body.parameter_items;
        let mut linked_slots: Vec<u32> = (0..)
            .zip(parameter_items)
            .filter(|(_, function_parameter)| function_parameter.is_reference)
            .map(|(parameter_slot, _)| parameter_slot)
            .collect();
        let mut name_link = None;
        let mut linked_statements = None;
        if let [ScriptStatement::IfBranch { branch_items, .. }] = &function_body.statement_list[..]
            && let [condition_branch] = &branch_items[..]
            && let ScriptExpression::LinkPlainName {
                name_value,
                linked_slot,
                line_number,
            } = &condition_branch.condition_value
        {
            let variable_slot = match &**name_value {
                &ScriptExpression::VariableRead { variable_slot, .. } => variable_slot,
                ScriptExpression::VariableByName {
                    name_value: shared_name,
                    ..
                } if let ScriptExpression::SharedName {
                    variable_slot,
                    is_global: false,
                } = **shared_name =>
                {
                    variable_slot
                }
                _ => return None,
            };
            if parameter_items.get(variable_slot)?.is_reference {
                return None;
            }
            linked_slots.push(*linked_slot as u32);
            // A function that is only called has no frame.
            let earlier_items = &script_program.function_items[..function_index];
            let earlier_count = earlier_items
                .iter()
                .filter(|script_function| script_function.function_body.is_some())
                .count();
            name_link = Some(NameLink {
                own_frame: earlier_count as u32 + 1,
                name_slot: variable_slot as u32,
                linked_slot: *linked_slot as u32,
                line_number: *line_number,
            });
            linked_statements = Some(&condition_branch.body_list);
        }
        if linked_slots.is_empty() || !shared_scope.shares_only(&linked_slots) {
            return None;
        }
        let linked_body = LinkedBody {
            linked_slots,
            name_link,
        };
        // The calls in it give their functions what its variables are.
        block_compiler.current_function = Some(function_index as u32);
        let inline_body = create_inline_body(
            script_program,
            (function_index, is_looked_for),
            Some(shared_scope),
            (true, &mut true),
            Some((linked_body, linked_statements.map(Vec::as_slice))),
            block_compiler,
        );
        block_compiler.current_function = None;
        inline_body
    };
    looked_body_items
        .into_iter()
        .enumerate()
        .map(&mut find_body)
        .collect()
}

/// The body a call of one function copies. `is_looked_for`: a call looks
/// for the function by its name. `is_nesting` says whether the bodies its
/// own calls copy are known; if not, it is set when one of them may be
/// what keeps this one from being copied.
fn create_inline_body(
    script_program: &ScriptProgram,
    (function_index, is_looked_for): (usize, bool),
    shared_scope: Option<&SharedScope>,
    (may_change_in_place, is_nesting): (bool, &mut bool),
    #[cfg(not(nphp_runtime))] linked_body: Option<(LinkedBody, Option<&[ScriptStatement]>)>,
    block_compiler: &mut BlockCompiler,
) -> Option<InlineBody> {
    let script_function = &script_program.function_items[function_index];
    let function_body = script_function.function_body.as_ref()?;
    #[cfg(not(nphp_runtime))]
    let (linked_body, linked_statements) = linked_body.unzip();
    #[cfg(not(nphp_runtime))]
    let linked_slots = linked_body
        .as_ref()
        .map_or(&[][..], |linked_body| &linked_body.linked_slots[..]);
    #[cfg(nphp_runtime)]
    let linked_slots: &[u32] = &[];
    let is_linked = !linked_slots.is_empty();
    // Only a closure calls it.
    if script_function.is_unnamed && (cfg!(nphp_runtime) || function_body.gives_reference) {
        return None;
    }
    // Each variable with a reference has the closure's, but for those it
    // gives a call.
    if script_function.is_unnamed
        && shared_scope.is_some_and(|shared_scope| shared_scope.gives_variables())
    {
        return None;
    }
    // Its variables that are its caller's are changed where they
    // are. Not one whose value has a type, which is checked apart,
    // and no others used with `&`.
    let parameter_items = &function_body.parameter_items;
    let has_others = shared_scope
        .is_some_and(|shared_scope| !shared_scope.is_only_shared(parameter_items, *is_nesting));
    if function_body.is_rest_reference
        || (function_body.gives_reference && !gives_returned_value(function_body))
        || parameter_items.iter().any(|function_parameter| {
            function_parameter.is_reference && function_parameter.declared_type.is_some()
        })
    {
        return None;
    }
    if has_others && !script_function.is_unnamed && !is_linked {
        *is_nesting = true;
        return None;
    }
    let shared_parameters: Vec<u32> = (0..)
        .zip(parameter_items)
        .filter(|(_, function_parameter)| function_parameter.is_reference && !is_linked)
        .map(|(parameter_index, _)| parameter_index)
        .collect();
    let is_called = if script_function.is_on_from_start() {
        script_function.is_called
    } else {
        function_body.file_index == 0 && is_looked_for
    };
    if !is_called && !script_function.is_unnamed {
        return None;
    }
    let variable_count = function_body.variable_names.count_names() as u32;
    #[cfg(not(nphp_runtime))]
    {
        block_compiler.general_count = 0;
    }
    block_compiler.slot_count = variable_count;
    block_compiler.variable_count = variable_count;
    block_compiler.unset_scope = function_body.unset_scope.clone();
    block_compiler.written_names = Some(Rc::clone(&function_body.variable_names));
    // The body runs in its callers' scopes too.
    block_compiler.unset_scope.changes_in_place = may_change_in_place || *is_nesting;
    #[cfg(not(nphp_runtime))]
    {
        block_compiler.source_scope = Some(function_index as u32);
    }
    #[cfg(not(nphp_runtime))]
    let linked_part = linked_statements.flatten().map(|linked_statements| {
        let mut linked_part = function_body.clone();
        linked_part.statement_list = linked_statements.to_vec();
        linked_part
    });
    #[cfg(not(nphp_runtime))]
    let copied_part = linked_part.as_ref().unwrap_or(function_body);
    #[cfg(nphp_runtime)]
    let copied_part = function_body;
    let mut code_block = compile_copied_body(
        (function_index as u32, script_function.is_unnamed),
        copied_part,
        shared_scope,
        block_compiler,
    );
    #[cfg(not(nphp_runtime))]
    {
        block_compiler.source_scope = None;
        // Its calls of values may be copied themselves.
        if core::mem::take(&mut block_compiler.lacks_bodies) {
            *is_nesting = true;
        }
    }
    // The calls of values it finds when they run are not what a copy of the
    // likely ones costs.
    #[cfg(not(nphp_runtime))]
    let general_count = core::mem::take(&mut block_compiler.general_count);
    #[cfg(nphp_runtime)]
    let general_count = 0;
    let has_likely_calls = general_count != 0;
    if function_body.gives_reference
        && !trim_giving_body(&mut code_block, variable_count, &shared_parameters)
    {
        return None;
    }
    let first_value_slot = if shared_parameters.is_empty() && !is_linked {
        skip_first_values(&mut code_block, variable_count, block_compiler.static_start)
    } else {
        None
    };
    let taken_items = match script_function.is_unnamed {
        true => list_taken_values(function_body, &mut code_block)?,
        false => Vec::new(),
    };
    let is_taken_reference = |variable_slot: u32| {
        linked_slots.contains(&variable_slot)
            || taken_items.iter().any(|taken_value| {
                taken_value.is_reference && taken_value.variable_slot == variable_slot
            })
    };
    let instruction_count = code_block.instruction_items.len();
    let instruction_items = &code_block.instruction_items;
    // A step on `$GLOBALS['name']` and the end of its temporary
    // value are one step with the one they are for, where the
    // copy runs in the script's own scope.
    let global_count = instruction_items
        .iter()
        .filter(|code_instruction| {
            matches!(
                code_instruction,
                CodeInstruction::ReadGlobal { .. }
                    | CodeInstruction::WriteGlobal { .. }
                    | CodeInstruction::FillGlobal { .. }
                    | CodeInstruction::UnsetSlot { .. }
            )
        })
        .count();
    if instruction_count - global_count - general_count > MAX_INLINE_SIZE
        || instruction_count - general_count > 2 * MAX_INLINE_SIZE
        || instruction_count > 4 * MAX_INLINE_SIZE
    {
        return None;
    }
    let is_simple = |code_instruction: CodeInstruction| match code_instruction {
        CodeInstruction::ReturnValue { .. } => true,
        // Whether a `static` variable has its first value yet.
        CodeInstruction::JumpIfPresent { checked_slot, .. }
            if instruction_items.iter().any(|read_step| {
                matches!(read_step, CodeInstruction::ReadGlobal { target_slot, global_slot, .. }
                    if *target_slot == checked_slot
                        && *global_slot >= block_compiler.static_start)
            }) =>
        {
            true
        }
        // An `isset` or `??` of a variable, which a copy could
        // find set from an earlier turn, isn't copied.
        CodeInstruction::JumpIfPresent { .. }
        | CodeInstruction::JumpUnlessDeclared { .. }
        | CodeInstruction::JumpUnlessArray { .. }
        | CodeInstruction::WalkNext { .. } => false,
        // Functions of the script it calls have the frame of its
        // call in their stack traces, which a copy hasn't.
        #[cfg(not(nphp_runtime))]
        CodeInstruction::CallExtensionSlots { function_index, .. } => {
            !crate::extension_registry::find_entry(function_index)
                .function_facts
                .calls_script
        }
        // What a value calls that is none of the likely functions. A stack
        // trace shows the copied call below it.
        CodeInstruction::FindFunction { .. }
        | CodeInstruction::CallFound { .. }
        | CodeInstruction::RefuseUnbuilt { .. } => has_likely_calls,
        // They ask for the variables of a frame, or for whether
        // one has a value.
        CodeInstruction::UseScope { .. } | CodeInstruction::CompactSlot { .. } => false,
        // The reference a closure has, which the copy lets go of when it
        // ends.
        CodeInstruction::ReadShared { variable_slot, .. }
        | CodeInstruction::WriteShared { variable_slot, .. }
            if is_taken_reference(variable_slot) =>
        {
            true
        }
        // The copy's variables would keep their references for the
        // next turn of a loop around the call.
        CodeInstruction::ReadShared { .. }
        | CodeInstruction::WriteShared { .. }
        | CodeInstruction::ShareSlot { .. }
        | CodeInstruction::ShareGlobal { .. }
        | CodeInstruction::LinkByName { .. }
        | CodeInstruction::ShareSpread { .. }
        | CodeInstruction::AskParameter { .. }
        | CodeInstruction::BindResult { .. }
        | CodeInstruction::StartSharedWalk { .. }
        | CodeInstruction::WalkShared { .. }
        | CodeInstruction::StartPlainWalk { .. }
        | CodeInstruction::TurnPlainWalk { .. }
        | CodeInstruction::EndSharedWalk { .. } => false,
        CodeInstruction::ChangePath { path_action, .. } if path_action.is_sharing() => {
            function_body.gives_reference
        }
        // The script's own variables are the same ones wherever
        // the copy runs; where that is the script's own scope, its
        // steps look for no reference.
        CodeInstruction::ReadGlobal { global_slot, .. }
        | CodeInstruction::WriteGlobal { global_slot, .. }
        | CodeInstruction::FillGlobal { global_slot } => {
            !block_compiler.shared_global_slots.contains(&global_slot)
        }
        CodeInstruction::ReadByName { frame_index, .. }
        | CodeInstruction::WriteByName { frame_index, .. } => {
            frame_index == GLOBAL_FRAME && !block_compiler.shares_globals
        }
        // The end of a temporary value; a variable of the body may
        // be the caller's own.
        CodeInstruction::UnsetSlot { variable_slot, .. } => variable_slot >= variable_count,
        _ if let Some(target_index) = find_jump_target(code_instruction) => {
            target_index as usize <= instruction_count
        }
        _ => {
            find_written_slot(code_instruction).is_some()
                || matches!(
                    code_instruction,
                    CodeInstruction::PrintText { .. }
                        | CodeInstruction::EchoValue { .. }
                        | CodeInstruction::StopReturn { .. }
                        | CodeInstruction::PathKey { .. }
                        | CodeInstruction::CountArguments { .. }
                        | CodeInstruction::ListArguments { .. }
                        | CodeInstruction::SetPlace { .. }
                        | CodeInstruction::MoveValue { .. }
                        | CodeInstruction::WriteOffset { .. }
                        | CodeInstruction::ChangePath {
                            result_slot: NO_RESULT_SLOT,
                            ..
                        }
                )
        }
    };
    if !instruction_items
        .iter()
        .all(|&code_instruction| is_simple(code_instruction))
    {
        // Its calls may be copied themselves.
        *is_nesting |= instruction_items.iter().all(|&code_instruction| {
            matches!(
                code_instruction,
                CodeInstruction::StartCall { .. }
                    | CodeInstruction::PassArgument { .. }
                    | CodeInstruction::FinishCall { .. }
            ) || is_simple(code_instruction)
        });
        return None;
    }
    let set_variable_map = find_set_variables(
        instruction_items,
        (variable_count, function_body.parameter_items.len() as u32),
        &function_body.unset_scope,
    );
    // The closure has a value for each, or its call isn't a copy.
    let is_taken_value = |variable_slot: u32| {
        linked_slots.contains(&variable_slot)
            || !function_body.unset_scope.may_unset(variable_slot as usize)
                && taken_items
                    .iter()
                    .any(|taken_value| taken_value.variable_slot == variable_slot)
    };
    // Each variable read has a value whichever way the body went
    // there: a copy finds a variable of an earlier turn set, where
    // PHP warns of one with no value.
    for (instruction_index, &code_instruction) in instruction_items.iter().enumerate() {
        for read_slot in list_read_slots(code_instruction).into_iter().flatten() {
            if read_slot < variable_count
                && !set_variable_map.is_set_before(instruction_index, read_slot)
                && !is_taken_value(read_slot)
            {
                return None;
            }
        }
    }
    let parameter_count = function_body.parameter_items.len();
    let has_paths =
        instruction_items
            .iter()
            .enumerate()
            .any(|(instruction_index, &code_instruction)| {
                find_jump_target(code_instruction).is_some()
                    || (matches!(code_instruction, CodeInstruction::ReturnValue { .. })
                        && instruction_index + 1 != instruction_count)
            });
    let mut written_parameter_items = vec![false; parameter_count];
    let mut released_slots = Vec::new();
    let mut copied_slots = Vec::new();
    for &code_instruction in &code_block.instruction_items {
        // An element, and a cast that gives the array itself, may
        // be an array others hold too.
        let shared_slot = match code_instruction {
            CodeInstruction::CopyValue {
                target_slot,
                source_operand: ValueOperand::SlotValue(_),
            }
            | CodeInstruction::ReadOffset { target_slot, .. }
            | CodeInstruction::ReadPath { target_slot, .. }
            | CodeInstruction::CallExtension { target_slot, .. }
            | CodeInstruction::CallArray { target_slot, .. }
            | CodeInstruction::CallExtensionSlots { target_slot, .. }
            | CodeInstruction::ReadShared { target_slot, .. }
            | CodeInstruction::CallFound { target_slot, .. }
                if target_slot < variable_count =>
            {
                Some(target_slot)
            }
            CodeInstruction::CastValue {
                cast_kind: CastKind::ArrayItems,
                target_slot,
                ..
            } => Some(target_slot),
            _ => None,
        };
        if let Some(target_slot) = shared_slot
            && !copied_slots.contains(&target_slot)
        {
            copied_slots.push(target_slot);
        }
        let (step_slot, result_slot) = match code_instruction {
            CodeInstruction::StepInto { variable_slot, .. } => (Some(variable_slot), None),
            CodeInstruction::WriteOffset {
                result_slot,
                container_slot,
                ..
            } => {
                if !released_slots.contains(&container_slot) {
                    released_slots.push(container_slot);
                }
                (Some(container_slot), Some(result_slot))
            }
            CodeInstruction::ChangePath { container_slot, .. } => {
                if !released_slots.contains(&container_slot) {
                    released_slots.push(container_slot);
                }
                (Some(container_slot), None)
            }
            CodeInstruction::MoveValue { target_slot, .. }
            | CodeInstruction::ReadGlobal { target_slot, .. }
            | CodeInstruction::ReadShared { target_slot, .. }
            | CodeInstruction::CallFound { target_slot, .. }
            | CodeInstruction::ReadByName { target_slot, .. } => (Some(target_slot), None),
            _ => (None, None),
        };
        for written_slot in [find_written_slot(code_instruction), step_slot, result_slot]
            .into_iter()
            .flatten()
        {
            if let Some(written_item) = written_parameter_items.get_mut(written_slot as usize) {
                *written_item = true;
            }
        }
    }
    // A parameter whose reference the body has is in a slot of its own,
    // its default value too.
    for &linked_slot in linked_slots {
        if let Some(written_item) = written_parameter_items.get_mut(linked_slot as usize) {
            *written_item = true;
        }
    }
    // A temporary value the body lets go of itself needs no more.
    if !has_paths {
        released_slots.retain(|&released_slot| {
            released_slot < variable_count
                || !instruction_items.contains(&CodeInstruction::UnsetSlot {
                    variable_slot: released_slot,
                    keeps_room: false,
                })
        });
    }
    // A list of the call's values: only one the copy reads from
    // where the values are, in a body with one way through, that
    // leaves the parameters in it as the call gave them.
    let listed_arguments = find_listed_arguments(instruction_items).ok()?;
    if let Some(listed_arguments) = listed_arguments
        && (has_paths
            || written_parameter_items
                .iter()
                .skip(listed_arguments.first_position as usize)
                .any(|&is_written| is_written))
    {
        return None;
    }
    let changes_globals = is_linked
        || instruction_items.iter().any(|code_instruction| {
            matches!(
                code_instruction,
                CodeInstruction::WriteGlobal { .. }
                    | CodeInstruction::FillGlobal { .. }
                    | CodeInstruction::WriteByName { .. }
                    | CodeInstruction::ReadGlobal { is_taken: true, .. }
                    | CodeInstruction::ReadByName { is_taken: true, .. }
                    | CodeInstruction::CallFound { .. }
            )
        });
    let changed_slots = (!is_linked
        && !instruction_items.iter().any(|code_instruction| {
            matches!(
                code_instruction,
                CodeInstruction::WriteByName { .. }
                    | CodeInstruction::CallFound { .. }
                    | CodeInstruction::ReadByName { is_taken: true, .. }
            )
        }))
    .then(|| {
        instruction_items
            .iter()
            .filter_map(|code_instruction| match *code_instruction {
                CodeInstruction::WriteGlobal { global_slot, .. }
                | CodeInstruction::FillGlobal { global_slot }
                | CodeInstruction::ReadGlobal {
                    global_slot,
                    is_taken: true,
                    ..
                } => Some(global_slot),
                _ => None,
            })
            .collect()
    });
    // The caller's variable may be the one `$GLOBALS` names.
    if (!shared_parameters.is_empty() || is_linked)
        && (listed_arguments.is_some()
            || instruction_items.iter().any(|code_instruction| {
                matches!(
                    code_instruction,
                    CodeInstruction::ReadGlobal { .. }
                        | CodeInstruction::WriteGlobal { .. }
                        | CodeInstruction::FillGlobal { .. }
                        | CodeInstruction::ReadByName { .. }
                        | CodeInstruction::WriteByName { .. }
                )
            }))
    {
        return None;
    }
    for taken_value in &taken_items {
        if taken_value.is_reference {
            copied_slots.retain(|&copied_slot| copied_slot != taken_value.variable_slot);
            released_slots.push(taken_value.variable_slot);
        } else if !released_slots.contains(&taken_value.variable_slot)
            && !copied_slots.contains(&taken_value.variable_slot)
        {
            copied_slots.push(taken_value.variable_slot);
        }
    }
    copied_slots.retain(|copied_slot| !linked_slots.contains(copied_slot));
    released_slots.retain(|released_slot| !linked_slots.contains(released_slot));
    released_slots.extend_from_slice(linked_slots);
    released_slots.retain(|released_slot| !shared_parameters.contains(released_slot));
    copied_slots.retain(|copied_slot| !shared_parameters.contains(copied_slot));
    let default_items = function_body
        .parameter_items
        .iter()
        .map(|function_parameter| {
            let default_value = function_parameter.default_value.as_ref();
            default_value.map_or(InlineDefault::NoValue, |default_value| {
                block_compiler.find_inline_default(default_value)
            })
        })
        .collect();
    let follows_rule = code_block.instruction_items.iter().any(|code_instruction| {
        matches!(
            code_instruction,
            CodeInstruction::CallFound { .. }
                | CodeInstruction::CallNamed { .. }
                | CodeInstruction::CheckFunction { .. }
                | CodeInstruction::ReadArgument { .. }
                | CodeInstruction::RandomInto { .. }
                | CodeInstruction::CallExtension { .. }
                | CodeInstruction::CallArray { .. }
                | CodeInstruction::CallExtensionSlots { .. }
        )
    });
    Some(InlineBody {
        rule_file_index: follows_rule.then_some(function_body.file_index),
        function_index: function_index as u32,
        function_name: script_function.function_name.as_str().into(),
        instruction_items: code_block.instruction_items,
        place_items: code_block.place_items,
        slot_count: block_compiler.slot_count,
        variable_count,
        parameter_count: parameter_count as u32,
        default_items,
        written_parameter_items,
        released_slots,
        copied_slots,
        has_paths,
        listed_arguments,
        changes_globals,
        changed_slots,
        first_value_slot,
        shared_parameters,
        gives_element: function_body.gives_reference,
        taken_items,
        #[cfg(not(nphp_runtime))]
        linked_body,
    })
}

/// The steps of a body that calls copy.
fn compile_copied_body(
    (function_index, is_unnamed): (u32, bool),
    function_body: &FunctionBody,
    shared_scope: Option<&SharedScope>,
    block_compiler: &mut BlockCompiler,
) -> CodeBlock {
    #[cfg(not(nphp_runtime))]
    if is_unnamed && let Some(shared_scope) = shared_scope {
        // The references are the closure's: the copy reads and writes
        // them where they are.
        let shared_body = crate::shared_variables::mark_body_variables(function_body, shared_scope);
        let named_read_slots = block_compiler.named_read_slots.replace(Vec::new());
        block_compiler.compile_body((function_index, &shared_body), true);
        block_compiler.named_read_slots = named_read_slots;
        block_compiler.given_variable = None;
        return block_compiler.take_block(0, 0);
    }
    let _ = (is_unnamed, shared_scope);
    block_compiler.compile_body((function_index, function_body), true);
    block_compiler.given_variable = None;
    block_compiler.take_block(0, 0)
}

/// What a closure's function has from its closure. A `static` variable has
/// the closure's reference itself: the steps that give it that one go.
/// `None` for one that gets it past the body's start.
fn list_taken_values(
    function_body: &FunctionBody,
    code_block: &mut CodeBlock,
) -> Option<Vec<TakenValue>> {
    let mut taken_items: Vec<TakenValue> = (0..)
        .zip(&function_body.captured_items)
        .map(|(value_index, captured_variable)| TakenValue {
            variable_slot: captured_variable.variable_slot as u32,
            value_index,
            is_reference: captured_variable.is_reference,
        })
        .collect();
    let mut start_count = 0;
    while let Some(&CodeInstruction::ShareSlot {
        target_slot,
        source_slot,
    }) = code_block.instruction_items.get(start_count)
    {
        taken_items
            .iter_mut()
            .find(|taken_value| taken_value.variable_slot == source_slot)?
            .variable_slot = target_slot;
        start_count += 1;
    }
    if start_count == 0 {
        return Some(taken_items);
    }
    code_block.instruction_items.drain(..start_count);
    code_block.place_items.drain(..start_count);
    for code_instruction in &mut code_block.instruction_items {
        if let Some(target_index) = find_jump_target(*code_instruction) {
            let moved_index = target_index.checked_sub(start_count as u32)?;
            change_jump_target(code_instruction, moved_index);
        }
    }
    Some(taken_items)
}

/// Takes away the steps a body starts with that give its `static` variables
/// the first values it works out. Gives the slot that says whether the last
/// of them has its value.
fn skip_first_values(
    code_block: &mut CodeBlock,
    variable_count: u32,
    static_start: u32,
) -> Option<u32> {
    let instruction_items = &code_block.instruction_items;
    let mut first_value_slot = None;
    let mut start_index = 0;
    while let Some(
        &[
            CodeInstruction::ReadGlobal {
                target_slot,
                global_slot,
                is_quiet: true,
                is_taken: false,
            },
            CodeInstruction::JumpIfPresent {
                checked_slot,
                jump_when: true,
                target_index,
            },
            ..,
        ],
    ) = instruction_items.get(start_index..)
        && target_slot == checked_slot
        && target_slot >= variable_count
        && global_slot > static_start
        && instruction_items.get((target_index as usize).wrapping_sub(1))
            == Some(&CodeInstruction::WriteGlobal {
                global_slot,
                source_operand: ValueOperand::ConstantValue(1),
            })
    {
        first_value_slot = Some(global_slot);
        start_index = target_index as usize;
        // The ends of what those steps used.
        while let Some(&CodeInstruction::UnsetSlot { variable_slot, .. }) =
            instruction_items.get(start_index)
            && variable_slot >= variable_count
        {
            start_index += 1;
        }
    }
    first_value_slot?;
    let mut later_items = instruction_items[start_index..].to_vec();
    for code_instruction in &mut later_items {
        if let Some(target_index) = find_jump_target(*code_instruction) {
            let new_index = (target_index as usize).checked_sub(start_index)?;
            change_jump_target(code_instruction, new_index as u32);
        }
    }
    code_block.instruction_items = later_items;
    code_block.place_items.drain(..start_index);
    first_value_slot
}

/// Whether a `function &name()` ends in a `return` of its own, before the
/// one the reader puts at the end of each.
fn gives_returned_value(function_body: &FunctionBody) -> bool {
    matches!(
        *function_body.statement_list,
        [
            ..,
            ScriptStatement::ReturnValue { .. },
            ScriptStatement::ReturnValue { .. }
        ]
    ) && function_body.returned_type.is_none()
}

/// Whether the body of a `function &name()` gives an element of one of its
/// parameters `&$name` itself, by its last step, and shares nothing else:
/// that step is its last then. The ends of temporary values it never had
/// go.
fn trim_giving_body(
    code_block: &mut CodeBlock,
    variable_count: u32,
    shared_parameters: &[u32],
) -> bool {
    let instruction_items = &code_block.instruction_items;
    let mut sharing_places = (0..)
        .zip(instruction_items)
        .filter(|(_, code_instruction)| {
            matches!(
                code_instruction,
                CodeInstruction::ChangePath { path_action, .. } if path_action.is_sharing()
            )
        });
    let (
        Some((
            share_index,
            &CodeInstruction::ChangePath {
                result_slot,
                container_slot,
                path_action: PathAction::TakeReference,
                key_count,
                ..
            },
        )),
        None,
    ) = (sharing_places.next(), sharing_places.next())
    else {
        return false;
    };
    let end_index = share_index + 1 + key_count as usize;
    let Some(
        [
            ended_items @ ..,
            CodeInstruction::ReturnValue { return_operand },
        ],
    ) = instruction_items.get(end_index..)
    else {
        return false;
    };
    let written_slots: Vec<u32> = instruction_items[..end_index]
        .iter()
        .filter_map(|&code_instruction| find_written_slot(code_instruction))
        .collect();
    if *return_operand != ValueOperand::SlotValue(result_slot)
        || result_slot < variable_count
        || !shared_parameters.contains(&container_slot)
        || !ended_items.iter().all(|code_instruction| {
            matches!(
                code_instruction,
                CodeInstruction::UnsetSlot { variable_slot, .. }
                    if *variable_slot >= variable_count && !written_slots.contains(variable_slot)
            )
        })
    {
        return false;
    }
    code_block.instruction_items.truncate(end_index);
    code_block.place_items.truncate(end_index);
    true
}

/// Adds the blocks for calls that leave out parameters before their last
/// value ([`BytecodeProgram::skipped_block_items`]), each with a frame laid
/// out as its function's. Gives each function's, by index.
fn add_skipped_blocks(
    script_program: &ScriptProgram,
    block_compiler: &mut BlockCompiler,
    block_items: &mut Vec<CodeBlock>,
    frame_items: &mut Vec<FrameLayout>,
) -> Vec<Option<usize>> {
    let mut skipped_block_items = vec![None; script_program.function_items.len()];
    let mut is_any_named = script_program.uses_eval;
    let mut leaves_gap_items = vec![false; skipped_block_items.len()];
    for code_instruction in block_items
        .iter()
        .flat_map(|code_block| &code_block.instruction_items)
    {
        match *code_instruction {
            CodeInstruction::CallNamed { .. } => is_any_named = true,
            CodeInstruction::FinishCall {
                function_index,
                leaves_gap: true,
                ..
            } => leaves_gap_items[function_index as usize] = true,
            _ => {}
        }
    }
    let mut function_frames = vec![None; skipped_block_items.len()];
    for frame_layout in frame_items.iter().rev() {
        if let Some(function_index) = frame_layout.function_index {
            function_frames[function_index] = Some(*frame_layout);
        }
    }
    for (function_index, script_function) in script_program.function_items.iter().enumerate() {
        if !(is_any_named || leaves_gap_items[function_index]) {
            continue;
        }
        let Some(function_body) = script_function
            .function_body
            .as_ref()
            .filter(|function_body| function_body.may_fill_first())
        else {
            continue;
        };
        let Some(mut frame_layout) = function_frames[function_index] else {
            continue;
        };
        let count_slot = frame_layout
            .argument_list_slot
            .expect("a function with default values keeps how many values it got");
        frame_layout.name_store_slot = None;
        block_compiler.slot_count = frame_layout.variable_count;
        block_compiler.variable_count = frame_layout.variable_count;
        block_compiler.current_file_index = function_body.file_index;
        block_compiler.current_frame_index = frame_items.len() as u32;
        block_compiler.current_function = Some(function_index as u32);
        block_compiler.compile_skipped(function_index as u32, function_body, count_slot);
        // The function's own block starts with the same steps, whose
        // temporary values these are.
        assert!(block_compiler.slot_count <= count_slot);
        let mut skipped_block =
            block_compiler.take_block(function_body.file_index, frame_items.len());
        skipped_block.body_function = Some(function_index);
        skipped_block_items[function_index] = Some(block_items.len());
        block_items.push(skipped_block);
        frame_items.push(frame_layout);
    }
    skipped_block_items
}

/// The slots an instruction of a body a call may copy reads, in the
/// order of its operands.
pub(crate) fn list_read_slots(
    code_instruction: CodeInstruction,
) -> [Option<u32>; JOINED_PART_COUNT] {
    let read_slot = |value_operand: ValueOperand| match value_operand {
        ValueOperand::SlotValue(slot_index) => Some(slot_index),
        _ => None,
    };
    let (first_slot, second_slot) = match code_instruction {
        CodeInstruction::JoinParts { part_items, .. } => {
            return part_items.map(|part_operand| part_operand.find_operand().and_then(read_slot));
        }
        CodeInstruction::CallExtension { .. } | CodeInstruction::CallArray { .. } => {
            return list_operands(code_instruction)
                .map(|argument_operand| argument_operand.and_then(read_slot));
        }
        CodeInstruction::EchoValue {
            echo_operand: source_operand,
        }
        | CodeInstruction::CopyValue { source_operand, .. }
        | CodeInstruction::CheckType { source_operand, .. }
        | CodeInstruction::CastValue { source_operand, .. }
        | CodeInstruction::NotValue { source_operand, .. }
        | CodeInstruction::ReturnValue {
            return_operand: source_operand,
        } => (read_slot(source_operand), None),
        CodeInstruction::ArithmeticValue {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::JoinValues {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::CompareValues {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::RandomInto {
            minimum_operand: left_operand,
            maximum_operand: right_operand,
            ..
        } => (read_slot(left_operand), read_slot(right_operand)),
        CodeInstruction::ReadOffset {
            container_operand,
            key_operand,
            ..
        } => (read_slot(container_operand), read_slot(key_operand)),
        CodeInstruction::ReadPath {
            container_operand, ..
        } => (read_slot(container_operand), None),
        CodeInstruction::PathKey { key_operand } => (key_operand.and_then(read_slot), None),
        CodeInstruction::CountItems { source_operand, .. }
        | CodeInstruction::SetPlace { source_operand, .. }
        | CodeInstruction::WriteGlobal { source_operand, .. }
        | CodeInstruction::WriteShared { source_operand, .. }
        | CodeInstruction::ReadByName {
            name_operand: source_operand,
            ..
        }
        | CodeInstruction::LinkByName {
            name_operand: source_operand,
            is_stored: false,
            ..
        }
        | CodeInstruction::UsePointer { source_operand, .. } => (read_slot(source_operand), None),
        CodeInstruction::WriteByName {
            name_operand,
            source_operand,
            ..
        } => (read_slot(name_operand), read_slot(source_operand)),
        CodeInstruction::LinkByName {
            linked_slot,
            name_operand,
            ..
        } => (read_slot(name_operand), Some(linked_slot)),
        CodeInstruction::ChangePath {
            container_slot,
            stored_operand,
            ..
        } => (
            Some(container_slot),
            read_slot(stored_operand.find_operand()),
        ),
        CodeInstruction::ChangeArray { changed_slot, .. } => (Some(changed_slot), None),
        CodeInstruction::WriteOffset {
            container_slot,
            key_operand,
            stored_operand,
            ..
        } => {
            let mut read_slots = [None; JOINED_PART_COUNT];
            read_slots[..3].copy_from_slice(&[
                Some(container_slot),
                read_slot(key_operand),
                read_slot(stored_operand.find_operand()),
            ]);
            return read_slots;
        }
        CodeInstruction::JumpIfCompare {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::JumpIfLess {
            left_operand,
            right_operand,
            ..
        } => (read_slot(left_operand), read_slot(right_operand)),
        CodeInstruction::JumpIfValue {
            condition_operand, ..
        } => (read_slot(condition_operand), None),
        CodeInstruction::StepSlot { variable_slot, .. }
        | CodeInstruction::StepInto { variable_slot, .. } => (Some(variable_slot), None),
        CodeInstruction::UseClosure {
            closure_step: ClosureStep::CopyIfSet { source_slot },
            ..
        } => (Some(source_slot), None),
        #[cfg(not(nphp_runtime))]
        CodeInstruction::UseClosure {
            closure_step: ClosureStep::CopyTaken { closure_slot, .. },
            ..
        } => (Some(closure_slot), None),
        #[cfg(not(nphp_runtime))]
        CodeInstruction::JumpUnlessClosure { checked_slot, .. } => (Some(checked_slot), None),
        _ => (None, None),
    };
    let mut read_slots = [None; JOINED_PART_COUNT];
    read_slots[0] = first_slot;
    read_slots[1] = second_slot;
    read_slots
}

/// The slot a simple instruction writes; `None` for any other.
pub fn find_written_slot(code_instruction: CodeInstruction) -> Option<u32> {
    match code_instruction {
        CodeInstruction::CopyValue { target_slot, .. }
        | CodeInstruction::CheckType { target_slot, .. }
        | CodeInstruction::ArithmeticValue { target_slot, .. }
        | CodeInstruction::JoinValues { target_slot, .. }
        | CodeInstruction::JoinParts { target_slot, .. }
        | CodeInstruction::CallExtension { target_slot, .. }
        | CodeInstruction::CallArray { target_slot, .. }
        | CodeInstruction::CallExtensionSlots { target_slot, .. }
        | CodeInstruction::ReadOffset { target_slot, .. }
        | CodeInstruction::ReadPath { target_slot, .. }
        | CodeInstruction::CountItems { target_slot, .. }
        | CodeInstruction::CompareValues { target_slot, .. }
        | CodeInstruction::NotValue { target_slot, .. }
        | CodeInstruction::CastValue { target_slot, .. }
        | CodeInstruction::StepInto { target_slot, .. }
        | CodeInstruction::ReadConstant { target_slot, .. }
        | CodeInstruction::LoadPlacePath { target_slot, .. }
        | CodeInstruction::RandomInto { target_slot, .. } => Some(target_slot),
        CodeInstruction::StepSlot { variable_slot, .. } => Some(variable_slot),
        // One that moves the pointer writes the array's slot too.
        CodeInstruction::UsePointer {
            target_slot,
            pointer_use,
            ..
        } if !pointer_use.is_moving() => Some(target_slot),
        #[cfg(not(nphp_runtime))]
        CodeInstruction::UseClosure {
            target_slot,
            closure_step:
                ClosureStep::CreateClosure { .. }
                | ClosureStep::GiveFunction { .. }
                | ClosureStep::NameFunction { .. }
                | ClosureStep::CopyIfSet { .. }
                | ClosureStep::CopyTaken { .. },
        } => Some(target_slot),
        _ => None,
    }
}

/// The variables of the first `variable_count` slots that surely have a
/// value when each instruction starts: those every way to it has
/// written. A function's block starts with the first `parameter_count`
/// parameters set, those a call must give a value; a file's
/// block starts with none, as it may run in any frame. `unset` takes a
/// variable's value away, and so can the code an `include` or `eval` runs:
/// `unset_scope` says which (a `return` moves a value out as its frame
/// ends).
pub fn find_set_variables(
    instruction_items: &[CodeInstruction],
    (variable_count, parameter_count): (u32, u32),
    unset_scope: &UnsetScope,
) -> SetVariableMap {
    let word_count = (variable_count as usize).div_ceil(64);
    let instruction_count = instruction_items.len();
    let mut set_variable_map = SetVariableMap {
        word_count,
        word_items: vec![0; (instruction_count + 1) * word_count],
    };
    if word_count == 0 || instruction_count == 0 {
        return set_variable_map;
    }
    let mut reached_items = vec![false; instruction_count + 1];
    let mut start_words = vec![0u64; word_count];
    for slot_index in 0..parameter_count.min(variable_count) as usize {
        start_words[slot_index / 64] |= 1 << (slot_index % 64);
    }
    set_variable_map.word_items[..word_count].copy_from_slice(&start_words);
    reached_items[0] = true;
    let mut waiting_items = vec![0usize];
    let mut out_words = vec![0u64; word_count];
    while let Some(instruction_index) = waiting_items.pop() {
        let Some(&code_instruction) = instruction_items.get(instruction_index) else {
            continue;
        };
        let start_offset = instruction_index * word_count;
        out_words
            .copy_from_slice(&set_variable_map.word_items[start_offset..start_offset + word_count]);
        let written_items = [
            find_written_slot(code_instruction),
            match code_instruction {
                CodeInstruction::StepInto { variable_slot, .. } => Some(variable_slot),
                CodeInstruction::UseClosure {
                    target_slot,
                    closure_step: ClosureStep::TakeValue { is_set: true, .. },
                }
                | CodeInstruction::MoveValue { target_slot, .. }
                | CodeInstruction::ReadGlobal { target_slot, .. }
                | CodeInstruction::ListArguments { target_slot, .. } => Some(target_slot),
                CodeInstruction::FillParameter { parameter_slot, .. }
                | CodeInstruction::KeepDefault { parameter_slot, .. }
                | CodeInstruction::CheckGiven {
                    parameter_index: parameter_slot,
                    ..
                } => Some(parameter_slot),
                // What isn't `unset` makes an array of a variable with no
                // value.
                CodeInstruction::WriteOffset { container_slot, .. } => Some(container_slot),
                CodeInstruction::ChangePath {
                    container_slot,
                    path_action,
                    ..
                } if path_action != PathAction::RemoveItem => Some(container_slot),
                _ => None,
            },
        ];
        for written_slot in written_items.into_iter().flatten() {
            if written_slot < variable_count {
                out_words[written_slot as usize / 64] |= 1 << (written_slot % 64);
            }
        }
        match code_instruction {
            CodeInstruction::UnsetSlot { variable_slot, .. } => {
                if let Some(out_word) = out_words.get_mut(variable_slot as usize / 64) {
                    *out_word &= !(1 << (variable_slot % 64));
                }
            }
            CodeInstruction::EvalCode { .. } | CodeInstruction::IncludePath { .. } => {
                out_words.fill(0)
            }
            CodeInstruction::UnsetByName { frame_index, .. } if frame_index != GLOBAL_FRAME => {
                out_words.fill(0);
            }
            CodeInstruction::IncludeFile { .. } if unset_scope.reaches_any_variable => {
                out_words.fill(0);
            }
            CodeInstruction::IncludeFile { .. } => {
                unset_scope.slot_items.clear_slots(&mut out_words);
            }
            _ => {}
        }
        let goes_on = !is_path_end(code_instruction);
        let next_items = [
            goes_on.then_some(instruction_index + 1),
            find_jump_target(code_instruction).map(|target_index| target_index as usize),
        ];
        for (next_number, next_index) in next_items.into_iter().enumerate() {
            let Some(next_index) = next_index else {
                continue;
            };
            if next_index > instruction_count {
                continue;
            }
            // One of the two ways, the variable has a value.
            let mut known_word = None;
            let present_slot = match code_instruction {
                CodeInstruction::JumpIfPresent {
                    checked_slot,
                    jump_when,
                    ..
                } => (jump_when == (next_number == 1)).then_some(checked_slot),
                CodeInstruction::StartDefault { parameter_slot, .. } => {
                    (next_number == 1).then_some(parameter_slot)
                }
                _ => None,
            };
            if let Some(checked_slot) =
                present_slot.filter(|&slot_index| slot_index < variable_count)
            {
                let word_index = checked_slot as usize / 64;
                known_word = Some((word_index, out_words[word_index]));
                out_words[word_index] |= 1 << (checked_slot % 64);
            }
            // Each turn of a `foreach` has its value and its key.
            let mut walked_words = None;
            if let CodeInstruction::WalkNext {
                value_slot,
                key_slot,
                ..
            } = code_instruction
                && next_number == 1
            {
                walked_words = Some(out_words.clone());
                for written_slot in [value_slot, key_slot] {
                    if written_slot < variable_count {
                        out_words[written_slot as usize / 64] |= 1 << (written_slot % 64);
                    }
                }
            }
            let next_offset = next_index * word_count;
            let next_words =
                &mut set_variable_map.word_items[next_offset..next_offset + word_count];
            if !reached_items[next_index] {
                reached_items[next_index] = true;
                next_words.copy_from_slice(&out_words);
                waiting_items.push(next_index);
            } else {
                let mut is_changed = false;
                for (next_word, &out_word) in next_words.iter_mut().zip(&out_words) {
                    let joined_word = *next_word & out_word;
                    is_changed |= joined_word != *next_word;
                    *next_word = joined_word;
                }
                if is_changed {
                    waiting_items.push(next_index);
                }
            }
            if let Some((word_index, out_word)) = known_word {
                out_words[word_index] = out_word;
            }
            if let Some(walked_words) = walked_words {
                out_words = walked_words;
            }
        }
    }
    // What a function can unset through `$GLOBALS` is never sure.
    if unset_scope.reaches_outside {
        set_variable_map.word_items.fill(0);
    }
    if word_count != 0 {
        for map_words in set_variable_map.word_items.chunks_exact_mut(word_count) {
            unset_scope.outside_slots.clear_slots(map_words);
        }
    }
    set_variable_map
}

/// Whether the instruction after this one never runs just after it.
fn is_path_end(code_instruction: CodeInstruction) -> bool {
    matches!(
        code_instruction,
        CodeInstruction::JumpTo { .. }
            | CodeInstruction::StopUnmatched { .. }
            | CodeInstruction::StopName { .. }
            | CodeInstruction::StopMissing { .. }
            | CodeInstruction::StopReturn { .. }
            | CodeInstruction::EnterBody { .. }
            | CodeInstruction::ReturnValue { .. }
            | CodeInstruction::ReturnFromFile { .. }
    )
}

/// `==`, `===`, `!=` or `!==`.
fn is_equality(comparison_operator: ComparisonOperator) -> bool {
    matches!(
        comparison_operator,
        ComparisonOperator::IsEqual
            | ComparisonOperator::IsIdentical
            | ComparisonOperator::NotEqual
            | ComparisonOperator::NotIdentical
    )
}

/// The jump just after a [`CodeInstruction::ReadOffset`] at `read_index`
/// whose character only that jump compares (`if ($text[0] === 'n')`): the
/// byte, whether an equal one jumps, and where. Two strings of one byte are
/// equal with `==` only when they are the same. `None` for any other
/// instruction and for a jump back, which looks at the time limit.
pub fn find_character_jump(
    instruction_items: &[CodeInstruction],
    read_index: usize,
    constant_items: &[ScriptConstant],
) -> Option<(u8, bool, u32)> {
    let (
        Some(CodeInstruction::ReadOffset {
            is_compared: true, ..
        }),
        Some(&CodeInstruction::JumpIfCompare {
            comparison_operator,
            jump_when,
            right_operand: ValueOperand::ConstantItem(constant_index),
            target_index,
            ..
        }),
    ) = (
        instruction_items.get(read_index),
        instruction_items.get(read_index + 1),
    )
    else {
        return None;
    };
    let Some(ScriptConstant::TextBytes(text_bytes)) = constant_items.get(constant_index as usize)
    else {
        return None;
    };
    let [text_byte] = text_bytes[..] else {
        return None;
    };
    let is_equal_operator = matches!(
        comparison_operator,
        ComparisonOperator::IsEqual | ComparisonOperator::IsIdentical
    );
    (target_index as usize > read_index).then_some((
        text_byte,
        is_equal_operator == jump_when,
        target_index,
    ))
}

/// Has a jump go to `target_index` instead.
pub(crate) fn change_jump_target(code_instruction: &mut CodeInstruction, target_index: u32) {
    match code_instruction {
        CodeInstruction::JumpTo {
            target_index: jump_target,
        }
        | CodeInstruction::JumpIfLess {
            target_index: jump_target,
            ..
        }
        | CodeInstruction::JumpIfCompare {
            target_index: jump_target,
            ..
        }
        | CodeInstruction::JumpIfPresent {
            target_index: jump_target,
            ..
        }
        | CodeInstruction::WalkNext {
            target_index: jump_target,
            ..
        }
        | CodeInstruction::WalkShared {
            target_index: jump_target,
            ..
        }
        | CodeInstruction::StartPlainWalk {
            target_index: jump_target,
            ..
        }
        | CodeInstruction::TurnPlainWalk {
            target_index: jump_target,
            ..
        }
        | CodeInstruction::StartDefault {
            target_index: jump_target,
            ..
        }
        | CodeInstruction::JumpUnlessDeclared {
            target_index: jump_target,
            ..
        }
        | CodeInstruction::JumpUnlessArray {
            target_index: jump_target,
            ..
        }
        | CodeInstruction::JumpIfValue {
            target_index: jump_target,
            ..
        } => *jump_target = target_index,
        #[cfg(not(nphp_runtime))]
        CodeInstruction::JumpUnlessClosure {
            target_index: jump_target,
            ..
        }
        | CodeInstruction::JumpIfShared {
            target_index: jump_target,
            ..
        } => *jump_target = target_index,
        _ => unreachable!("the instruction is not a jump"),
    }
}

/// The slots from `first_slot` on whose bits of `slot_bits` are set.
#[cfg(not(nphp_runtime))]
pub fn list_marked_slots(first_slot: u32, slot_bits: u64) -> impl Iterator<Item = u32> {
    (0..u64::BITS)
        .filter(move |slot_offset| slot_bits >> slot_offset & 1 != 0)
        .map(move |slot_offset| first_slot + slot_offset)
}

/// Where a jump goes; `None` for an instruction that isn't one.
#[inline]
pub fn find_jump_target(code_instruction: CodeInstruction) -> Option<u32> {
    match code_instruction {
        CodeInstruction::JumpTo { target_index }
        | CodeInstruction::JumpIfLess { target_index, .. }
        | CodeInstruction::JumpIfCompare { target_index, .. }
        | CodeInstruction::JumpIfPresent { target_index, .. }
        | CodeInstruction::WalkNext { target_index, .. }
        | CodeInstruction::WalkShared { target_index, .. }
        | CodeInstruction::StartPlainWalk { target_index, .. }
        | CodeInstruction::TurnPlainWalk { target_index, .. }
        | CodeInstruction::JumpUnlessDeclared { target_index, .. }
        | CodeInstruction::JumpUnlessArray { target_index, .. }
        | CodeInstruction::StartDefault { target_index, .. }
        | CodeInstruction::JumpIfValue { target_index, .. } => Some(target_index),
        #[cfg(not(nphp_runtime))]
        CodeInstruction::JumpUnlessClosure { target_index, .. }
        | CodeInstruction::JumpIfShared { target_index, .. } => Some(target_index),
        _ => None,
    }
}

/// Whether a value written in the script counts as true, when that is
/// known now: `None` for NAN, which PHP warns about where it runs.
fn test_constant(script_constant: &ScriptConstant) -> Option<bool> {
    let notice_list = NoticeList::default();
    let is_true = test_condition(view_constant(script_constant), &notice_list);
    (!notice_list.has_notices()).then_some(is_true)
}

/// A cast of a value written in the script, when it gives no warning.
fn cast_constant(cast_kind: CastKind, script_constant: &ScriptConstant) -> Option<ScriptConstant> {
    let notice_list = NoticeList::default();
    let constant_view = view_constant(script_constant);
    let cast_constant = match cast_value(cast_kind, constant_view, &notice_list) {
        Some(ValueView::IntegerNumber(integer_value)) => {
            ScriptConstant::IntegerNumber(integer_value)
        }
        Some(ValueView::FloatNumber(float_value)) => ScriptConstant::FloatNumber(float_value),
        Some(ValueView::BooleanValue(boolean_value)) => ScriptConstant::BooleanValue(boolean_value),
        _ if cast_kind == CastKind::ArrayItems => match script_constant {
            ScriptConstant::ArrayItems(_) => script_constant.clone(),
            _ => ScriptConstant::ArrayItems(cast_to_array(create_constant_item(script_constant)?)?),
        },
        _ => {
            let mut value_buffer = ValueBuffer::default();
            ScriptConstant::TextBytes(
                format_value(constant_view, &mut value_buffer, &notice_list).to_vec(),
            )
        }
    };
    (!notice_list.has_notices()).then_some(cast_constant)
}

/// A simple instruction that writes `target_slot` instead of its own
/// target.
pub(crate) fn change_target(
    code_instruction: CodeInstruction,
    target_slot: u32,
) -> Option<CodeInstruction> {
    let mut changed_instruction = code_instruction;
    match &mut changed_instruction {
        CodeInstruction::CopyValue {
            target_slot: own_target,
            ..
        }
        | CodeInstruction::CheckType {
            target_slot: own_target,
            ..
        }
        | CodeInstruction::UseClosure {
            target_slot: own_target,
            ..
        }
        | CodeInstruction::ArithmeticValue {
            target_slot: own_target,
            ..
        }
        | CodeInstruction::JoinValues {
            target_slot: own_target,
            ..
        }
        | CodeInstruction::JoinParts {
            target_slot: own_target,
            ..
        }
        | CodeInstruction::CallExtension {
            target_slot: own_target,
            ..
        }
        | CodeInstruction::CallArray {
            target_slot: own_target,
            ..
        }
        | CodeInstruction::CallExtensionSlots {
            target_slot: own_target,
            ..
        }
        | CodeInstruction::ReadOffset {
            target_slot: own_target,
            ..
        }
        | CodeInstruction::CountItems {
            target_slot: own_target,
            ..
        }
        | CodeInstruction::UsePointer {
            target_slot: own_target,
            ..
        }
        | CodeInstruction::CompareValues {
            target_slot: own_target,
            ..
        }
        | CodeInstruction::NotValue {
            target_slot: own_target,
            ..
        }
        | CodeInstruction::CastValue {
            target_slot: own_target,
            ..
        }
        | CodeInstruction::RandomInto {
            target_slot: own_target,
            ..
        }
        | CodeInstruction::ReadConstant {
            target_slot: own_target,
            ..
        }
        | CodeInstruction::LoadPlacePath {
            target_slot: own_target,
            ..
        } => *own_target = target_slot,
        _ => return None,
    }
    Some(changed_instruction)
}

/// How the instructions of a function's body are copied for one call.
struct CopiedCall {
    /// The function's slot `n` is the caller's `slot_offset + n`.
    slot_offset: u32,
    argument_count: u32,
    /// Where the value of each parameter is, for an instruction that reads
    /// it: a value the call passes may be read where it is.
    parameter_operands: Vec<ValueOperand>,
    /// The same, with whole numbers as constant items.
    stored_operands: Vec<ValueOperand>,
    /// The parameters `&$name` with the slots of the variables given.
    shared_slots: Vec<(u32, u32)>,
}

impl CopiedCall {
    /// Where the body's slot is that an instruction writes.
    fn move_slot(&self, slot_index: u32) -> u32 {
        self.shared_slots
            .iter()
            .find(|(parameter_slot, _)| *parameter_slot == slot_index)
            .map_or(slot_index + self.slot_offset, |(_, given_slot)| *given_slot)
    }

    fn move_operand(&self, value_operand: ValueOperand) -> ValueOperand {
        self.move_from(value_operand, &self.parameter_operands)
    }

    fn move_stored(&self, stored_operand: StoredOperand) -> StoredOperand {
        match self.move_from(stored_operand.find_operand(), &self.stored_operands) {
            ValueOperand::SlotValue(slot_index) => StoredOperand::SlotValue(slot_index),
            ValueOperand::ConstantItem(constant_index) => {
                StoredOperand::ConstantItem(constant_index)
            }
            ValueOperand::ConstantValue(_) => stored_operand,
        }
    }

    fn move_part(&self, part_operand: PartOperand) -> PartOperand {
        part_operand
            .find_operand()
            .and_then(|value_operand| {
                PartOperand::create_part(self.move_from(value_operand, &self.stored_operands))
            })
            .unwrap_or(part_operand)
    }

    fn move_from(
        &self,
        value_operand: ValueOperand,
        parameter_operands: &[ValueOperand],
    ) -> ValueOperand {
        match value_operand {
            ValueOperand::SlotValue(slot_index) => parameter_operands
                .get(slot_index as usize)
                .copied()
                .unwrap_or(ValueOperand::SlotValue(slot_index + self.slot_offset)),
            other_operand => other_operand,
        }
    }
}

/// An instruction of a copied body, with its slots moved
/// ([`CopiedCall`]); `func_num_args()` is a number known here.
fn move_slots(code_instruction: CodeInstruction, copied_call: &CopiedCall) -> CodeInstruction {
    let move_operand = |value_operand| copied_call.move_operand(value_operand);
    let move_stored = |stored_operand| copied_call.move_stored(stored_operand);
    // A whole number given to the call is a constant of the program here.
    let move_named =
        |value_operand| copied_call.move_from(value_operand, &copied_call.stored_operands);
    match code_instruction {
        CodeInstruction::JumpIfPresent {
            checked_slot,
            jump_when,
            target_index,
        } => CodeInstruction::JumpIfPresent {
            checked_slot: copied_call.move_slot(checked_slot),
            jump_when,
            target_index,
        },
        CodeInstruction::EchoValue { echo_operand } => CodeInstruction::EchoValue {
            echo_operand: move_operand(echo_operand),
        },
        CodeInstruction::CopyValue {
            target_slot,
            source_operand,
        } => CodeInstruction::CopyValue {
            target_slot: copied_call.move_slot(target_slot),
            source_operand: move_operand(source_operand),
        },
        CodeInstruction::CheckType {
            target_slot,
            source_operand,
            type_set,
            strict_rule,
            is_moved,
            function_index,
            parameter_index,
        } => CodeInstruction::CheckType {
            target_slot: copied_call.move_slot(target_slot),
            source_operand: move_operand(source_operand),
            type_set,
            strict_rule,
            is_moved,
            function_index,
            parameter_index,
        },
        CodeInstruction::NotValue {
            target_slot,
            source_operand,
        } => CodeInstruction::NotValue {
            target_slot: copied_call.move_slot(target_slot),
            source_operand: move_operand(source_operand),
        },
        CodeInstruction::CastValue {
            cast_kind,
            target_slot,
            source_operand,
        } => CodeInstruction::CastValue {
            cast_kind,
            target_slot: copied_call.move_slot(target_slot),
            source_operand: move_operand(source_operand),
        },
        CodeInstruction::ArithmeticValue {
            arithmetic_operator,
            target_slot,
            left_operand,
            right_operand,
        } => CodeInstruction::ArithmeticValue {
            arithmetic_operator,
            target_slot: copied_call.move_slot(target_slot),
            left_operand: move_operand(left_operand),
            right_operand: move_operand(right_operand),
        },
        CodeInstruction::JoinValues {
            target_slot,
            left_operand,
            right_operand,
        } => CodeInstruction::JoinValues {
            target_slot: copied_call.move_slot(target_slot),
            left_operand: move_operand(left_operand),
            right_operand: move_operand(right_operand),
        },
        CodeInstruction::JoinParts {
            target_slot,
            part_items,
        } => CodeInstruction::JoinParts {
            target_slot: copied_call.move_slot(target_slot),
            part_items: part_items.map(|part_operand| copied_call.move_part(part_operand)),
        },
        CodeInstruction::CallExtension {
            target_slot,
            function_index,
            argument_count,
            call_bits,
            argument_items,
        } => CodeInstruction::CallExtension {
            target_slot: copied_call.move_slot(target_slot),
            function_index,
            argument_count,
            call_bits,
            argument_items: argument_items
                .map(|argument_operand| copied_call.move_part(argument_operand)),
        },
        CodeInstruction::CallArray {
            target_slot,
            function_place,
            argument_count,
            call_bits,
            argument_items,
        } => CodeInstruction::CallArray {
            target_slot: copied_call.move_slot(target_slot),
            function_place,
            argument_count,
            call_bits,
            argument_items: argument_items
                .map(|argument_operand| copied_call.move_part(argument_operand)),
        },
        CodeInstruction::CallExtensionSlots {
            target_slot,
            function_index,
            is_strict,
            argument_slot,
            argument_count,
        } => CodeInstruction::CallExtensionSlots {
            target_slot: copied_call.move_slot(target_slot),
            function_index,
            is_strict,
            argument_slot: copied_call.move_slot(argument_slot),
            argument_count,
        },
        CodeInstruction::ReadOffset {
            target_slot,
            container_operand,
            key_operand,
            read_kind,
            is_compared,
        } => CodeInstruction::ReadOffset {
            target_slot: copied_call.move_slot(target_slot),
            container_operand: move_operand(container_operand),
            key_operand: move_operand(key_operand),
            read_kind,
            is_compared,
        },
        CodeInstruction::ReadPath {
            target_slot,
            container_operand,
            read_kind,
            key_count,
        } => CodeInstruction::ReadPath {
            target_slot: copied_call.move_slot(target_slot),
            container_operand: move_operand(container_operand),
            read_kind,
            key_count,
        },
        CodeInstruction::PathKey { key_operand } => CodeInstruction::PathKey {
            key_operand: key_operand.map(move_operand),
        },
        CodeInstruction::UsePointer {
            target_slot,
            source_operand,
            pointer_use,
            is_moved,
        } => CodeInstruction::UsePointer {
            target_slot: copied_call.move_slot(target_slot),
            source_operand: move_operand(source_operand),
            pointer_use,
            is_moved,
        },
        CodeInstruction::CountItems {
            target_slot,
            source_operand,
            is_size_name,
            is_moved,
        } => CodeInstruction::CountItems {
            target_slot: copied_call.move_slot(target_slot),
            source_operand: move_operand(source_operand),
            is_size_name,
            is_moved,
        },
        CodeInstruction::CompareValues {
            comparison_operator,
            target_slot,
            left_operand,
            right_operand,
        } => CodeInstruction::CompareValues {
            comparison_operator,
            target_slot: copied_call.move_slot(target_slot),
            left_operand: move_operand(left_operand),
            right_operand: move_operand(right_operand),
        },
        CodeInstruction::RandomInto {
            target_slot,
            minimum_operand,
            maximum_operand,
        } => CodeInstruction::RandomInto {
            target_slot: copied_call.move_slot(target_slot),
            minimum_operand: move_operand(minimum_operand),
            maximum_operand: move_operand(maximum_operand),
        },
        CodeInstruction::StepSlot {
            variable_slot,
            step_direction,
        } => CodeInstruction::StepSlot {
            variable_slot: copied_call.move_slot(variable_slot),
            step_direction,
        },
        CodeInstruction::StepInto {
            target_slot,
            variable_slot,
            step_direction,
        } => CodeInstruction::StepInto {
            target_slot: copied_call.move_slot(target_slot),
            variable_slot: copied_call.move_slot(variable_slot),
            step_direction,
        },
        CodeInstruction::ReturnValue { return_operand } => CodeInstruction::ReturnValue {
            return_operand: move_operand(return_operand),
        },
        // The name is a value written in the script, and every copy of
        // the read shares its cache.
        CodeInstruction::ReadConstant {
            target_slot,
            name_operand,
            cache_index,
        } => CodeInstruction::ReadConstant {
            target_slot: copied_call.move_slot(target_slot),
            name_operand,
            cache_index,
        },
        CodeInstruction::LoadPlacePath {
            target_slot,
            place_index,
        } => CodeInstruction::LoadPlacePath {
            target_slot: copied_call.move_slot(target_slot),
            place_index,
        },
        CodeInstruction::JumpIfCompare {
            comparison_operator,
            jump_when,
            left_operand,
            right_operand,
            target_index,
        } => CodeInstruction::JumpIfCompare {
            comparison_operator,
            jump_when,
            left_operand: move_operand(left_operand),
            right_operand: move_operand(right_operand),
            target_index,
        },
        CodeInstruction::JumpIfLess {
            left_operand,
            right_operand,
            target_index,
        } => CodeInstruction::JumpIfLess {
            left_operand: move_operand(left_operand),
            right_operand: move_operand(right_operand),
            target_index,
        },
        CodeInstruction::JumpIfValue {
            condition_operand,
            jump_when,
            target_index,
        } => CodeInstruction::JumpIfValue {
            condition_operand: move_operand(condition_operand),
            jump_when,
            target_index,
        },
        CodeInstruction::CountArguments { target_slot, .. } => CodeInstruction::CopyValue {
            target_slot: copied_call.move_slot(target_slot),
            source_operand: ValueOperand::ConstantValue(i64::from(copied_call.argument_count)),
        },
        CodeInstruction::WriteOffset {
            result_slot,
            container_slot,
            key_operand,
            stored_operand,
            is_moved,
        } => CodeInstruction::WriteOffset {
            // The value of `$list[key] = value`, used, is in a slot of
            // the body's own.
            result_slot: if result_slot == NO_RESULT_SLOT {
                NO_RESULT_SLOT
            } else {
                copied_call.move_slot(result_slot)
            },
            container_slot: copied_call.move_slot(container_slot),
            key_operand: move_operand(key_operand),
            stored_operand: move_stored(stored_operand),
            is_moved,
        },
        CodeInstruction::ChangePath {
            result_slot,
            container_slot,
            stored_operand,
            path_action,
            key_count,
            is_moved,
        } => CodeInstruction::ChangePath {
            result_slot,
            container_slot: copied_call.move_slot(container_slot),
            stored_operand: move_stored(stored_operand),
            path_action,
            key_count,
            is_moved,
        },
        CodeInstruction::SetPlace {
            target_slot,
            source_operand,
            place_index,
            is_moved,
        } => CodeInstruction::SetPlace {
            target_slot: copied_call.move_slot(target_slot),
            source_operand: move_operand(source_operand),
            place_index,
            is_moved,
        },
        CodeInstruction::MoveValue {
            target_slot,
            source_slot,
        } => CodeInstruction::MoveValue {
            target_slot: copied_call.move_slot(target_slot),
            source_slot: copied_call.move_slot(source_slot),
        },
        CodeInstruction::ReadGlobal {
            target_slot,
            global_slot,
            is_quiet,
            is_taken,
        } => CodeInstruction::ReadGlobal {
            target_slot: copied_call.move_slot(target_slot),
            global_slot,
            is_quiet,
            is_taken,
        },
        CodeInstruction::WriteGlobal {
            global_slot,
            source_operand,
        } => CodeInstruction::WriteGlobal {
            global_slot,
            source_operand: move_named(source_operand),
        },
        CodeInstruction::FillGlobal { .. } => code_instruction,
        CodeInstruction::ReadShared {
            target_slot,
            variable_slot,
            frame_index,
            is_quiet,
            is_taken,
        } => CodeInstruction::ReadShared {
            target_slot: copied_call.move_slot(target_slot),
            variable_slot: copied_call.move_slot(variable_slot),
            frame_index,
            is_quiet,
            is_taken,
        },
        CodeInstruction::WriteShared {
            variable_slot,
            source_operand,
        } => CodeInstruction::WriteShared {
            variable_slot: copied_call.move_slot(variable_slot),
            source_operand: move_named(source_operand),
        },
        CodeInstruction::UseClosure {
            target_slot,
            closure_step,
        } => move_closure_step(target_slot, closure_step, copied_call),
        CodeInstruction::FindFunction {
            target_slot,
            name_operand,
            find_kind,
        } => CodeInstruction::FindFunction {
            target_slot: copied_call.move_slot(target_slot),
            name_operand: move_named(name_operand),
            find_kind,
        },
        CodeInstruction::CallFound {
            target_slot,
            callee_slot,
            argument_slot,
            argument_count,
        } => CodeInstruction::CallFound {
            target_slot: copied_call.move_slot(target_slot),
            callee_slot: copied_call.move_slot(callee_slot),
            argument_slot: copied_call.move_slot(argument_slot),
            argument_count,
        },
        #[cfg(not(nphp_runtime))]
        CodeInstruction::JumpUnlessClosure {
            checked_slot,
            function_index,
            is_named,
            target_index,
        } => match move_named(ValueOperand::SlotValue(checked_slot)) {
            ValueOperand::SlotValue(checked_slot) => CodeInstruction::JumpUnlessClosure {
                checked_slot,
                function_index,
                is_named,
                target_index,
            },
            // A value written in the script is no closure.
            _ => CodeInstruction::JumpTo { target_index },
        },
        CodeInstruction::ShareSlot { .. }
        | CodeInstruction::ShareGlobal { .. }
        | CodeInstruction::LinkByName { .. }
        | CodeInstruction::ShareSpread { .. }
        | CodeInstruction::AskParameter { .. }
        | CodeInstruction::BindResult { .. }
        | CodeInstruction::StartSharedWalk { .. }
        | CodeInstruction::WalkShared { .. }
        | CodeInstruction::StartPlainWalk { .. }
        | CodeInstruction::TurnPlainWalk { .. }
        | CodeInstruction::EndSharedWalk { .. } => {
            unreachable!("a body with a variable used with `&` is not copied")
        }
        CodeInstruction::ReadByName {
            target_slot,
            name_operand,
            frame_index,
            is_quiet,
            is_taken,
        } => CodeInstruction::ReadByName {
            target_slot: copied_call.move_slot(target_slot),
            name_operand: move_named(name_operand),
            frame_index,
            is_quiet,
            is_taken,
        },
        CodeInstruction::WriteByName {
            name_operand,
            source_operand,
            frame_index,
        } => CodeInstruction::WriteByName {
            name_operand: move_named(name_operand),
            source_operand: move_named(source_operand),
            frame_index,
        },
        CodeInstruction::UnsetSlot {
            variable_slot,
            keeps_room,
        } => CodeInstruction::UnsetSlot {
            variable_slot: copied_call.move_slot(variable_slot),
            keeps_room,
        },
        other_instruction => other_instruction,
    }
}

/// [`move_slots`] of a step of a closure.
fn move_closure_step(
    target_slot: u32,
    closure_step: ClosureStep,
    copied_call: &CopiedCall,
) -> CodeInstruction {
    let target_slot = copied_call.move_slot(target_slot);
    let closure_step = match closure_step {
        ClosureStep::CreateClosure {
            function_index,
            first_slot,
            value_count,
            is_arriving,
        } => ClosureStep::CreateClosure {
            function_index,
            first_slot: copied_call.move_slot(first_slot),
            value_count,
            is_arriving,
        },
        #[cfg(not(nphp_runtime))]
        ClosureStep::NameFunction { .. } => closure_step,
        ClosureStep::GiveFunction { callee_slot } => ClosureStep::GiveFunction {
            callee_slot: copied_call.move_slot(callee_slot),
        },
        ClosureStep::CopyIfSet { source_slot } => {
            match copied_call.move_from(
                ValueOperand::SlotValue(source_slot),
                &copied_call.stored_operands,
            ) {
                ValueOperand::SlotValue(source_slot) => ClosureStep::CopyIfSet { source_slot },
                constant_operand => {
                    return CodeInstruction::CopyValue {
                        target_slot,
                        source_operand: constant_operand,
                    };
                }
            }
        }
        ClosureStep::ReadNumber { callee_slot } => ClosureStep::ReadNumber {
            callee_slot: copied_call.move_slot(callee_slot),
        },
        #[cfg(not(nphp_runtime))]
        ClosureStep::CopyTaken {
            closure_slot,
            value_index,
        } => {
            match copied_call.move_from(
                ValueOperand::SlotValue(closure_slot),
                &copied_call.stored_operands,
            ) {
                ValueOperand::SlotValue(closure_slot) => ClosureStep::CopyTaken {
                    closure_slot,
                    value_index,
                },
                // Behind a jump that always goes past it.
                constant_operand => {
                    return CodeInstruction::CopyValue {
                        target_slot,
                        source_operand: constant_operand,
                    };
                }
            }
        }
        ClosureStep::WrapValue | ClosureStep::TakeValue { .. } => closure_step,
    };
    CodeInstruction::UseClosure {
        target_slot,
        closure_step,
    }
}

/// The step that writes what a copied body gives, as a move when that is
/// a value its closure holds: the body's own variable, which nothing reads
/// after the `return`.
#[cfg_attr(nphp_runtime, allow(unused_variables))]
fn move_taken_value(
    given_instruction: CodeInstruction,
    inline_body: &InlineBody,
    copied_call: &CopiedCall,
) -> CodeInstruction {
    #[cfg(not(nphp_runtime))]
    if let CodeInstruction::CopyValue {
        target_slot,
        source_operand: ValueOperand::SlotValue(source_slot),
    } = given_instruction
        && inline_body.taken_items.iter().any(|taken_value| {
            !taken_value.is_reference
                && taken_value.variable_slot + copied_call.slot_offset == source_slot
        })
    {
        return CodeInstruction::MoveValue {
            target_slot,
            source_slot,
        };
    }
    given_instruction
}

/// An instruction of a copied body with its place.
pub(crate) type CopiedStep = (CodeInstruction, InstructionPlace);

/// A step that reads its operands and writes one slot, nothing more: the
/// ones [`change_read_slot`] knows every operand of.
pub(crate) fn is_plain_step(code_instruction: CodeInstruction) -> bool {
    matches!(
        code_instruction,
        CodeInstruction::CopyValue { .. }
            | CodeInstruction::ArithmeticValue { .. }
            | CodeInstruction::JoinValues { .. }
            | CodeInstruction::CompareValues { .. }
            | CodeInstruction::NotValue { .. }
            | CodeInstruction::CastValue { .. }
            | CodeInstruction::ReadOffset { .. }
            | CodeInstruction::RandomInto { .. }
            | CodeInstruction::CountItems {
                is_moved: false,
                ..
            }
    )
}

/// A plain step ([`is_plain_step`]) that reads `new_slot` where it read
/// `old_slot`.
pub(crate) fn change_read_slot(
    code_instruction: CodeInstruction,
    old_slot: u32,
    new_slot: u32,
) -> CodeInstruction {
    let change_operand = |value_operand: &mut ValueOperand| {
        if *value_operand == ValueOperand::SlotValue(old_slot) {
            *value_operand = ValueOperand::SlotValue(new_slot);
        }
    };
    let mut changed_instruction = code_instruction;
    match &mut changed_instruction {
        CodeInstruction::CopyValue { source_operand, .. }
        | CodeInstruction::NotValue { source_operand, .. }
        | CodeInstruction::CastValue { source_operand, .. }
        | CodeInstruction::CountItems { source_operand, .. } => change_operand(source_operand),
        CodeInstruction::ArithmeticValue {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::JoinValues {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::CompareValues {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::RandomInto {
            minimum_operand: left_operand,
            maximum_operand: right_operand,
            ..
        }
        | CodeInstruction::ReadOffset {
            container_operand: left_operand,
            key_operand: right_operand,
            ..
        } => {
            change_operand(left_operand);
            change_operand(right_operand);
        }
        _ => {}
    }
    changed_instruction
}

/// The steps of a copied body on `$GLOBALS['name']`, where the copy runs
/// in the script's own scope: the variable is the frame's own there, so
/// each is the step the script itself would have. A write is a copy to
/// the variable; `$GLOBALS['name'] += <value>` changes it where it is;
/// `$GLOBALS['name'][<key>] = <value>` writes the element of its array
/// with nothing taken out and given back; and a value read from it once
/// is read from the variable, with no copy first. The last two need the
/// variable to have a value for sure (`is_surely_set`), as a read of one
/// with none warns of a global variable. `temporary_start` is the first
/// of the body's temporary values.
fn join_global_steps(
    copied_items: &[CopiedStep],
    temporary_start: u32,
    is_surely_set: impl Fn(u32) -> bool,
) -> Vec<CopiedStep> {
    let mut joined_items: Vec<CopiedStep> = Vec::with_capacity(copied_items.len());
    // The ends of temporary values that a joined step needs no more.
    let mut dropped_items = vec![false; copied_items.len()];
    let mut changed_items: Vec<Option<CodeInstruction>> = vec![None; copied_items.len()];
    let find_step = |step_index: usize| {
        copied_items
            .get(step_index)
            .map(|copied_step| copied_step.0)
    };
    let is_end_of = |step_index: usize, ended_slot: u32| {
        matches!(
            find_step(step_index),
            Some(CodeInstruction::UnsetSlot { variable_slot, .. }) if variable_slot == ended_slot
        )
    };
    let mut step_index = 0;
    while step_index < copied_items.len() {
        let (code_instruction, instruction_place) = copied_items[step_index];
        if dropped_items[step_index] {
            step_index += 1;
            continue;
        }
        if let Some(changed_instruction) = changed_items[step_index] {
            joined_items.push((changed_instruction, instruction_place));
            step_index += 1;
            continue;
        }
        match code_instruction {
            CodeInstruction::FillGlobal { global_slot } if is_surely_set(global_slot) => {
                step_index += 1;
                continue;
            }
            CodeInstruction::WriteGlobal {
                global_slot,
                source_operand,
            } => {
                joined_items.push((
                    CodeInstruction::CopyValue {
                        target_slot: global_slot,
                        source_operand,
                    },
                    instruction_place,
                ));
                step_index += 1;
                continue;
            }
            CodeInstruction::ReadGlobal {
                target_slot: read_slot,
                global_slot,
                is_quiet,
                is_taken,
            } if read_slot >= temporary_start => {
                let is_written_back = find_step(step_index + 2)
                    == Some(CodeInstruction::WriteGlobal {
                        global_slot,
                        source_operand: ValueOperand::SlotValue(read_slot),
                    })
                    && is_end_of(step_index + 3, read_slot);
                // `$GLOBALS['name'][<key>] = <value>`.
                if let Some(CodeInstruction::WriteOffset {
                    result_slot,
                    container_slot,
                    key_operand,
                    stored_operand,
                    is_moved,
                }) = find_step(step_index + 1)
                    && is_taken
                    && (is_quiet || is_surely_set(global_slot))
                    && is_written_back
                    && container_slot == read_slot
                    && result_slot != read_slot
                    && key_operand != ValueOperand::SlotValue(read_slot)
                    && stored_operand.find_operand() != ValueOperand::SlotValue(read_slot)
                {
                    // A variable copied only to be stored is stored from
                    // where it is.
                    let (mut stored_operand, mut is_moved) = (stored_operand, is_moved);
                    if is_moved
                        && let StoredOperand::SlotValue(stored_slot) = stored_operand
                        && stored_slot >= temporary_start
                        && key_operand != ValueOperand::SlotValue(stored_slot)
                        && let Some(&(
                            CodeInstruction::CopyValue {
                                target_slot: copy_slot,
                                source_operand: ValueOperand::SlotValue(source_slot),
                            },
                            _,
                        )) = joined_items.last()
                        && copy_slot == stored_slot
                    {
                        joined_items.pop();
                        stored_operand = StoredOperand::SlotValue(source_slot);
                        is_moved = false;
                    }
                    joined_items.push((
                        CodeInstruction::WriteOffset {
                            result_slot,
                            container_slot: global_slot,
                            key_operand,
                            stored_operand,
                            is_moved,
                        },
                        copied_items[step_index + 1].1,
                    ));
                    step_index += 4;
                    while is_end_of(step_index, read_slot) {
                        step_index += 1;
                    }
                    continue;
                }
                if !is_taken && is_surely_set(global_slot) {
                    // `$GLOBALS['name'] += <value>`, or `.=`.
                    let changed_step = match find_step(step_index + 1) {
                        Some(CodeInstruction::ArithmeticValue {
                            arithmetic_operator,
                            target_slot,
                            left_operand,
                            right_operand,
                        }) if target_slot == read_slot
                            && left_operand == ValueOperand::SlotValue(read_slot)
                            && right_operand != ValueOperand::SlotValue(read_slot) =>
                        {
                            Some(CodeInstruction::ArithmeticValue {
                                arithmetic_operator,
                                target_slot: global_slot,
                                left_operand: ValueOperand::SlotValue(global_slot),
                                right_operand,
                            })
                        }
                        Some(CodeInstruction::JoinValues {
                            target_slot,
                            left_operand,
                            right_operand,
                        }) if target_slot == read_slot
                            && left_operand == ValueOperand::SlotValue(read_slot)
                            && right_operand != ValueOperand::SlotValue(read_slot) =>
                        {
                            Some(CodeInstruction::JoinValues {
                                target_slot: global_slot,
                                left_operand: ValueOperand::SlotValue(global_slot),
                                right_operand,
                            })
                        }
                        _ => None,
                    };
                    if let Some(changed_step) = changed_step
                        && is_written_back
                    {
                        joined_items.push((changed_step, copied_items[step_index + 1].1));
                        step_index += 4;
                        continue;
                    }
                    // A value read once: plain steps up to the one that
                    // reads it, and up to its end.
                    let mut reader_index = None;
                    let mut end_index = None;
                    for (later_index, &(later_instruction, _)) in
                        copied_items.iter().enumerate().skip(step_index + 1)
                    {
                        if is_end_of(later_index, read_slot) {
                            end_index = Some(later_index);
                            break;
                        }
                        let is_reading =
                            list_read_slots(later_instruction).contains(&Some(read_slot));
                        if !is_plain_step(later_instruction)
                            || find_written_slot(later_instruction) == Some(read_slot)
                            || (is_reading && reader_index.is_some())
                        {
                            break;
                        }
                        if is_reading {
                            reader_index = Some(later_index);
                        }
                    }
                    if let (Some(reader_index), Some(end_index)) = (reader_index, end_index) {
                        changed_items[reader_index] = Some(change_read_slot(
                            copied_items[reader_index].0,
                            read_slot,
                            global_slot,
                        ));
                        dropped_items[end_index] = true;
                        step_index += 1;
                        continue;
                    }
                }
            }
            _ => {}
        }
        joined_items.push((code_instruction, instruction_place));
        step_index += 1;
    }
    joined_items
}

/// Whether it is a step on a variable of the script's own scope that the
/// script names.
fn is_global_step(code_instruction: CodeInstruction) -> bool {
    matches!(
        code_instruction,
        CodeInstruction::ReadGlobal { .. }
            | CodeInstruction::WriteGlobal { .. }
            | CodeInstruction::FillGlobal { .. }
    )
}

/// Whether the last of a call's values is `...<value>`, as it is when any
/// is.
fn has_spread(argument_items: &[ScriptExpression]) -> bool {
    argument_items
        .iter()
        .any(|argument_value| matches!(argument_value, ScriptExpression::SpreadValue { .. }))
}

/// Whether it is a variable used with `&`, alone.
fn is_shared_read(script_expression: &ScriptExpression) -> bool {
    matches!(script_expression, ScriptExpression::VariableByName { name_value, .. }
        if matches!(**name_value, ScriptExpression::SharedName { .. }))
}

/// Whether it is a variable alone, used with `&` or not, or one that
/// `global` or `static` links: PHP reads it in the step that uses it.
fn is_variable_alone(script_expression: &ScriptExpression) -> bool {
    match script_expression {
        ScriptExpression::VariableRead { .. } => true,
        ScriptExpression::VariableByName { name_value, .. } => matches!(
            **name_value,
            ScriptExpression::SharedName { .. } | ScriptExpression::LinkedName { .. }
        ),
        _ => false,
    }
}

/// The slot of a variable read, used with `&` or not.
fn find_taken_slot(taken_variable: &ScriptExpression) -> Option<u32> {
    match taken_variable {
        ScriptExpression::VariableRead { variable_slot, .. } => Some(*variable_slot as u32),
        ScriptExpression::VariableByName { name_value, .. } => match **name_value {
            ScriptExpression::SharedName { variable_slot, .. } => Some(variable_slot as u32),
            _ => None,
        },
        _ => None,
    }
}

/// The slot of a variable used with `&`.
fn find_shared_slot(shared_target: &AssignTarget) -> Option<u32> {
    match shared_target {
        AssignTarget::NamedVariable { name_value, .. } => match **name_value {
            ScriptExpression::SharedName { variable_slot, .. } => Some(variable_slot as u32),
            _ => None,
        },
        _ => None,
    }
}

/// Whether what takes an array apart may change the variable in
/// `source_slot` before it is done.
fn is_pattern_changing(pattern_items: &[Option<PatternElement>], source_slot: u32) -> bool {
    pattern_items.iter().flatten().any(|pattern_element| {
        pattern_element
            .key_value
            .as_ref()
            .is_some_and(is_changing_variables)
            || is_target_changing(&pattern_element.element_target, source_slot)
    })
}

/// [`is_pattern_changing`] of one target.
fn is_target_changing(element_target: &AssignTarget, source_slot: u32) -> bool {
    match element_target {
        AssignTarget::VariableSlot(variable_slot) => *variable_slot as u32 == source_slot,
        // It may name any variable, or be it.
        AssignTarget::NamedVariable { .. } | AssignTarget::SharedTarget(_) => true,
        AssignTarget::TextOffset {
            base_target,
            key_items,
            ..
        } => {
            is_target_changing(base_target, source_slot)
                || key_items.iter().flatten().any(is_changing_variables)
        }
        AssignTarget::ElementList { pattern_items } => {
            is_pattern_changing(pattern_items, source_slot)
        }
    }
}

/// Whether the elements of an array written in the script can go to the
/// targets of a list with no array made: neither has keys, the array has
/// no `...`, and each target has an element.
fn is_passing_elements(
    pattern_items: &[Option<PatternElement>],
    element_items: &[ArrayElement],
) -> bool {
    pattern_items.len() <= element_items.len()
        && !element_items.iter().any(|array_element| {
            array_element.is_spread
                || array_element.key_value.is_some()
                || array_element.element_value.is_shared_element()
        })
        && !pattern_items
            .iter()
            .flatten()
            .any(|pattern_element| pattern_element.key_value.is_some())
}

/// The targets of a list with lists inside it and the values of the
/// array written for it, as one list of each: a list inside goes with the
/// array written in its place, when its elements can go to its targets.
/// Whether any did.
fn flatten_pattern(
    pattern_items: &[Option<PatternElement>],
    element_items: &[ArrayElement],
    (flat_pattern, flat_elements): (&mut Vec<Option<PatternElement>>, &mut Vec<ArrayElement>),
) -> bool {
    let mut is_flattened = false;
    for (element_index, array_element) in element_items.iter().enumerate() {
        let pattern_element = pattern_items.get(element_index).and_then(Option::as_ref);
        if let Some(PatternElement {
            element_target:
                AssignTarget::ElementList {
                    pattern_items: inner_pattern,
                },
            ..
        }) = pattern_element
            && let ScriptExpression::ArrayLiteral {
                element_items: inner_elements,
                ..
            } = &array_element.element_value
            && is_passing_elements(inner_pattern, inner_elements)
        {
            flatten_pattern(inner_pattern, inner_elements, (flat_pattern, flat_elements));
            is_flattened = true;
            continue;
        }
        flat_pattern.push(pattern_element.cloned());
        flat_elements.push(array_element.clone());
    }
    is_flattened
}

/// Whether the value has to be worked out: a variable before it that is
/// used with `&` is read after, as what works it out may change that
/// variable, or warn.
fn has_own_steps(script_expression: &ScriptExpression) -> bool {
    !matches!(
        script_expression,
        ScriptExpression::ConstantValue(_) | ScriptExpression::VariableRead { .. }
    ) && !is_shared_read(script_expression)
}

/// Whether a side is a variable used with `&`, compared with what may be an
/// array or `null`, so that it may well be an array.
fn may_compare_array(left_value: &ScriptExpression, right_value: &ScriptExpression) -> bool {
    [(left_value, right_value), (right_value, left_value)]
        .into_iter()
        .any(|(side_value, other_value)| {
            is_shared_read(side_value)
                && matches!(
                    other_value,
                    ScriptExpression::ArrayLiteral { .. }
                        | ScriptExpression::ConstantValue(
                            ScriptConstant::NullValue | ScriptConstant::ArrayItems(_)
                        )
                        | ScriptExpression::VariableRead { .. }
                        | ScriptExpression::VariableByName { .. }
                )
        })
}

/// The slot of the value that an arithmetic step adds to a variable's:
/// [`NO_RESULT_SLOT`] for a step that takes no array there, and `None` for
/// one that is no arithmetic, or adds an array the script writes.
pub fn find_added_slot(change_step: CodeInstruction) -> Option<u32> {
    match change_step {
        CodeInstruction::ArithmeticValue {
            arithmetic_operator: ArithmeticOperator::AddOperator,
            right_operand,
            ..
        } => match right_operand {
            ValueOperand::SlotValue(added_slot) => Some(added_slot),
            ValueOperand::ConstantValue(_) => Some(NO_RESULT_SLOT),
            ValueOperand::ConstantItem(_) => None,
        },
        CodeInstruction::ArithmeticValue { .. } => Some(NO_RESULT_SLOT),
        _ => None,
    }
}

/// Whether the value may be an array or a string, but for the array `+`
/// makes of two.
fn may_hold_block(script_expression: &ScriptExpression) -> bool {
    script_expression.find_fixed_kind().is_none()
        && !matches!(
            script_expression,
            ScriptExpression::ArithmeticValue { .. }
                | ScriptExpression::CompareValues { .. }
                | ScriptExpression::RandomNumber { .. }
        )
}

/// Whether working out `script_expression` may change a variable: an
/// assignment, `++` or `--`, an `include` or `eval`, whose code shares
/// the variables, and, to be safe, anything else that is not a value
/// worked out from values and variables.
fn is_changing_variables(script_expression: &ScriptExpression) -> bool {
    match script_expression {
        ScriptExpression::ConstantValue(_)
        | ScriptExpression::VariableRead { .. }
        | ScriptExpression::PlacePath { .. } => false,
        ScriptExpression::ArithmeticValue {
            left_value,
            right_value,
            ..
        }
        | ScriptExpression::JoinValues {
            left_value,
            right_value,
            ..
        }
        | ScriptExpression::CompareValues {
            left_value,
            right_value,
            ..
        }
        | ScriptExpression::LogicValue {
            left_value,
            right_value,
            ..
        } => is_changing_variables(left_value) || is_changing_variables(right_value),
        ScriptExpression::NotValue(inner_value)
        | ScriptExpression::SilencedValue(inner_value)
        | ScriptExpression::CheckEmpty(inner_value)
        | ScriptExpression::CastValue { inner_value, .. } => is_changing_variables(inner_value),
        ScriptExpression::CheckPresent { checked_items } => {
            checked_items.iter().any(is_changing_variables)
        }
        ScriptExpression::ChooseValue {
            condition_value,
            chosen_value,
            other_value,
            ..
        } => {
            is_changing_variables(condition_value)
                || chosen_value.as_deref().is_some_and(is_changing_variables)
                || is_changing_variables(other_value)
        }
        ScriptExpression::FallbackValue {
            checked_value,
            other_value,
        } => is_changing_variables(checked_value) || is_changing_variables(other_value),
        ScriptExpression::JoinParts { part_items } => part_items
            .iter()
            .any(|template_part| is_changing_variables(&template_part.part_value)),
        ScriptExpression::ReadOffset {
            container_value,
            key_value,
            ..
        } => is_changing_variables(container_value) || is_changing_variables(key_value),
        ScriptExpression::ArrayLiteral { element_items, .. } => {
            element_items.iter().any(|array_element| {
                array_element
                    .key_value
                    .as_ref()
                    .is_some_and(is_changing_variables)
                    || is_changing_variables(&array_element.element_value)
            })
        }
        // `count` and `sizeof` only read.
        ScriptExpression::CallByName {
            name_value,
            argument_items,
            find_kind: FindKind::VariableCall,
            ..
        } if let [counted_value] = &argument_items[..]
            && let Some(COUNT_FUNCTION | SIZE_FUNCTION) = find_own_number(name_value) =>
        {
            is_changing_variables(counted_value)
        }
        // So do the functions on arrays.
        ScriptExpression::CallByName {
            name_value,
            argument_items,
            find_kind: FindKind::VariableCall,
            ..
        } if find_own_number(name_value).is_some_and(|own_number| {
            is_array_function(own_number) || is_text_function(own_number)
        }) =>
        {
            argument_items.iter().any(is_changing_variables)
        }
        _ => true,
    }
}

impl BlockCompiler {
    /// A call whose function's body is copied here: the function's slots
    /// are new temporary values of this frame, each value is copied into
    /// its parameter as soon as it is worked out, as a call passes it,
    /// and the value the body gives goes into `target_slot`. Values past
    /// the parameters are worked out, in their order, and dropped; a
    /// stack trace still shows them, as PHP's does.
    fn compile_inline_call(
        &mut self,
        inline_body: &InlineBody,
        (argument_items, argument_places): (&[ScriptExpression], &ArgumentPlaces),
        call_line: u32,
        target_slot: u32,
        user_call: Option<Box<UserCall>>,
    ) {
        let slot_offset = self.slot_count;
        self.slot_count += inline_body.slot_count;
        #[cfg(not(nphp_runtime))]
        let taken_closure = self.taken_closure.take();
        #[cfg(not(nphp_runtime))]
        let taken_start = self.instruction_items.len();
        #[cfg(not(nphp_runtime))]
        if let Some(closure_slot) = taken_closure {
            self.copy_taken_values(inline_body, closure_slot, slot_offset, |_| true);
        }
        #[cfg(not(nphp_runtime))]
        let taken_end = self.instruction_items.len();
        // Whether a value after each one may change a variable: then a
        // variable passed before it is copied when it is passed.
        let mut later_write_items = vec![false; argument_items.len()];
        let mut has_later_write = false;
        for (argument_index, argument_value) in argument_items.iter().enumerate().rev() {
            later_write_items[argument_index] = has_later_write;
            has_later_write = has_later_write || is_changing_variables(argument_value);
        }
        let parameter_count = inline_body.parameter_count as usize;
        let mut given_operands: Vec<Option<ValueOperand>> = vec![None; parameter_count];
        // Those whose types their values may not have.
        let mut checked_items = vec![false; parameter_count];
        let mut extra_operands: Vec<ValueOperand> = Vec::new();
        // The slots made for this call that hold a value it gives.
        let mut held_slots: Vec<u32> = Vec::new();
        #[cfg(not(nphp_runtime))]
        let is_linked = inline_body.linked_body.is_some();
        #[cfg(nphp_runtime)]
        let is_linked = false;
        let shared_slots: Vec<(u32, u32)> = argument_places
            .position_items
            .iter()
            .zip(argument_items)
            .filter(|_| !is_linked)
            .filter_map(|(&argument_index, argument_value)| match argument_value {
                ScriptExpression::ShareVariable { variable_slot } => {
                    Some((argument_index, *variable_slot as u32))
                }
                _ => None,
            })
            .collect();
        for (written_index, (argument_value, &argument_index)) in argument_items
            .iter()
            .zip(&argument_places.position_items)
            .enumerate()
        {
            let argument_index = argument_index as usize;
            #[cfg(not(nphp_runtime))]
            if inline_body.links_parameter(argument_index) {
                let parameter_slot = slot_offset + argument_index as u32;
                self.compile_into(argument_value, parameter_slot);
                given_operands[argument_index] = Some(ValueOperand::SlotValue(parameter_slot));
                continue;
            }
            if let ScriptExpression::ShareVariable { variable_slot } = argument_value {
                let given_slot = *variable_slot as u32;
                self.fill_given_variable(given_slot);
                given_operands[argument_index] = Some(ValueOperand::SlotValue(given_slot));
                continue;
            }
            let temporary_start = self.slot_count;
            let compiled_value = self.compile_value(argument_value);
            // A variable is copied, as a call passes it: one with no value
            // warns once, and the parameter is `null`. One that surely has
            // a value, and that no later value changes, is read where it
            // is, as before warnings came (epic 16).
            let is_steady = match compiled_value.value_operand {
                ValueOperand::SlotValue(slot_index) => {
                    slot_index >= temporary_start
                        || (compiled_value.read_line == 0 && slot_index >= slot_offset)
                        || (compiled_value.read_line > 0
                            && !later_write_items[written_index]
                            && !self.may_body_change(inline_body, slot_index)
                            && !shared_slots
                                .iter()
                                .any(|(_, given_slot)| *given_slot == slot_index)
                            && self.surely_set_slots.contains(&slot_index))
                }
                _ => true,
            };
            if argument_index >= parameter_count {
                // Kept for a trace: a copy has a slot of its own.
                let extra_operand = match compiled_value.value_operand {
                    ValueOperand::SlotValue(_) if !is_steady => {
                        let copy_slot = self.slot_count;
                        self.slot_count += 1;
                        self.emit_instruction(
                            CodeInstruction::CopyValue {
                                target_slot: copy_slot,
                                source_operand: compiled_value.value_operand,
                            },
                            create_place(call_line, [compiled_value.read_line, 0]),
                        );
                        ValueOperand::SlotValue(copy_slot)
                    }
                    other_operand => other_operand,
                };
                extra_operands.push(extra_operand);
                continue;
            }
            let parameter_slot = slot_offset + argument_index as u32;
            let has_check = self
                .find_checked_type((inline_body.function_index, argument_index))
                .is_some_and(|type_set| {
                    !type_set.has_types(self.find_operand_types(compiled_value.value_operand))
                });
            checked_items[argument_index] = has_check;
            // A check copies the value too.
            #[cfg(not(nphp_runtime))]
            let is_steady = is_steady
                && !(inline_body.names_with(argument_index)
                    && !matches!(compiled_value.value_operand, ValueOperand::SlotValue(_)));
            if is_steady && (has_check || !inline_body.written_parameter_items[argument_index]) {
                given_operands[argument_index] = Some(compiled_value.value_operand);
                if let ValueOperand::SlotValue(given_slot) = compiled_value.value_operand
                    && given_slot >= slot_offset
                {
                    held_slots.push(given_slot);
                }
                continue;
            }
            held_slots.push(parameter_slot);
            self.emit_instruction(
                CodeInstruction::CopyValue {
                    target_slot: parameter_slot,
                    source_operand: compiled_value.value_operand,
                },
                create_place(call_line, [compiled_value.read_line, 0]),
            );
            given_operands[argument_index] = Some(ValueOperand::SlotValue(parameter_slot));
        }
        // The default values of the parameters left out before the last value
        // are there before any check, and are checked as the others.
        for (parameter_index, given_operand) in given_operands
            .iter_mut()
            .enumerate()
            .take(argument_places.argument_count as usize)
        {
            let InlineDefault::WrittenValue(default_operand) =
                inline_body.default_items[parameter_index]
            else {
                continue;
            };
            if given_operand.is_some() {
                continue;
            }
            // A constant read by its name may be of another type.
            let default_types = self.find_operand_types(default_operand);
            checked_items[parameter_index] = self
                .find_checked_type((inline_body.function_index, parameter_index))
                .is_some_and(|type_set| !type_set.has_types(default_types));
            *given_operand = Some(default_operand);
            if !checked_items[parameter_index]
                && inline_body.written_parameter_items[parameter_index]
            {
                let parameter_slot = slot_offset + parameter_index as u32;
                self.emit_instruction(
                    CodeInstruction::CopyValue {
                        target_slot: parameter_slot,
                        source_operand: default_operand,
                    },
                    create_place(call_line, [0, 0]),
                );
                *given_operand = Some(ValueOperand::SlotValue(parameter_slot));
            }
        }
        // What a stack trace shows, once the checks are done.
        let inline_site = self.inline_site_items.len() as u32 + 1;
        self.inline_site_items.push(InlineSite {
            function_index: inline_body.function_index,
            call_line,
            slot_offset,
            parameter_operands: Vec::new(),
            user_call,
            outer_site: 0,
        });
        // A stack trace shows the values up to the last one given.
        let shown_count = parameter_count.min(argument_places.argument_count as usize);
        let strict_rule = StrictRule::create_rule(self.is_strict_file());
        // The parameters the call gives no value have their default ones.
        let mut parameter_operands: Vec<ValueOperand> = Vec::with_capacity(argument_items.len());
        for (parameter_index, &given_operand) in given_operands.iter().enumerate() {
            let parameter_slot = slot_offset + parameter_index as u32;
            let checked_place = (inline_body.function_index, parameter_index);
            if let Some(given_operand) = given_operand {
                if !checked_items[parameter_index] {
                    parameter_operands.push(given_operand);
                    continue;
                }
                let type_set = self
                    .find_checked_type(checked_place)
                    .expect("a parameter that is checked has a type");
                // A type no value is converted to: the value is checked
                // where it is, and the body reads it there.
                let is_kept = !type_set.can_convert()
                    && !inline_body.written_parameter_items[parameter_index];
                let checked_slot = match given_operand {
                    ValueOperand::SlotValue(given_slot) if is_kept => given_slot,
                    _ => {
                        held_slots.push(parameter_slot);
                        parameter_slot
                    }
                };
                if let ValueOperand::ConstantValue(integer_value) = given_operand
                    && type_set.has_types(TypeSet::FLOAT_TYPE)
                    && !inline_body.written_parameter_items[parameter_index]
                {
                    parameter_operands
                        .push(self.add_constant(ScriptConstant::FloatNumber(integer_value as f64)));
                    continue;
                }
                // Until its check, a value shows as the call gave it.
                let shown_operands = (0..shown_count).map(|shown_index| {
                    parameter_operands
                        .get(shown_index)
                        .copied()
                        .or(given_operands[shown_index])
                        .unwrap_or(ValueOperand::SlotValue(slot_offset + shown_index as u32))
                });
                let shown_operands = shown_operands
                    .chain(extra_operands.iter().copied())
                    .collect();
                self.inline_site_items.push(InlineSite {
                    function_index: inline_body.function_index,
                    call_line,
                    slot_offset,
                    parameter_operands: shown_operands,
                    // Its values are never checked in a copy.
                    user_call: None,
                    outer_site: 0,
                });
                let check_site = self.inline_site_items.len() as u32;
                self.check_copied_type(
                    (given_operand, checked_slot),
                    (type_set, strict_rule),
                    (checked_place, check_site),
                );
                parameter_operands.push(ValueOperand::SlotValue(checked_slot));
                continue;
            }
            let parameter_operand = match inline_body.default_items[parameter_index] {
                InlineDefault::WrittenValue(default_operand) => default_operand,
                InlineDefault::WorkedOut => {
                    // The values a stack trace shows there have been checked.
                    self.set_site_operands(
                        inline_site,
                        (&parameter_operands, shown_count),
                        &extra_operands,
                    );
                    self.copy_default(
                        (inline_body.function_index, parameter_index),
                        inline_site,
                        parameter_slot,
                    );
                    if let Some(type_set) = self.find_checked_type(checked_place) {
                        self.check_copied_type(
                            (ValueOperand::SlotValue(parameter_slot), parameter_slot),
                            (type_set, strict_rule),
                            (checked_place, inline_site),
                        );
                    }
                    parameter_operands.push(ValueOperand::SlotValue(parameter_slot));
                    continue;
                }
                InlineDefault::NoValue => {
                    unreachable!("a call that needs another default value isn't copied")
                }
            };
            // A constant read by its name may be of another type.
            let default_types = self.find_operand_types(parameter_operand);
            if let Some(type_set) = self
                .find_checked_type(checked_place)
                .filter(|type_set| !type_set.has_types(default_types))
            {
                self.set_site_operands(
                    inline_site,
                    (&parameter_operands, shown_count),
                    &extra_operands,
                );
                self.check_copied_type(
                    (parameter_operand, parameter_slot),
                    (type_set, strict_rule),
                    (checked_place, inline_site),
                );
                parameter_operands.push(ValueOperand::SlotValue(parameter_slot));
                continue;
            }
            if !inline_body.written_parameter_items[parameter_index] {
                parameter_operands.push(parameter_operand);
                continue;
            }
            self.emit_instruction(
                CodeInstruction::CopyValue {
                    target_slot: parameter_slot,
                    source_operand: parameter_operand,
                },
                create_place(call_line, [0, 0]),
            );
            parameter_operands.push(ValueOperand::SlotValue(parameter_slot));
        }
        // The parts of a string, and what an array's element gets, have no
        // room for a whole number.
        let mut stored_operands = parameter_operands.clone();
        if inline_body
            .instruction_items
            .iter()
            .any(|code_instruction| {
                matches!(
                    code_instruction,
                    CodeInstruction::JoinParts { .. }
                        | CodeInstruction::CallExtension { .. }
                        | CodeInstruction::CallArray { .. }
                        | CodeInstruction::WriteOffset { .. }
                        | CodeInstruction::ChangePath { .. }
                        | CodeInstruction::WriteGlobal { .. }
                        | CodeInstruction::ReadByName { .. }
                        | CodeInstruction::WriteByName { .. }
                )
            })
        {
            for stored_operand in &mut stored_operands {
                if let ValueOperand::ConstantValue(integer_value) = *stored_operand {
                    *stored_operand = ValueOperand::ConstantItem(
                        self.find_constant_index(ScriptConstant::IntegerNumber(integer_value)),
                    );
                }
            }
        }
        let mut return_operand = self.add_constant(ScriptConstant::NullValue);
        let mut last_written_index = None;
        let body_start = self.instruction_items.len();
        self.set_site_operands(
            inline_site,
            (&parameter_operands, shown_count),
            &extra_operands,
        );
        #[cfg(not(nphp_runtime))]
        self.link_copied_name(
            inline_body,
            (slot_offset, &parameter_operands),
            parameter_operands[..shown_count]
                .iter()
                .chain(&extra_operands),
        );
        // The values a body's list of them would hold, where they are.
        let listed_operands: Vec<ValueOperand> = match inline_body.listed_arguments {
            Some(listed_arguments) => parameter_operands[..shown_count]
                .iter()
                .chain(&extra_operands)
                .skip(listed_arguments.first_position as usize)
                .copied()
                .collect(),
            None => Vec::new(),
        };
        let copied_call = CopiedCall {
            slot_offset,
            argument_count: argument_places.argument_count,
            parameter_operands,
            stored_operands,
            shared_slots,
        };
        // What the call's own slots hold goes too when the call ends: the
        // caller's variable is then the only one to hold its array or its
        // string, which it writes with no copy.
        #[cfg_attr(nphp_runtime, allow(unused_mut))]
        let mut released_slots = self.list_released_slots(inline_body, slot_offset, held_slots);
        // A call whose values take no step of their own: the closure's come
        // after it is known which of them the copy reads.
        #[cfg(not(nphp_runtime))]
        {
            self.waiting_closure = None;
            if taken_closure.is_some()
                && taken_end != taken_start
                && self.instruction_items.len() == taken_end
            {
                self.instruction_items.truncate(taken_start);
                self.place_items.truncate(taken_start);
                self.known_types.forget_after(taken_start.saturating_sub(1));
                self.waiting_closure = taken_closure;
            }
        }
        if inline_body.has_paths {
            let released_slots = self.copy_body_paths(
                inline_body,
                &copied_call,
                (inline_site, target_slot),
                released_slots,
            );
            self.release_body_values(&released_slots, None);
            return;
        }
        let mut copied_items: Vec<CopiedStep> =
            Vec::with_capacity(inline_body.instruction_items.len());
        let mut nested_sites = Vec::new();
        for (&code_instruction, &instruction_place) in inline_body
            .instruction_items
            .iter()
            .zip(&inline_body.place_items)
        {
            let copied_place = InstructionPlace {
                inline_site: self.nest_site(
                    instruction_place.inline_site,
                    (&copied_call, inline_site),
                    &mut nested_sites,
                ),
                ..instruction_place
            };
            if let Some(listed_arguments) = inline_body.listed_arguments {
                let (listed_target, listed_operand) = match code_instruction {
                    CodeInstruction::ListArguments { .. } => continue,
                    CodeInstruction::ReadOffset {
                        target_slot,
                        container_operand: ValueOperand::SlotValue(container_slot),
                        key_operand: ValueOperand::ConstantValue(key_number),
                        ..
                    } if container_slot == listed_arguments.list_slot => {
                        (target_slot, listed_operands[key_number as usize])
                    }
                    CodeInstruction::CountItems {
                        target_slot,
                        source_operand: ValueOperand::SlotValue(source_slot),
                        ..
                    } if source_slot == listed_arguments.list_slot => (
                        target_slot,
                        ValueOperand::ConstantValue(listed_operands.len() as i64),
                    ),
                    _ => (NO_RESULT_SLOT, ValueOperand::ConstantValue(0)),
                };
                if listed_target != NO_RESULT_SLOT {
                    copied_items.push((
                        CodeInstruction::CopyValue {
                            target_slot: listed_target + slot_offset,
                            source_operand: listed_operand,
                        },
                        copied_place,
                    ));
                    continue;
                }
            }
            match move_slots(code_instruction, &copied_call) {
                CodeInstruction::ReturnValue {
                    return_operand: given_operand,
                } => return_operand = given_operand,
                CodeInstruction::ChangePath {
                    container_slot,
                    stored_operand,
                    path_action: path_action @ PathAction::TakeReference,
                    key_count,
                    is_moved,
                    ..
                } => copied_items.push((
                    CodeInstruction::ChangePath {
                        result_slot: target_slot,
                        container_slot,
                        stored_operand,
                        path_action,
                        key_count,
                        is_moved,
                    },
                    copied_place,
                )),
                moved_instruction => copied_items.push((moved_instruction, copied_place)),
            }
        }
        // In the script's own scope, `$GLOBALS['name']` is the variable.
        if self.is_script_scope() && copied_items.iter().any(|step| is_global_step(step.0)) {
            #[cfg(not(nphp_runtime))]
            {
                let temporary_start = slot_offset + inline_body.variable_count;
                let mut followed_slots = Vec::new();
                let mut joined_items = crate::joined_globals::join_steps(
                    &copied_items,
                    0..copied_items.len(),
                    (temporary_start, slot_offset + inline_body.parameter_count),
                    &crate::joined_globals::OutsideUse {
                        return_operand: Some(return_operand),
                        other_items: &[],
                    },
                    |global_slot| self.has_surely_value(global_slot),
                    &mut followed_slots,
                );
                self.show_followed(inline_site, &followed_slots);
                crate::joined_globals::drop_unused_ends(
                    &mut joined_items,
                    temporary_start,
                    Some(return_operand),
                    &mut released_slots,
                );
                copied_items = joined_items.into_iter().flatten().collect();
            }
            copied_items = join_global_steps(
                &copied_items,
                slot_offset + inline_body.variable_count,
                |global_slot| self.has_surely_value(global_slot),
            );
        }
        #[cfg(not(nphp_runtime))]
        self.take_waiting_values(
            inline_body,
            (&copied_items, Some(return_operand)),
            slot_offset,
            &mut released_slots,
        );
        #[cfg(not(nphp_runtime))]
        crate::settled_paths::move_kept_values(
            &mut copied_items,
            return_operand,
            &mut released_slots,
        );
        // The body lets go of what it read by a name itself.
        let caller_read_slots = self.named_read_slots.take();
        for (copied_instruction, copied_place) in copied_items {
            let Some(copied_instruction) = self.settle_check(copied_instruction) else {
                continue;
            };
            let instruction_index = self.emit_instruction(copied_instruction, copied_place);
            if !matches!(copied_instruction, CodeInstruction::UnsetSlot { .. }) {
                last_written_index = find_written_slot(copied_instruction)
                    .map(|written_slot| (instruction_index, written_slot));
            }
        }
        self.named_read_slots = caller_read_slots;
        if inline_body.gives_element {
            self.release_body_values(&released_slots, None);
            return;
        }
        // The body's last value, given back: written where the call's
        // value goes, when it is one of the body's temporary values.
        if let (ValueOperand::SlotValue(return_slot), Some((last_index, written_slot))) =
            (return_operand, last_written_index)
            && return_slot == written_slot
            && return_slot >= slot_offset + inline_body.variable_count
            && self.instruction_items[last_index + 1..]
                .iter()
                .all(|ended_step| {
                    // The ends of the body's other temporary values.
                    matches!(ended_step, CodeInstruction::UnsetSlot { variable_slot, .. }
                        if ![return_slot, target_slot].contains(variable_slot))
                })
            && let Some(retargeted_instruction) =
                change_target(self.instruction_items[last_index], target_slot)
        {
            self.instruction_items[last_index] = retargeted_instruction;
            // A stack trace shows the call's values when the check refuses
            // what the body gives.
            let target_operand = ValueOperand::SlotValue(target_slot);
            if !copied_call.parameter_operands.contains(&target_operand)
                && !extra_operands.contains(&target_operand)
            {
                self.retarget_checked_value(
                    (body_start, slot_offset + inline_body.variable_count),
                    last_index,
                );
            }
            self.note_types(self.instruction_items[last_index]);
            self.release_body_values(&released_slots, None);
            return;
        }
        // An array the body made and gives back at once: moved where the
        // call's value goes, with no copy left behind.
        if let ValueOperand::SlotValue(return_slot) = return_operand
            && !inline_body.has_paths
            && return_slot >= slot_offset + inline_body.variable_count
            && let Some(CodeInstruction::MoveValue {
                target_slot: moved_target,
                source_slot,
            }) = self.instruction_items.last().copied()
            && moved_target == return_slot
        {
            let last_index = self.instruction_items.len() - 1;
            self.instruction_items[last_index] = CodeInstruction::MoveValue {
                target_slot,
                source_slot,
            };
            self.note_types(self.instruction_items[last_index]);
            self.built_array_end = self.instruction_items.len();
            self.release_body_values(&released_slots, None);
            return;
        }
        // The body's own slot that it wrote an element of, which nothing
        // reads after it: its array goes to the caller, which alone
        // holds it then, and the write of a changed copy over the array
        // the caller's variable holds is found ([`find_changed_copy`]).
        if let ValueOperand::SlotValue(return_slot) = return_operand
            && return_slot >= slot_offset
            && return_slot != target_slot
            && released_slots.contains(&return_slot)
        {
            self.emit_instruction(
                CodeInstruction::MoveValue {
                    target_slot,
                    source_slot: return_slot,
                },
                InstructionPlace::default(),
            );
            self.release_body_values(&released_slots, Some(return_slot));
            return;
        }
        if self.unused_slot == Some(target_slot)
            && !matches!(return_operand, ValueOperand::SlotValue(_))
        {
            self.release_body_values(&released_slots, None);
            return;
        }
        let copy_index = self.emit_instruction(
            CodeInstruction::CopyValue {
                target_slot,
                source_operand: return_operand,
            },
            InstructionPlace::default(),
        );
        self.release_body_values(&released_slots, None);
        if let ValueOperand::SlotValue(return_slot) = return_operand
            && return_slot >= slot_offset
            && released_slots.is_empty()
        {
            self.given_variable = Some((copy_index, return_slot));
        }
    }

    /// The check at `check_index` of a value the instruction before it, of
    /// the same copied body, made for it alone: that one writes where the
    /// checked value goes, and the check finds it in place. Only for
    /// temporary values: a variable of the caller keeps its own until the
    /// check is done, and one of the body is shown by a stack trace.
    fn retarget_checked_value(
        &mut self,
        (body_start, first_temporary): (usize, u32),
        check_index: usize,
    ) {
        if let CodeInstruction::CheckType {
            target_slot,
            source_operand: ValueOperand::SlotValue(source_slot),
            ..
        } = self.instruction_items[check_index]
            && target_slot != source_slot
            && target_slot >= self.variable_count
            && source_slot >= first_temporary
            && check_index > body_start
            && find_written_slot(self.instruction_items[check_index - 1]) == Some(source_slot)
            && let Some(retargeted_instruction) =
                change_target(self.instruction_items[check_index - 1], target_slot)
        {
            self.instruction_items[check_index - 1] = retargeted_instruction;
            if let CodeInstruction::CheckType {
                source_operand,
                is_moved,
                ..
            } = &mut self.instruction_items[check_index]
            {
                *source_operand = ValueOperand::SlotValue(target_slot);
                *is_moved = false;
            }
            self.note_types(retargeted_instruction);
        }
    }

    /// The type a parameter's values are checked for, when it has one that
    /// some value is not of (a function and the parameter, by index).
    fn find_checked_type(
        &self,
        (function_index, parameter_index): (u32, usize),
    ) -> Option<TypeSet> {
        let called_function = self.called_function_items[function_index as usize].as_ref()?;
        let (declared_type, _) = *called_function.parameter_types.get(parameter_index)?;
        declared_type.filter(|type_set| !type_set.has_types(TypeSet::MIXED_TYPE))
    }

    /// The check of a parameter's type where a call is copied, as
    /// `check_site`: a value goes from an operand to the parameter's slot.
    fn check_copied_type(
        &mut self,
        (source_operand, target_slot): (ValueOperand, u32),
        (type_set, strict_rule): (TypeSet, StrictRule),
        ((function_index, parameter_index), check_site): ((u32, usize), u32),
    ) {
        let parameter_line = self.called_function_items[function_index as usize]
            .as_ref()
            .map_or(0, |called_function| {
                called_function.parameter_types[parameter_index].1
            });
        self.check_type(CheckedType {
            source_operand,
            target_slot,
            type_set,
            strict_rule,
            checked_place: (function_index, parameter_index as u32),
            instruction_place: InstructionPlace {
                inline_site: check_site,
                ..create_place(parameter_line, [0, 0])
            },
        });
    }

    /// Has the copied calls from `inline_site` on show the variable itself
    /// where they showed a value that was read from it into a slot.
    #[cfg(not(nphp_runtime))]
    fn show_followed(&mut self, inline_site: u32, followed_slots: &[(u32, u32)]) {
        for inline_call in &mut self.inline_site_items[inline_site as usize - 1..] {
            for parameter_operand in &mut inline_call.parameter_operands {
                if let ValueOperand::SlotValue(shown_slot) = *parameter_operand
                    && let Some(&(_, global_slot)) = followed_slots
                        .iter()
                        .find(|(read_slot, _)| *read_slot == shown_slot)
                {
                    *parameter_operand = ValueOperand::SlotValue(global_slot);
                }
            }
        }
    }

    /// The site of a step of a copied body in the copy: `inline_site`, or
    /// that of a call the body has a copy of itself, `body_site`, made
    /// there. `nested_sites` are those made so far, with what they are in
    /// the body.
    fn nest_site(
        &mut self,
        body_site: u32,
        (copied_call, inline_site): (&CopiedCall, u32),
        nested_sites: &mut Vec<(u32, u32)>,
    ) -> u32 {
        if body_site == 0 {
            return inline_site;
        }
        if let Some(&(_, nested_site)) = nested_sites
            .iter()
            .find(|(known_site, _)| *known_site == body_site)
        {
            return nested_site;
        }
        let mut nested_call = self.inline_site_items[body_site as usize - 1].clone();
        nested_call.slot_offset += copied_call.slot_offset;
        nested_call.outer_site = inline_site;
        for parameter_operand in &mut nested_call.parameter_operands {
            *parameter_operand = copied_call.move_operand(*parameter_operand);
        }
        self.inline_site_items.push(nested_call);
        let nested_site = self.inline_site_items.len() as u32;
        nested_sites.push((body_site, nested_site));
        nested_site
    }

    /// What a stack trace shows of the values of a call that is copied: the
    /// first `shown_count` parameters, and the values past them all.
    fn set_site_operands(
        &mut self,
        inline_site: u32,
        (parameter_operands, shown_count): (&[ValueOperand], usize),
        extra_operands: &[ValueOperand],
    ) {
        let shown_count = shown_count.min(parameter_operands.len());
        self.inline_site_items[inline_site as usize - 1].parameter_operands =
            [&parameter_operands[..shown_count], extra_operands].concat();
    }

    /// How many of the values of a call have to be checked, at most.
    fn count_checked_parameters(&self, function_index: u32) -> usize {
        self.called_function_items[function_index as usize]
            .as_ref()
            .map_or(0, |called_function| {
                called_function
                    .parameter_types
                    .iter()
                    .filter(|(declared_type, _)| declared_type.is_some())
                    .count()
            })
    }

    /// The slots whose values go at the end of a copied body: those of the
    /// arrays it writes, and those of `held_slots`, made for the call,
    /// that may hold an array or a string.
    fn list_released_slots(
        &self,
        inline_body: &InlineBody,
        slot_offset: u32,
        held_slots: Vec<u32>,
    ) -> Vec<u32> {
        let mut released_slots: Vec<u32> = inline_body
            .released_slots
            .iter()
            .map(|released_slot| released_slot + slot_offset)
            .collect();
        let copied_slots = inline_body
            .copied_slots
            .iter()
            .map(|copied_slot| copied_slot + slot_offset);
        if !self.unset_scope.may_change_in_place() {
            return released_slots;
        }
        for held_slot in held_slots.into_iter().chain(copied_slots) {
            if self.known_types.find_slot_types(held_slot).can_hold_block()
                && !released_slots.contains(&held_slot)
            {
                released_slots.push(held_slot);
            }
        }
        released_slots
    }

    /// The end of a copied body: what its slots hold goes, as it does when
    /// a call ends.
    fn release_body_values(&mut self, released_slots: &[u32], moved_slot: Option<u32>) {
        for &released_slot in released_slots {
            // One whose value was moved to the caller holds nothing.
            if moved_slot == Some(released_slot) {
                continue;
            }
            self.emit_instruction(
                CodeInstruction::UnsetSlot {
                    variable_slot: released_slot,
                    keeps_room: true,
                },
                InstructionPlace::default(),
            );
        }
    }

    /// The default value of a parameter (a function and the parameter, by
    /// index) in `parameter_slot`, where a call is copied as `inline_site`.
    fn copy_default(
        &mut self,
        (function_index, parameter_index): (u32, usize),
        inline_site: u32,
        parameter_slot: u32,
    ) {
        let default_value = self.called_function_items[function_index as usize]
            .as_ref()
            .and_then(|called_function| called_function.default_values[parameter_index].clone())
            .expect("the parameter has a default value");
        let start_index = self.instruction_items.len();
        self.work_out_default(
            (function_index, parameter_index),
            &default_value,
            (parameter_slot, true),
        );
        for instruction_place in &mut self.place_items[start_index..] {
            instruction_place.inline_site = inline_site;
        }
    }

    /// The steps that work a parameter's default value out, once for the
    /// calls that may keep it. `is_left_out`: the call gave it no value.
    fn work_out_default(
        &mut self,
        (function_index, parameter_index): (u32, usize),
        default_value: &ScriptExpression,
        (parameter_slot, is_left_out): (u32, bool),
    ) {
        let new_index = self.constant_site_count;
        // A closure's function is called one way only: its place is new.
        let cache_index = self.called_function_items[function_index as usize]
            .as_mut()
            .map_or(new_index, |called_function| {
                *called_function.cache_items[parameter_index].get_or_insert(new_index)
            });
        if cache_index == new_index {
            self.constant_site_count += 1;
        }
        let start_index = self.emit_instruction(
            CodeInstruction::StartDefault {
                parameter_slot,
                cache_index,
                is_left_out,
                target_index: 0,
            },
            InstructionPlace::default(),
        );
        // The parameter gets the value once PHP's warnings for it are given:
        // a stack trace shows none before. Only an operation on numbers
        // writes its value first.
        if !is_left_out
            && matches!(
                default_value,
                ScriptExpression::ArithmeticValue { .. }
                    | ScriptExpression::ChooseValue { .. }
                    | ScriptExpression::FallbackValue { .. }
            )
        {
            let source_slot = self.allocate_temporary();
            self.compile_into(default_value, source_slot);
            self.emit_instruction(
                CodeInstruction::MoveValue {
                    target_slot: parameter_slot,
                    source_slot,
                },
                InstructionPlace::default(),
            );
        } else {
            self.compile_into(default_value, parameter_slot);
        }
        // Each call that gives none has a closure of its own.
        let makes_closure = self.instruction_items[start_index..]
            .iter()
            .any(|code_instruction| matches!(code_instruction, CodeInstruction::UseClosure { .. }));
        if !makes_closure {
            self.emit_instruction(
                CodeInstruction::KeepDefault {
                    parameter_slot,
                    cache_index,
                },
                InstructionPlace::default(),
            );
        }
        let next_index = self.instruction_items.len() as u32;
        self.patch_jump(start_index, next_index);
    }

    /// The start of a function's block, for each of its parameters in
    /// order: its default value, if it has one, for the calls that give it
    /// none, then the check of its type.
    fn compile_parameters(&mut self, function_index: u32, parameter_items: &[FunctionParameter]) {
        for (parameter_index, function_parameter) in parameter_items.iter().enumerate() {
            let parameter_slot = parameter_index as u32;
            self.fill_parameter(function_index, (parameter_index, function_parameter));
            self.check_parameter((function_index, parameter_slot), function_parameter);
        }
    }

    /// The values a closure's function has from the closure that is
    /// called.
    fn take_captured(&mut self, function_body: &FunctionBody) {
        for (value_index, captured_variable) in (0..).zip(&function_body.captured_items) {
            self.emit_instruction(
                CodeInstruction::UseClosure {
                    target_slot: captured_variable.variable_slot as u32,
                    closure_step: ClosureStep::TakeValue {
                        value_index,
                        is_set: captured_variable.is_set,
                    },
                },
                InstructionPlace::default(),
            );
        }
    }

    /// `function (...) use (...) { ... }`: the values it takes along are
    /// worked out one after the other, then it is made with them.
    #[cold]
    #[inline(never)]
    fn compile_closure(&mut self, closure_creation: &ClosureCreation, target_slot: u32) {
        let first_slot = self.slot_count;
        for _ in &closure_creation.value_items {
            self.allocate_temporary();
        }
        for (value_slot, captured_value) in (first_slot..).zip(&closure_creation.value_items) {
            let closure_step = match captured_value {
                CapturedValue::GivenValue(given_value) => {
                    self.compile_into(given_value, value_slot);
                    continue;
                }
                CapturedValue::ValueIfSet(taken_variable) => {
                    match find_taken_slot(taken_variable) {
                        Some(source_slot) => ClosureStep::CopyIfSet { source_slot },
                        // A variable linked by `global` or `static` always has
                        // a value.
                        None => {
                            self.compile_into(taken_variable, value_slot);
                            continue;
                        }
                    }
                }
                CapturedValue::NewReference(start_value) => {
                    self.compile_into(start_value, value_slot);
                    ClosureStep::WrapValue
                }
            };
            self.emit_closure_step(value_slot, closure_step, 0);
        }
        self.emit_closure_step(
            target_slot,
            ClosureStep::CreateClosure {
                function_index: closure_creation.function_index as u32,
                first_slot,
                value_count: closure_creation.value_items.len() as u32,
                is_arriving: self.makes_arriving,
            },
            closure_creation.line_number,
        );
    }

    fn emit_closure_step(&mut self, target_slot: u32, closure_step: ClosureStep, line_number: u32) {
        self.emit_instruction(
            CodeInstruction::UseClosure {
                target_slot,
                closure_step,
            },
            create_place(line_number, [0, 0]),
        );
    }

    /// The check of a parameter's type, when it has one. The value of one by
    /// reference is checked apart, then is the variable's too when the
    /// check made it another.
    fn check_parameter(
        &mut self,
        (function_index, parameter_slot): (u32, u32),
        function_parameter: &FunctionParameter,
    ) {
        let Some(type_set) = function_parameter.declared_type else {
            return;
        };
        let is_apart = function_parameter.is_checked_apart();
        let checked_slot = match is_apart {
            true => self.allocate_temporary(),
            false if function_parameter.is_reference => return,
            false => parameter_slot,
        };
        if is_apart {
            self.emit_instruction(
                CodeInstruction::ReadShared {
                    target_slot: checked_slot,
                    variable_slot: parameter_slot,
                    frame_index: 0,
                    is_quiet: true,
                    is_taken: false,
                },
                InstructionPlace::default(),
            );
        }
        self.check_type(CheckedType {
            source_operand: ValueOperand::SlotValue(checked_slot),
            target_slot: checked_slot,
            type_set,
            strict_rule: self.find_caller_rule(),
            checked_place: (function_index, parameter_slot),
            instruction_place: create_place(function_parameter.line_number, [0, 0]),
        });
        if is_apart {
            self.emit_instruction(
                CodeInstruction::WriteShared {
                    variable_slot: parameter_slot,
                    source_operand: ValueOperand::SlotValue(checked_slot),
                },
                InstructionPlace::default(),
            );
            // An array it kept would be copied when it is changed.
            self.emit_instruction(
                CodeInstruction::UnsetSlot {
                    variable_slot: checked_slot,
                    keeps_room: false,
                },
                InstructionPlace::default(),
            );
        }
    }

    /// Gives a parameter its default value, if it has one, when the call
    /// gave it none.
    fn fill_parameter(
        &mut self,
        function_index: u32,
        (parameter_index, function_parameter): (usize, &FunctionParameter),
    ) {
        let parameter_slot = parameter_index as u32;
        let Some(default_value) = &function_parameter.default_value else {
            return;
        };
        if let Some(default_operand) = self.find_written_default(default_value) {
            self.emit_instruction(
                CodeInstruction::FillParameter {
                    parameter_slot,
                    default_operand,
                },
                InstructionPlace::default(),
            );
        } else {
            self.work_out_default(
                (function_index, parameter_index),
                default_value,
                (parameter_slot, false),
            );
        }
    }

    /// The start of a function that a call leaves parameters out of before
    /// its last value: those up to that value get their default values, in
    /// order, with no check; then the function's own block runs, which
    /// checks them all. `count_slot` has how many values the call gave.
    fn compile_skipped(
        &mut self,
        function_index: u32,
        function_body: &FunctionBody,
        count_slot: u32,
    ) {
        let temporary_start = self.slot_count;
        let mut end_jumps = Vec::new();
        let last_index = function_body.parameter_items.len() - 1;
        let first_index = function_body.count_required();
        for (parameter_index, function_parameter) in function_body
            .parameter_items
            .iter()
            .enumerate()
            .take(last_index)
            .skip(first_index)
        {
            // Those after the last value wait for the checks before them.
            if parameter_index > first_index {
                end_jumps.push(self.emit_instruction(
                    CodeInstruction::JumpIfCompare {
                        comparison_operator: ComparisonOperator::IsGreater,
                        jump_when: false,
                        left_operand: ValueOperand::SlotValue(count_slot),
                        right_operand: ValueOperand::ConstantValue(parameter_index as i64),
                        target_index: 0,
                    },
                    InstructionPlace::default(),
                ));
            }
            self.fill_parameter(function_index, (parameter_index, function_parameter));
        }
        for end_jump in end_jumps {
            self.patch_jump_here(end_jump);
        }
        // The function's block takes its temporary values for empty.
        for variable_slot in temporary_start..self.slot_count {
            self.emit_instruction(
                CodeInstruction::UnsetSlot {
                    variable_slot,
                    keeps_room: false,
                },
                InstructionPlace::default(),
            );
        }
        self.emit_instruction(
            CodeInstruction::EnterBody { function_index },
            InstructionPlace::default(),
        );
        let null_index = self.find_constant_index(ScriptConstant::NullValue);
        self.emit_instruction(
            CodeInstruction::ReturnValue {
                return_operand: ValueOperand::ConstantItem(null_index),
            },
            InstructionPlace::default(),
        );
    }

    /// The start of a function that a call gives too few values: each is
    /// checked, up to the first parameter with none, where PHP stops.
    fn compile_given_checks(&mut self, function_index: u32, function_body: &FunctionBody) {
        let parameter_items = &function_body.parameter_items[..function_body.count_required()];
        for (parameter_index, function_parameter) in parameter_items.iter().enumerate() {
            let parameter_slot = parameter_index as u32;
            self.emit_instruction(
                CodeInstruction::CheckGiven {
                    function_index,
                    parameter_index: parameter_slot,
                },
                create_place(function_parameter.line_number, [0, 0]),
            );
            self.check_parameter((function_index, parameter_slot), function_parameter);
        }
        // One had none: this never runs.
        let null_index = self.find_constant_index(ScriptConstant::NullValue);
        self.emit_instruction(
            CodeInstruction::ReturnValue {
                return_operand: ValueOperand::ConstantItem(null_index),
            },
            InstructionPlace::default(),
        );
    }

    /// Whose rules the checks of a function's parameters follow, for calls
    /// from anywhere: those of the file of each call, unless no code can
    /// have `declare(strict_types=1)`.
    fn find_caller_rule(&self) -> StrictRule {
        if self.uses_eval || self.strict_file_items.contains(&true) {
            StrictRule::CallerDecides
        } else {
            StrictRule::NeverStrict
        }
    }

    /// Whether the file being compiled has `declare(strict_types=1)`.
    fn is_strict_file(&self) -> bool {
        self.strict_file_items
            .get(self.current_file_index)
            .copied()
            .unwrap_or(false)
    }

    /// The check of a type, unless its value surely has it already.
    fn check_type(&mut self, checked_type: CheckedType) {
        let CheckedType {
            source_operand,
            target_slot,
            type_set,
            strict_rule,
            checked_place: (function_index, parameter_index),
            instruction_place,
        } = checked_type;
        let is_moved = matches!(source_operand, ValueOperand::SlotValue(source_slot)
            if source_slot >= self.variable_count && source_slot != target_slot);
        if let Some(code_instruction) = self.settle_check(CodeInstruction::CheckType {
            target_slot,
            source_operand,
            type_set,
            strict_rule,
            is_moved,
            function_index,
            parameter_index,
        }) {
            self.emit_instruction(code_instruction, instruction_place);
        }
    }

    /// What a check of a type has to do with what is known of its value: a
    /// copy, when it surely has one of the types; `None` when it is in
    /// place then. Any other instruction stays as it is.
    fn settle_check(&mut self, code_instruction: CodeInstruction) -> Option<CodeInstruction> {
        let CodeInstruction::CheckType {
            target_slot,
            source_operand,
            type_set,
            is_moved,
            ..
        } = code_instruction
        else {
            return Some(code_instruction);
        };
        let source_types = self.find_operand_types(source_operand);
        let mut fitting_operand = type_set.has_types(source_types).then_some(source_operand);
        // A whole number written in the script, for `float`.
        if fitting_operand.is_none()
            && type_set.has_types(TypeSet::FLOAT_TYPE)
            && let Some(ScriptConstant::IntegerNumber(integer_value)) =
                self.find_constant(source_operand)
        {
            fitting_operand =
                Some(self.add_constant(ScriptConstant::FloatNumber(integer_value as f64)));
        }
        match fitting_operand {
            Some(ValueOperand::SlotValue(source_slot)) if source_slot == target_slot => None,
            Some(ValueOperand::SlotValue(source_slot)) if is_moved => {
                Some(CodeInstruction::MoveValue {
                    target_slot,
                    source_slot,
                })
            }
            Some(source_operand) => Some(CodeInstruction::CopyValue {
                target_slot,
                source_operand,
            }),
            None => Some(code_instruction),
        }
    }

    /// The types the value of an operand surely has one of.
    fn find_operand_types(&self, value_operand: ValueOperand) -> TypeSet {
        match value_operand {
            ValueOperand::ConstantValue(_) => TypeSet::INTEGER_TYPE,
            ValueOperand::ConstantItem(constant_index) => TypeSet::find_value_type(view_constant(
                &self.constant_items[constant_index as usize],
            )),
            ValueOperand::SlotValue(slot_index) => self.known_types.find_slot_types(slot_index),
        }
    }

    /// Keeps what is known of the types of the slots that the next
    /// instruction writes.
    fn note_types(&mut self, code_instruction: CodeInstruction) {
        let known_slot = |target_slot, slot_types| Some((target_slot, slot_types));
        let unknown_slot = |target_slot| Some((target_slot, TypeSet::MIXED_TYPE));
        let text_or = |other_types: TypeSet| other_types.join_types(TypeSet::TEXT_TYPE);
        let stepped_types = |stepped_types: TypeSet| {
            if TypeSet::NUMBER_TYPE.has_types(stepped_types) {
                if stepped_types == TypeSet::FLOAT_TYPE {
                    TypeSet::FLOAT_TYPE
                } else {
                    TypeSet::NUMBER_TYPE
                }
            } else {
                TypeSet::MIXED_TYPE
            }
        };
        let mut second_write = None;
        let first_write = match code_instruction {
            #[cfg(not(nphp_runtime))]
            CodeInstruction::JumpIfShared {
                first_slot,
                slot_bits,
                ..
            } => {
                let instruction_index = self.instruction_items.len();
                for slot_index in list_marked_slots(first_slot, slot_bits) {
                    self.known_types
                        .note_slot(instruction_index, slot_index, TypeSet::MIXED_TYPE);
                }
                return;
            }
            #[cfg(not(nphp_runtime))]
            CodeInstruction::JumpUnlessClosure { .. } => None,
            CodeInstruction::PrintText { .. }
            | CodeInstruction::EchoValue { .. }
            | CodeInstruction::GiveNotice { .. }
            | CodeInstruction::JumpTo { .. }
            | CodeInstruction::JumpIfCompare { .. }
            | CodeInstruction::JumpIfValue { .. }
            | CodeInstruction::JumpIfPresent { .. }
            | CodeInstruction::JumpIfLess { .. }
            | CodeInstruction::JumpUnlessDeclared { .. }
            | CodeInstruction::JumpUnlessArray { .. }
            | CodeInstruction::CheckDeclared { .. }
            | CodeInstruction::DeclareFunction { .. }
            | CodeInstruction::StartCall { .. }
            | CodeInstruction::PassArgument { .. }
            | CodeInstruction::PathKey { .. }
            | CodeInstruction::ReturnValue { .. }
            | CodeInstruction::ReturnFromFile { .. }
            | CodeInstruction::StopUnmatched { .. }
            | CodeInstruction::SilenceEnd { .. }
            | CodeInstruction::CheckName { .. }
            | CodeInstruction::StopName { .. }
            | CodeInstruction::StopMissing { .. }
            | CodeInstruction::StopReturn { .. }
            | CodeInstruction::CheckGiven { .. }
            | CodeInstruction::EnterBody { .. }
            | CodeInstruction::RefuseReference { .. }
            | CodeInstruction::RefuseArgument { .. }
            | CodeInstruction::RefuseUnbuilt { .. }
            // What was worked out stays in the parameter.
            | CodeInstruction::KeepDefault { .. } => None,
            CodeInstruction::CopyValue {
                target_slot,
                source_operand,
            } => known_slot(target_slot, self.find_operand_types(source_operand)),
            CodeInstruction::CheckType {
                target_slot,
                source_operand,
                type_set,
                ..
            } => {
                let source_types = self.find_operand_types(source_operand);
                known_slot(
                    target_slot,
                    if type_set.has_types(source_types) {
                        source_types
                    } else {
                        type_set.find_value_types()
                    },
                )
            }
            CodeInstruction::ArithmeticValue {
                arithmetic_operator,
                target_slot,
                left_operand,
                right_operand,
            } => known_slot(
                target_slot,
                TypeSet::find_arithmetic_types(
                    arithmetic_operator,
                    self.find_operand_types(left_operand),
                    self.find_operand_types(right_operand),
                ),
            ),
            CodeInstruction::JoinParts { target_slot, .. }
            | CodeInstruction::JoinValues { target_slot, .. }
            | CodeInstruction::LoadPlacePath { target_slot, .. } => {
                known_slot(target_slot, TypeSet::TEXT_TYPE)
            }
            #[cfg(not(nphp_runtime))]
            CodeInstruction::CallExtension {
                target_slot,
                function_index,
                ..
            }
            | CodeInstruction::CallExtensionSlots {
                target_slot,
                function_index,
                ..
            } => known_slot(
                target_slot,
                crate::extension_registry::find_entry(function_index).find_returned_types(),
            ),
            CodeInstruction::CallArray {
                target_slot,
                function_place,
                ..
            } => known_slot(
                target_slot,
                find_array_types(FIRST_ARRAY_FUNCTION - i64::from(function_place)),
            ),
            #[cfg(nphp_runtime)]
            CodeInstruction::CallExtension { target_slot, .. }
            | CodeInstruction::CallExtensionSlots { target_slot, .. } => unknown_slot(target_slot),
            CodeInstruction::StartArray { target_slot, .. }
            | CodeInstruction::SpreadArray { target_slot, .. }
            | CodeInstruction::ListArguments { target_slot, .. }
            | CodeInstruction::AddElement { target_slot, .. }
            | CodeInstruction::SetPlace { target_slot, .. }
            | CodeInstruction::CompactSlot { target_slot, .. }
            | CodeInstruction::ListGlobals { target_slot } => {
                known_slot(target_slot, TypeSet::ARRAY_TYPE)
            }
            // The array, or what was there before it.
            #[cfg(not(nphp_runtime))]
            CodeInstruction::ChangeArray {
                target_slot,
                changed_slot,
                function_place,
                ..
            } if is_written_join(FIRST_ARRAY_FUNCTION - i64::from(function_place))
                || FIRST_ARRAY_FUNCTION - i64::from(function_place) == TAKE_INNER_FUNCTION =>
            {
                second_write = (target_slot != NO_RESULT_SLOT).then_some((
                    target_slot,
                    TypeSet::NULL_TYPE.join_types(TypeSet::BOOLEAN_TYPE),
                ));
                known_slot(changed_slot, TypeSet::MIXED_TYPE)
            }
            // What was no array stopped the script; a reference stays one.
            CodeInstruction::ChangeArray {
                target_slot,
                changed_slot,
                ..
            } => {
                second_write = (target_slot != NO_RESULT_SLOT)
                    .then_some((target_slot, TypeSet::MIXED_TYPE));
                known_slot(changed_slot, self.known_types.find_slot_types(changed_slot))
            }
            CodeInstruction::ReadGlobal { target_slot, .. }
            | CodeInstruction::ReadShared { target_slot, .. } => unknown_slot(target_slot),
            // No step but these reads a variable used with `&`.
            CodeInstruction::WriteShared { .. }
            | CodeInstruction::ShareSlot { .. }
            | CodeInstruction::ShareGlobal { .. }
            | CodeInstruction::BindResult { .. } => None,
            CodeInstruction::ShareSpread {
                array_slot,
                source_slot,
                ..
            } => (source_slot == NO_RESULT_SLOT)
                .then(|| unknown_slot(array_slot))
                .flatten(),
            CodeInstruction::StartSharedWalk { list_slot, .. }
            | CodeInstruction::EndSharedWalk { list_slot } => {
                second_write = unknown_slot(list_slot + 1);
                unknown_slot(list_slot)
            }
            CodeInstruction::StartPlainWalk {
                list_slot,
                plain_slot,
                ..
            }
            | CodeInstruction::TurnPlainWalk {
                list_slot,
                plain_slot,
                ..
            } => {
                second_write = unknown_slot(list_slot);
                unknown_slot(plain_slot)
            }
            CodeInstruction::WalkShared {
                value_slot,
                key_slot,
                ..
            } => {
                second_write =
                    (key_slot != NO_RESULT_SLOT).then_some((key_slot, TypeSet::MIXED_TYPE));
                unknown_slot(value_slot)
            }
            // One of the script's own variables, which only the script's own
            // code has in a slot.
            CodeInstruction::WriteGlobal { .. }
            | CodeInstruction::UnsetGlobal { .. }
            | CodeInstruction::FillGlobal { .. }
                if self.is_compiling_body || self.current_frame_index != 0 =>
            {
                None
            }
            CodeInstruction::FillGlobal { global_slot } => unknown_slot(global_slot),
            CodeInstruction::MoveValue {
                target_slot,
                source_slot,
            } => {
                second_write = unknown_slot(source_slot);
                known_slot(target_slot, self.known_types.find_slot_types(source_slot))
            }
            // The array, then the place of its next element.
            CodeInstruction::StartWalk { list_slot, .. } => {
                second_write = known_slot(list_slot + 1, TypeSet::INTEGER_TYPE);
                known_slot(list_slot, TypeSet::ARRAY_TYPE)
            }
            CodeInstruction::WalkNext {
                value_slot,
                key_slot,
                ..
            } => {
                // Not written when there is no element left.
                second_write =
                    (key_slot != NO_RESULT_SLOT).then_some((key_slot, TypeSet::MIXED_TYPE));
                unknown_slot(value_slot)
            }
            CodeInstruction::CountItems { target_slot, .. }
            | CodeInstruction::RandomInto { target_slot, .. }
            | CodeInstruction::FindFunction { target_slot, .. }
            | CodeInstruction::AskParameter { target_slot, .. }
            | CodeInstruction::CountArguments { target_slot, .. }
            | CodeInstruction::SilenceStart {
                saved_slot: target_slot,
            } => known_slot(target_slot, TypeSet::INTEGER_TYPE),
            CodeInstruction::UseClosure {
                target_slot,
                closure_step,
            } => {
                if let ClosureStep::CreateClosure { first_slot, .. } = closure_step {
                    second_write = unknown_slot(first_slot);
                }
                unknown_slot(target_slot)
            }
            CodeInstruction::CompareValues { target_slot, .. }
            | CodeInstruction::NotValue { target_slot, .. }
            | CodeInstruction::CheckFunction { target_slot, .. } => {
                known_slot(target_slot, TypeSet::BOOLEAN_TYPE)
            }
            CodeInstruction::CastValue {
                cast_kind,
                target_slot,
                ..
            } => known_slot(target_slot, TypeSet::find_cast_types(cast_kind)),
            CodeInstruction::StepSlot { variable_slot, .. } => known_slot(
                variable_slot,
                stepped_types(self.known_types.find_slot_types(variable_slot)),
            ),
            CodeInstruction::StepInto {
                target_slot,
                variable_slot,
                ..
            } => {
                let slot_types = self.known_types.find_slot_types(variable_slot);
                second_write = known_slot(variable_slot, stepped_types(slot_types));
                known_slot(target_slot, slot_types)
            }
            // A string's character is changed in it, and nothing else is a
            // container that stays what it is.
            CodeInstruction::WriteOffset {
                result_slot,
                container_slot,
                ..
            }
            | CodeInstruction::ChangePath {
                result_slot,
                container_slot,
                ..
            } => {
                let container_types = self.known_types.find_slot_types(container_slot);
                second_write = (result_slot != NO_RESULT_SLOT)
                    .then_some((result_slot, TypeSet::MIXED_TYPE));
                known_slot(
                    container_slot,
                    if text_or(TypeSet::ARRAY_TYPE).has_types(container_types) {
                        // An empty string stays one, or stops the script.
                        container_types
                    } else {
                        TypeSet::MIXED_TYPE
                    },
                )
            }
            CodeInstruction::FinishCall {
                function_index,
                target_slot,
                ..
            } => {
                let returned_type = self
                    .called_function_items
                    .get(function_index as usize)
                    .and_then(Option::as_ref)
                    .and_then(|called_function| called_function.returned_type);
                known_slot(
                    target_slot,
                    match returned_type {
                        Some(TypeSet::VOID_TYPE) => TypeSet::NULL_TYPE,
                        // It never gives any.
                        Some(TypeSet::NEVER_TYPE) | None => TypeSet::MIXED_TYPE,
                        Some(returned_type) => returned_type.find_value_types(),
                    },
                )
            }
            CodeInstruction::ReadOffset { target_slot, .. }
            | CodeInstruction::ReadPath { target_slot, .. }
            | CodeInstruction::CallFound { target_slot, .. }
            | CodeInstruction::CallNamed { target_slot, .. }
            // The array whose pointer it moves stays one.
            | CodeInstruction::UsePointer { target_slot, .. }
            | CodeInstruction::ReadByName { target_slot, .. }
            | CodeInstruction::ReadConstant { target_slot, .. }
            | CodeInstruction::ReadArgument { target_slot, .. }
            | CodeInstruction::UnsetSlot {
                variable_slot: target_slot,
                ..
            }
            | CodeInstruction::FillParameter {
                parameter_slot: target_slot,
                ..
            }
            | CodeInstruction::StartDefault {
                parameter_slot: target_slot,
                ..
            } => unknown_slot(target_slot),
            CodeInstruction::IncludeFile { .. }
            | CodeInstruction::IncludePath { .. }
            | CodeInstruction::EvalCode { .. }
            | CodeInstruction::UseScope { .. }
            | CodeInstruction::WriteGlobal { .. }
            | CodeInstruction::UnsetGlobal { .. }
            | CodeInstruction::UnsetByName { .. }
            | CodeInstruction::LinkByName { .. }
            | CodeInstruction::WriteByName { .. } => {
                self.known_types.forget_all();
                return;
            }
        };
        // Any function the script calls, and its error handler, may change
        // the variables of the script's own that it reaches.
        let is_script_scope = !self.is_compiling_body && self.current_frame_index == 0;
        let instruction_index = self.instruction_items.len();
        for (written_slot, slot_types) in [first_write, second_write].into_iter().flatten() {
            let slot_types = if is_script_scope && self.may_change_outside(written_slot) {
                TypeSet::MIXED_TYPE
            } else {
                slot_types
            };
            self.known_types
                .note_slot(instruction_index, written_slot, slot_types);
        }
    }

    /// Whether a copied body may change this variable of the scope it is
    /// copied into, by naming one of the script's own.
    fn may_body_change(&self, inline_body: &InlineBody, variable_slot: u32) -> bool {
        inline_body.changes_globals
            && (self.is_arriving_code
                || self.current_frame_index == 0
                    && inline_body
                        .changed_slots
                        .as_ref()
                        .is_none_or(|changed_slots| changed_slots.contains(&variable_slot)))
    }

    /// Whether the code being compiled runs in the script's own scope.
    fn is_script_scope(&self) -> bool {
        self.current_frame_index == 0 && !self.is_arriving_code
    }

    /// Whether a variable of the script's own scope has a value, in code
    /// of that scope. What a `static` variable keeps is never taken away.
    fn has_surely_value(&self, global_slot: u32) -> bool {
        self.surely_set_slots.contains(&global_slot) || global_slot >= self.static_start
    }

    /// Whether code of another scope may change this slot of the frame 0.
    fn may_change_outside(&self, written_slot: u32) -> bool {
        written_slot < self.outside_end
            && (self.changes_outside
                || written_slot >= self.static_start
                || self.global_slot_items.contains(&written_slot))
    }

    /// A function's own statements, and what stops the script when it ends
    /// with no `return` and has to give a value. `is_copied`: the body is
    /// the one that calls copy.
    fn compile_body(
        &mut self,
        (function_index, function_body): (u32, &FunctionBody),
        is_copied: bool,
    ) {
        self.variable_count = function_body.variable_names.count_names() as u32;
        self.current_file_index = function_body.file_index;
        self.is_compiling_body = true;
        if let Some(read_slots) = &mut self.named_read_slots {
            // The checks of the parameters let go of what they read.
            read_slots.clear();
        }
        self.mark_parameters(function_body.parameter_items.len() as u32);
        for captured_variable in &function_body.captured_items {
            if captured_variable.is_set {
                self.mark_slot_set(captured_variable.variable_slot as u32);
            }
        }
        self.returned_check = function_body
            .returned_type
            .map(|returned_type| (function_index, returned_type, is_copied));
        if is_copied {
            // The parameters have been checked.
            for (parameter_slot, function_parameter) in (0..).zip(&function_body.parameter_items) {
                if let Some(declared_type) = function_parameter.declared_type {
                    self.known_types
                        .note_slot(0, parameter_slot, declared_type.find_value_types());
                }
            }
        }
        if let Some(rest_line) = function_body.rest_line {
            self.collect_rest(
                function_body.parameter_items.len() as u32,
                rest_line,
                function_body.is_rest_reference,
            );
        }
        let mut statement_list = &*function_body.statement_list;
        if is_copied && function_body.gives_reference {
            // Never reached ([`gives_returned_value`]).
            statement_list = &statement_list[..statement_list.len() - 1];
        }
        self.compile_statement_list(statement_list);
        self.is_compiling_body = false;
        self.returned_check = None;
        if let Some(returned_type) = function_body.returned_type
            && returned_type != TypeSet::VOID_TYPE
            && self.is_end_reached()
        {
            self.emit_instruction(
                CodeInstruction::StopReturn {
                    function_index,
                    returned_type,
                },
                create_place(function_body.last_line, [0, 0]),
            );
        }
    }

    /// Whether what follows the last instruction can run: it goes on, or a
    /// jump goes past it.
    fn is_end_reached(&self) -> bool {
        let end_index = self.find_next_index();
        self.instruction_items
            .last()
            .is_none_or(|&last_instruction| !is_path_end(last_instruction))
            || self
                .instruction_items
                .iter()
                .any(|&code_instruction| find_jump_target(code_instruction) == Some(end_index))
    }

    /// The value a `return` gives, once it is of the function's type.
    fn check_returned(&mut self, compiled_value: CompiledValue, line_number: u32) -> CompiledValue {
        let source_operand = compiled_value.value_operand;
        let Some((function_index, type_set, is_copied)) = self.returned_check else {
            return compiled_value;
        };
        if type_set == TypeSet::VOID_TYPE
            || type_set.has_types(TypeSet::MIXED_TYPE)
            || type_set.has_types(self.find_operand_types(source_operand))
                && (compiled_value.read_line == 0
                    || matches!(source_operand, ValueOperand::SlotValue(source_slot)
                        if self.is_type_known(source_slot)))
        {
            return compiled_value;
        }
        if let ValueOperand::ConstantValue(integer_value) = source_operand
            && type_set.has_types(TypeSet::FLOAT_TYPE)
        {
            return CompiledValue {
                value_operand: self.add_constant(ScriptConstant::FloatNumber(integer_value as f64)),
                read_line: 0,
            };
        }
        // A body that is copied reads its parameters where the values the
        // call gives are: they don't change.
        let target_slot = match source_operand {
            ValueOperand::SlotValue(source_slot)
                if source_slot >= self.variable_count || !is_copied =>
            {
                source_slot
            }
            _ => self.allocate_temporary(),
        };
        self.check_type(CheckedType {
            source_operand,
            target_slot,
            type_set,
            strict_rule: StrictRule::create_rule(self.is_strict_file()),
            checked_place: (function_index, RETURNED_VALUE),
            instruction_place: create_place(line_number, [compiled_value.read_line, 0]),
        });
        CompiledValue {
            value_operand: ValueOperand::SlotValue(target_slot),
            read_line: 0,
        }
    }

    /// Whether anything is known of the type of a slot's value, which it
    /// has for sure then.
    fn is_type_known(&self, slot_index: u32) -> bool {
        self.known_types.find_slot_types(slot_index) != TypeSet::MIXED_TYPE
    }

    /// The value of a parameter's default value, when it is written in the
    /// script or worked out from what is.
    fn find_written_default(&mut self, default_value: &ScriptExpression) -> Option<ValueOperand> {
        match self.find_inline_default(default_value) {
            InlineDefault::WrittenValue(default_operand) => Some(default_operand),
            _ => None,
        }
    }

    /// How a call that is copied gets a parameter's default value.
    fn find_inline_default(&mut self, default_value: &ScriptExpression) -> InlineDefault {
        let start_count = self.instruction_items.len();
        let (slot_count, site_count) = (self.slot_count, self.constant_site_count);
        let compiled_value = self.compile_value(default_value);
        let step_count = self.instruction_items.len() - start_count;
        if step_count == 0 && !matches!(compiled_value.value_operand, ValueOperand::SlotValue(_)) {
            return InlineDefault::WrittenValue(compiled_value.value_operand);
        }
        self.instruction_items.truncate(start_count);
        self.place_items.truncate(start_count);
        self.known_types.forget_after(start_count.saturating_sub(1));
        self.slot_count = slot_count;
        self.constant_site_count = site_count;
        if step_count <= MAX_INLINE_SIZE {
            InlineDefault::WorkedOut
        } else {
            InlineDefault::NoValue
        }
    }

    /// A call of the program's function `function_index`, which a call's
    /// steps run: each value is passed as soon as it is worked out, as PHP
    /// does.
    fn compile_call(
        &mut self,
        function_index: u32,
        (argument_items, argument_places, name_items): (
            &[ScriptExpression],
            &ArgumentPlaces,
            &[ArgumentName],
        ),
        line_number: u32,
        target_slot: u32,
    ) {
        self.emit_instruction(
            CodeInstruction::StartCall { function_index },
            create_place(line_number, [0, 0]),
        );
        let first_named = argument_items.len() - name_items.len();
        for (written_index, (argument_value, &argument_index)) in argument_items
            .iter()
            .zip(&argument_places.position_items)
            .enumerate()
        {
            let compiled_value = self.compile_value(argument_value);
            if let Some((failed_index, is_repeated)) = argument_places.failed_name
                && failed_index == written_index
            {
                let argument_name = &name_items[written_index - first_named];
                // A variable with no value warns first.
                if compiled_value.read_line != 0 {
                    let read_slot = self.allocate_temporary();
                    self.emit_instruction(
                        CodeInstruction::CopyValue {
                            target_slot: read_slot,
                            source_operand: compiled_value.value_operand,
                        },
                        create_place(line_number, [compiled_value.read_line, 0]),
                    );
                }
                let name_index = self.find_constant_index(ScriptConstant::TextBytes(
                    argument_name.argument_name.clone().into_bytes(),
                ));
                self.emit_instruction(
                    CodeInstruction::StopName {
                        name_index,
                        is_repeated,
                    },
                    create_place(argument_name.line_number, [0, 0]),
                );
                break;
            }
            self.emit_instruction(
                CodeInstruction::PassArgument {
                    function_index,
                    argument_index,
                    argument_operand: compiled_value.value_operand,
                    is_moved: compiled_value.is_moved(),
                },
                create_place(line_number, [compiled_value.read_line, 0]),
            );
        }
        if let Some(parameter_index) = argument_places.missing_parameter
            && argument_places.failed_name.is_none()
        {
            self.emit_instruction(
                CodeInstruction::StopMissing {
                    function_index,
                    argument_count: argument_places.argument_count,
                    parameter_index,
                },
                create_place(find_last_line(name_items, line_number), [0, 0]),
            );
        }
        let leaves_gap = argument_places.is_complete()
            && self.pass_left_defaults(function_index, argument_places, line_number);
        self.emit_instruction(
            CodeInstruction::FinishCall {
                function_index,
                argument_count: argument_places.argument_count,
                target_slot,
                leaves_gap,
            },
            create_place(line_number, [0, 0]),
        );
    }

    /// The default values written in the script of the parameters a call
    /// with names leaves out before its last value: passed as the values
    /// it gives are, so the call is like any other. The function fills in
    /// the first one that is worked out and those after it, in their
    /// order: when one fails, PHP's stack trace shows no value for the
    /// rest. Gives whether it leaves any.
    fn pass_left_defaults(
        &mut self,
        function_index: u32,
        argument_places: &ArgumentPlaces,
        line_number: u32,
    ) -> bool {
        if argument_places.argument_count as usize == argument_places.position_items.len() {
            return false;
        }
        let mut is_given_items = vec![false; argument_places.argument_count as usize];
        for &parameter_index in &argument_places.position_items {
            is_given_items[parameter_index as usize] = true;
        }
        for (argument_index, _) in is_given_items
            .iter()
            .enumerate()
            .filter(|(_, is_given)| !**is_given)
        {
            let default_value = self.called_function_items[function_index as usize]
                .as_ref()
                .and_then(|called_function| called_function.default_values[argument_index].clone());
            let Some(default_operand) =
                default_value.and_then(|default_value| self.find_written_default(&default_value))
            else {
                return true;
            };
            self.emit_instruction(
                CodeInstruction::PassArgument {
                    function_index,
                    argument_index: argument_index as u32,
                    argument_operand: default_operand,
                    is_moved: false,
                },
                create_place(line_number, [0, 0]),
            );
        }
        false
    }

    /// A call of a function the program names (its index and the name as
    /// the call writes it). When only the run says which body has the name,
    /// the call looks at the switches of a few bodies, one by one, and
    /// calls the one that is on as any other function; the call by name
    /// after them is for the rest: none is on, or code that arrived has it.
    fn compile_program_call(
        &mut self,
        (function_index, written_name): (usize, Option<&str>),
        (argument_items, name_items): (&[ScriptExpression], &[ArgumentName]),
        line_number: u32,
        target_slot: u32,
    ) {
        let call_target = &self.call_target_items[function_index];
        let known_index = call_target.function_index;
        let body_items = call_target.body_items.clone();
        // A function that runs is on, and no other takes its name.
        if let Some(running_function) = self.current_function
            && body_items.contains(&running_function)
        {
            self.compile_known_call(
                running_function,
                (argument_items, name_items),
                line_number,
                target_slot,
            );
            return;
        }
        let Some(looked_name) = self
            .find_looked_name(function_index, written_name)
            .map(String::from)
        else {
            if let [only_body] = body_items[..]
                && self.current_file_index == 0
                && view_copied_body(&self.inline_body_items, only_body as usize).is_some()
            {
                self.emit_instruction(
                    CodeInstruction::CheckDeclared {
                        function_index: only_body,
                    },
                    create_place(line_number, [0, 0]),
                );
            }
            self.compile_known_call(
                known_index,
                (argument_items, name_items),
                line_number,
                target_slot,
            );
            return;
        };
        let start_index = self.instruction_items.len();
        let mut end_jumps = Vec::new();
        if !argument_items.iter().any(is_changing_variables) {
            for body_index in body_items.into_iter().take(MAX_LOOKED_BODIES) {
                if self.instruction_items.len() - start_index > MAX_LOOKED_STEPS {
                    break;
                }
                let guard_index = self.emit_instruction(
                    CodeInstruction::JumpUnlessDeclared {
                        function_index: body_index,
                        target_index: 0,
                    },
                    InstructionPlace::default(),
                );
                let mut branch_start = self.enter_branch();
                self.compile_known_call(
                    body_index,
                    (argument_items, name_items),
                    line_number,
                    target_slot,
                );
                self.leave_branch(&mut branch_start);
                end_jumps.push(self.emit_instruction(
                    CodeInstruction::JumpTo { target_index: 0 },
                    InstructionPlace::default(),
                ));
                let next_index = self.instruction_items.len() as u32;
                self.patch_jump(guard_index, next_index);
            }
        }
        let name_value =
            ScriptExpression::ConstantValue(ScriptConstant::TextBytes(looked_name.into_bytes()));
        self.refuses_outside = self.uses_eval || self.is_arriving_code;
        if name_items.is_empty() {
            let call_expression = ScriptExpression::CallByName {
                name_value: Box::new(name_value),
                argument_items: argument_items.to_vec(),
                argument_lines: Box::default(),
                find_kind: FindKind::VariableCall,
                is_named: false,
                line_number,
            };
            self.compile_into(&call_expression, target_slot);
        } else {
            self.compile_found_call(
                &name_value,
                (argument_items, name_items),
                line_number,
                target_slot,
            );
        }
        let end_index = self.instruction_items.len() as u32;
        for end_jump in end_jumps {
            self.patch_jump(end_jump, end_index);
        }
    }

    /// A call of the program's function `function_index`, whose values may
    /// have names: its body copied here when it can be, else the steps of a
    /// call.
    fn compile_known_call(
        &mut self,
        function_index: u32,
        (argument_items, name_items): (&[ScriptExpression], &[ArgumentName]),
        line_number: u32,
        target_slot: u32,
    ) {
        let argument_places = match &self.called_function_items[function_index as usize] {
            Some(called_function) if !name_items.is_empty() => {
                called_function.place_arguments(argument_items.len(), name_items)
            }
            // With no names, or a function no file declares: the call stops
            // before its values.
            _ => ArgumentPlaces::list_in_order(argument_items.len()),
        };
        if let Some(inline_body) = self.find_copied_body(function_index, &argument_places)
            && (inline_body.first_value_slot.is_none()
                || !argument_items.iter().any(is_changing_variables))
            && (inline_body.shared_parameters.is_empty() || self.gives_plain_slots(argument_items))
        {
            let inline_body = inline_body.clone();
            #[cfg(not(nphp_runtime))]
            if let Some(first_value_slot) = inline_body.first_value_slot {
                self.compile_later_call(
                    (&inline_body, first_value_slot),
                    (argument_items, &argument_places, name_items),
                    line_number,
                    target_slot,
                );
                return;
            }
            self.compile_inline_call(
                &inline_body,
                (argument_items, &argument_places),
                line_number,
                target_slot,
                None,
            );
            return;
        }
        #[cfg(not(nphp_runtime))]
        if name_items.is_empty()
            && let Some(inline_body) =
                self.find_fitting_body(&self.linked_body_items, function_index, &argument_places)
            && argument_items
                .iter()
                .enumerate()
                .all(|(argument_index, argument_value)| {
                    !inline_body.links_parameter(argument_index)
                        || matches!(
                            argument_value,
                            ScriptExpression::ShareVariable { .. }
                                | ScriptExpression::ShareElement { .. }
                        )
                })
        {
            let inline_body = inline_body.clone();
            self.compile_linked_call(
                &inline_body,
                (argument_items, &argument_places),
                line_number,
                target_slot,
            );
            return;
        }
        self.compile_call(
            function_index,
            (argument_items, &argument_places, name_items),
            line_number,
            target_slot,
        );
    }

    /// A call whose copied body has references in its own slots. One that
    /// starts with `global $$name;` is for a name that is none of the
    /// function's: any other name goes to a call, with the values that have
    /// been worked out.
    #[cfg(not(nphp_runtime))]
    fn compile_linked_call(
        &mut self,
        inline_body: &InlineBody,
        (argument_items, argument_places): (&[ScriptExpression], &ArgumentPlaces),
        line_number: u32,
        target_slot: u32,
    ) {
        self.name_guard = None;
        self.compile_inline_call(
            inline_body,
            (argument_items, argument_places),
            line_number,
            target_slot,
            None,
        );
        let Some(mut name_guard) = self.name_guard.take() else {
            return;
        };
        self.leave_branch(&mut name_guard.branch_start);
        let end_jump = self.emit_instruction(
            CodeInstruction::JumpTo { target_index: 0 },
            InstructionPlace::default(),
        );
        self.patch_jump_here(name_guard.guard_jump);
        let function_index = inline_body.function_index;
        let call_place = create_place(line_number, [0, 0]);
        self.emit_instruction(CodeInstruction::StartCall { function_index }, call_place);
        let argument_count = name_guard.value_items.len() as u32;
        for (argument_index, (argument_operand, is_moved)) in (0..).zip(name_guard.value_items) {
            self.emit_instruction(
                CodeInstruction::PassArgument {
                    function_index,
                    argument_index,
                    argument_operand,
                    is_moved,
                },
                call_place,
            );
        }
        self.emit_instruction(
            CodeInstruction::FinishCall {
                function_index,
                argument_count,
                target_slot,
                leaves_gap: false,
            },
            call_place,
        );
        self.leave_branch(&mut name_guard.branch_start);
        self.given_variable = None;
        self.patch_jump_here(end_jump);
    }

    /// The start of a copy whose body starts with `global $$name;`: the
    /// link, and the jump for a name it isn't for.
    #[cfg(not(nphp_runtime))]
    fn link_copied_name<'value>(
        &mut self,
        inline_body: &InlineBody,
        (slot_offset, parameter_operands): (u32, &[ValueOperand]),
        value_operands: impl Iterator<Item = &'value ValueOperand>,
    ) {
        let Some(name_link) = inline_body
            .linked_body
            .as_ref()
            .and_then(|linked_body| linked_body.name_link)
        else {
            return;
        };
        let checked_slot = self.allocate_temporary();
        self.emit_instruction(
            CodeInstruction::LinkByName {
                linked_slot: slot_offset + name_link.linked_slot,
                name_operand: parameter_operands[name_link.name_slot as usize],
                frame_index: GLOBAL_FRAME,
                is_stored: false,
                checked_slot,
                own_frame: name_link.own_frame,
            },
            create_place(name_link.line_number, [0, 0]),
        );
        let guard_jump = self.emit_instruction(
            CodeInstruction::JumpIfValue {
                condition_operand: ValueOperand::SlotValue(checked_slot),
                jump_when: false,
                target_index: 0,
            },
            InstructionPlace::default(),
        );
        self.name_guard = Some(NameGuard {
            guard_jump,
            branch_start: self.enter_branch(),
            value_items: value_operands
                .map(|&value_operand| {
                    let is_moved = matches!(value_operand, ValueOperand::SlotValue(value_slot)
                        if value_slot >= slot_offset);
                    (value_operand, is_moved)
                })
                .collect(),
        });
    }

    /// The body that a call of a function copies here, when the call gives it
    /// the values it needs.
    fn find_copied_body(
        &self,
        function_index: u32,
        argument_places: &ArgumentPlaces,
    ) -> Option<&InlineBody> {
        self.find_fitting_body(&self.inline_body_items, function_index, argument_places)
    }

    fn find_fitting_body<'body>(
        &self,
        body_items: &'body [Option<InlineBody>],
        function_index: u32,
        argument_places: &ArgumentPlaces,
    ) -> Option<&'body InlineBody> {
        let inline_body = view_copied_body(body_items, function_index as usize)?;
        (self.current_file_index == 0
            && argument_places.is_complete()
            && inline_body.has_defaults_for(argument_places)
            && inline_body.rule_file_index.is_none_or(|file_index| {
                self.strict_file_items.get(file_index) == self.strict_file_items.first()
            })
            && self.count_checked_parameters(function_index) <= MAX_COPIED_CHECKS)
            .then_some(inline_body)
    }

    /// A call of a function whose `static` variables get first values that
    /// are worked out: made until they have them, then copied.
    #[cfg(not(nphp_runtime))]
    fn compile_later_call(
        &mut self,
        (inline_body, first_value_slot): (&InlineBody, u32),
        (argument_items, argument_places, name_items): (
            &[ScriptExpression],
            &ArgumentPlaces,
            &[ArgumentName],
        ),
        line_number: u32,
        target_slot: u32,
    ) {
        let known_jump = if self.is_script_scope() {
            self.emit_instruction(
                CodeInstruction::JumpIfPresent {
                    checked_slot: first_value_slot,
                    jump_when: true,
                    target_index: 0,
                },
                InstructionPlace::default(),
            )
        } else {
            self.emit_known_jump(first_value_slot)
        };
        let mut branch_start = self.enter_branch();
        self.compile_call(
            inline_body.function_index,
            (argument_items, argument_places, name_items),
            line_number,
            target_slot,
        );
        self.leave_branch(&mut branch_start);
        let end_jump = self.emit_instruction(
            CodeInstruction::JumpTo { target_index: 0 },
            InstructionPlace::default(),
        );
        self.patch_jump_here(known_jump);
        self.compile_inline_call(
            inline_body,
            (argument_items, argument_places),
            line_number,
            target_slot,
            None,
        );
        self.leave_branch(&mut branch_start);
        self.given_variable = None;
        self.patch_jump_here(end_jump);
    }

    /// Whether a call of the function at `function_index` is copied when it
    /// gives this many values, none by name, and its variables by reference
    /// have none.
    fn copies_sharing_call(&self, function_index: usize, argument_count: usize) -> bool {
        let call_target = &self.call_target_items[function_index];
        let inline_body =
            view_copied_body(&self.inline_body_items, call_target.function_index as usize);
        call_target.is_on_from_start
            && inline_body.is_some_and(|inline_body| {
                inline_body.has_defaults_for(&ArgumentPlaces::list_in_order(argument_count))
                    && inline_body.rule_file_index.is_none_or(|file_index| {
                        self.strict_file_items.get(file_index) == self.strict_file_items.first()
                    })
            })
            && self.count_checked_parameters(call_target.function_index) <= MAX_COPIED_CHECKS
    }

    /// Whether each variable a call gives by reference needs none
    /// ([`crate::shared_variables::SharedScope::settle_calls`]).
    fn gives_plain_slots(&self, argument_items: &[ScriptExpression]) -> bool {
        list_given_slots(argument_items).is_some_and(|given_slots| {
            !given_slots
                .into_iter()
                .any(|given_slot| self.is_shared_slot(given_slot))
        })
    }

    /// A variable a copied call uses by reference: `null` when it has no
    /// value, with no warning.
    fn fill_given_variable(&mut self, variable_slot: u32) {
        if self.surely_set_slots.contains(&variable_slot) {
            return;
        }
        let present_jump = self.emit_instruction(
            CodeInstruction::JumpIfPresent {
                checked_slot: variable_slot,
                jump_when: true,
                target_index: 0,
            },
            InstructionPlace::default(),
        );
        let null_operand = self.add_constant(ScriptConstant::NullValue);
        self.emit_instruction(
            CodeInstruction::CopyValue {
                target_slot: variable_slot,
                source_operand: null_operand,
            },
            InstructionPlace::default(),
        );
        self.patch_jump_here(present_jump);
        self.mark_slot_set(variable_slot);
    }

    /// A call whose last values have names. The parameters of the program's
    /// own function are known now; those of a function found when the call
    /// runs, or that code from `eval` may declare, then.
    fn compile_named_call(&mut self, named_call: &NamedCall, target_slot: u32) {
        let NamedCall {
            call_expression,
            name_items,
        } = named_call;
        match call_expression {
            ScriptExpression::CallFunction {
                function_index,
                written_name,
                argument_items,
                line_number,
                ..
            } => self.compile_program_call(
                (*function_index, written_name.as_deref()),
                (argument_items, name_items),
                *line_number,
                target_slot,
            ),
            ScriptExpression::CallByName {
                name_value,
                argument_items,
                line_number,
                ..
            } => self.compile_found_call(
                name_value,
                (argument_items, name_items),
                *line_number,
                target_slot,
            ),
            _ => unreachable!("the expression is not a call"),
        }
    }

    /// A call by name whose last values have names: each name is looked
    /// for once its value is worked out, as PHP does.
    fn compile_found_call(
        &mut self,
        name_value: &ScriptExpression,
        (argument_items, name_items): (&[ScriptExpression], &[ArgumentName]),
        line_number: u32,
        target_slot: u32,
    ) {
        #[cfg(not(nphp_runtime))]
        if let Some(function_index) = find_extension_function(name_value)
            && let Some(place_items) =
                place_extension_names(function_index, argument_items.len(), name_items)
        {
            self.compile_extension_slots(
                function_index,
                (argument_items, &place_items),
                line_number,
                target_slot,
            );
            return;
        }
        let own_number = find_own_number(name_value);
        self.note_own_call(own_number, argument_items, true);
        if own_number == Some(USER_CALL_FUNCTION)
            && self.copy_user_call(argument_items, name_items, line_number, target_slot)
        {
            return;
        }
        if let Some(scope_use) = own_number.and_then(ScopeUse::find_use)
            && self.compile_named_scope(
                scope_use,
                (argument_items, name_items),
                (line_number, target_slot),
            )
        {
            return;
        }
        if let Some(function_number) = own_number.filter(|&number| is_changing_function(number))
            && self.compile_named_change(
                function_number,
                (argument_items, name_items),
                (line_number, target_slot),
            )
        {
            return;
        }
        let callee_slot = self.compile_callee(
            name_value,
            FindKind::VariableCall,
            line_number,
            None,
            argument_items,
        );
        let positional_count = argument_items.len() - name_items.len();
        let known_jumps = if own_number.is_none() {
            self.compile_likely_calls(
                callee_slot,
                (argument_items, name_items),
                line_number,
                target_slot,
            )
        } else {
            Vec::new()
        };
        let named_index = self.named_call_items.len() as u32;
        self.named_call_items.push(NamedArguments {
            positional_count: positional_count as u32,
            argument_names: name_items
                .iter()
                .map(|argument_name| argument_name.argument_name.clone())
                .collect(),
        });
        let last_line = find_last_line(name_items, line_number);
        let argument_slot = self.slot_count;
        for _ in argument_items {
            self.allocate_temporary();
        }
        for (argument_index, argument_value) in argument_items.iter().enumerate() {
            self.compile_found_value(
                argument_value,
                (argument_slot + argument_index as u32, callee_slot),
            );
            if let Some(name_index) = argument_index.checked_sub(positional_count)
                && !own_number.is_some_and(|own_number| {
                    is_own_name_right(own_number, positional_count, name_items, name_index)
                })
            {
                self.emit_instruction(
                    CodeInstruction::CheckName {
                        callee_slot,
                        named_index,
                        name_index: name_index as u32,
                    },
                    create_place(name_items[name_index].line_number, [0, 0]),
                );
            }
        }
        // An array is counted here; the call is for PHP's error, whose
        // stack trace shows it.
        let count_jump = (matches!(own_number, Some(COUNT_FUNCTION | SIZE_FUNCTION))
            && argument_items.len() == 1
            && is_own_name_right(COUNT_FUNCTION, positional_count, name_items, 0))
        .then(|| {
            let guard_index = self.emit_instruction(
                CodeInstruction::JumpUnlessArray {
                    checked_slot: argument_slot,
                    target_index: 0,
                },
                InstructionPlace::default(),
            );
            self.emit_instruction(
                CodeInstruction::CountItems {
                    target_slot,
                    source_operand: ValueOperand::SlotValue(argument_slot),
                    is_size_name: own_number == Some(SIZE_FUNCTION),
                    is_moved: true,
                },
                create_place(line_number, [0, 0]),
            );
            let end_jump = self.emit_instruction(
                CodeInstruction::JumpTo { target_index: 0 },
                InstructionPlace::default(),
            );
            let call_index = self.instruction_items.len() as u32;
            self.patch_jump(guard_index, call_index);
            end_jump
        });
        let array_jump = own_number
            .is_none_or(|own_number| own_number == ARRAY_CALL_FUNCTION)
            .then(|| find_array_places(positional_count, name_items))
            .flatten()
            .map(|value_places| {
                self.compile_array_call(
                    callee_slot,
                    value_places.map(|value_place| argument_slot + value_place),
                    line_number,
                    target_slot,
                )
            });
        self.emit_instruction(
            CodeInstruction::CallNamed {
                target_slot,
                callee_slot,
                argument_slot,
                named_index,
            },
            // PHP looks for a value left out once it has the last one.
            create_place(line_number, [last_line, 0]),
        );
        self.release_shared_values(argument_items, argument_slot);
        let end_index = self.instruction_items.len() as u32;
        for end_jump in known_jumps.into_iter().chain(count_jump).chain(array_jump) {
            self.patch_jump(end_jump, end_index);
        }
    }

    /// `$function_name(args: $values, callback: $name)`, when the function
    /// is `call_user_func_array`: its two values, in the slots
    /// `value_slots`, in PHP's order, and the call as one with no names,
    /// which PHP makes itself. Gives the jump to the call's end.
    fn compile_array_call(
        &mut self,
        callee_slot: u32,
        value_slots: [u32; 2],
        line_number: u32,
        target_slot: u32,
    ) -> usize {
        let guard_index = self.emit_instruction(
            CodeInstruction::JumpIfCompare {
                comparison_operator: ComparisonOperator::IsIdentical,
                jump_when: false,
                left_operand: ValueOperand::SlotValue(callee_slot),
                right_operand: ValueOperand::ConstantValue(ARRAY_CALL_FUNCTION),
                target_index: 0,
            },
            InstructionPlace::default(),
        );
        let mut branch_start = self.enter_branch();
        let argument_slot = self.slot_count;
        for value_slot in value_slots {
            let ordered_slot = self.allocate_temporary();
            self.emit_instruction(
                CodeInstruction::CopyValue {
                    target_slot: ordered_slot,
                    source_operand: ValueOperand::SlotValue(value_slot),
                },
                InstructionPlace::default(),
            );
        }
        self.emit_instruction(
            CodeInstruction::CallFound {
                target_slot,
                callee_slot,
                argument_slot,
                argument_count: value_slots.len() as u32,
            },
            create_place(line_number, [0, 0]),
        );
        self.leave_branch(&mut branch_start);
        let end_jump = self.emit_instruction(
            CodeInstruction::JumpTo { target_index: 0 },
            InstructionPlace::default(),
        );
        let next_index = self.instruction_items.len() as u32;
        self.patch_jump(guard_index, next_index);
        end_jump
    }

    /// `extract(flags: EXTR_SKIP, array: $given)`: a call of `compact`,
    /// `extract` or `get_defined_vars` whose names each give one of its
    /// parameters its value. The values are worked out in the order they
    /// are written, each where its parameter is, and those left out before
    /// one that is given have PHP's own. `false`, with nothing emitted,
    /// for a call PHP stops: the call by its names reports it.
    fn compile_named_scope(
        &mut self,
        scope_use: ScopeUse,
        (argument_items, name_items): (&[ScriptExpression], &[ArgumentName]),
        (line_number, target_slot): (u32, u32),
    ) -> bool {
        let Some((place_items, default_items)) =
            place_named_values(scope_use.find_function(), argument_items, name_items)
        else {
            return false;
        };
        let argument_slot = self.slot_count;
        for _ in &place_items {
            self.allocate_temporary();
        }
        for (argument_index, argument_value) in argument_items.iter().enumerate() {
            let parameter_index = place_items
                .iter()
                .position(|value_place| *value_place == Some(argument_index))
                .expect("each value has its parameter");
            self.compile_into(argument_value, argument_slot + parameter_index as u32);
        }
        for (parameter_index, default_value) in &default_items {
            self.compile_into(default_value, argument_slot + *parameter_index as u32);
        }
        self.emit_instruction(
            CodeInstruction::UseScope {
                target_slot,
                scope_use,
                argument_slot,
                argument_count: place_items.len() as u32,
                frame_index: self.current_frame_index,
            },
            create_place(line_number, [0, 0]),
        );
        for parameter_index in 0..place_items.len() as u32 {
            self.release_temporary(argument_slot + parameter_index);
        }
        true
    }

    /// `array_splice(offset: 1, array: $list)`: as
    /// [`Self::compile_named_scope`], of a function that changes the array
    /// of a variable.
    fn compile_named_change(
        &mut self,
        function_number: i64,
        (argument_items, name_items): (&[ScriptExpression], &[ArgumentName]),
        (line_number, target_slot): (u32, u32),
    ) -> bool {
        let Some((place_items, default_items)) =
            place_named_values(function_number, argument_items, name_items)
        else {
            return false;
        };
        let argument_slot = self.slot_count;
        for _ in 1..place_items.len() {
            self.allocate_temporary();
        }
        let find_value_slot = |parameter_index: usize| argument_slot + parameter_index as u32 - 1;
        let mut found_change = None;
        for (argument_index, argument_value) in argument_items.iter().enumerate() {
            let parameter_index = place_items
                .iter()
                .position(|value_place| *value_place == Some(argument_index))
                .expect("each value has its parameter");
            if parameter_index > 0 {
                self.compile_into(argument_value, find_value_slot(parameter_index));
                continue;
            }
            found_change = self.find_changed_place(argument_value, function_number, line_number);
            if found_change.is_none() {
                return true;
            }
        }
        for (parameter_index, default_value) in &default_items {
            self.compile_into(default_value, find_value_slot(*parameter_index));
        }
        let call_bits = if self.is_strict_file() {
            STRICT_CALL_BIT
        } else {
            0
        };
        self.emit_array_change(
            (function_number, call_bits),
            found_change.expect("the array has no default value"),
            (argument_slot, place_items.len() as u32 - 1),
            (line_number, target_slot),
        );
        true
    }

    /// `call_user_func('name', size: 1)`, whose function the script names:
    /// that function's body copied here, when it can be and no other
    /// function can have the name. The body must
    /// leave the values as they are, since a stack trace shows them twice:
    /// as the function has them and as `call_user_func` got them.
    fn copy_user_call(
        &mut self,
        argument_items: &[ScriptExpression],
        name_items: &[ArgumentName],
        line_number: u32,
        target_slot: u32,
    ) -> bool {
        let Some((
            ScriptExpression::ConstantValue(ScriptConstant::TextBytes(callback_name)),
            value_items,
        )) = argument_items.split_first()
        else {
            return false;
        };
        if self.current_file_index != 0 || value_items.len() < name_items.len() {
            return false;
        }
        let Some(first_name) = name_items.first() else {
            return false;
        };
        let searched_name = callback_name.strip_prefix(b"\\").unwrap_or(callback_name);
        let Some(inline_body) = self
            .parameter_function_map
            .get_or_insert_with(|| list_parameter_functions(&self.called_function_items))
            .get(&first_name.argument_name)
            .into_iter()
            .flatten()
            .take(MAX_NAMED_FUNCTIONS)
            .filter_map(|&function_index| {
                view_copied_body(&self.inline_body_items, function_index as usize)
                    .filter(|inline_body| inline_body.first_value_slot.is_none())
            })
            .find(|inline_body| {
                inline_body
                    .function_name
                    .as_bytes()
                    .eq_ignore_ascii_case(searched_name)
            })
        else {
            return false;
        };
        let Some(called_function) =
            &self.called_function_items[inline_body.function_index as usize]
        else {
            return false;
        };
        // `call_user_func` converts values as a file without `strict_types`
        // does, whatever the script's says, and an error of a type names no
        // place it was called in: no value may need a check.
        let argument_places = called_function.place_arguments(value_items.len(), name_items);
        if self.count_checked_parameters(inline_body.function_index) != 0
            && !self.are_surely_fitting(inline_body, (value_items, &argument_places))
        {
            return false;
        }
        if !called_function.is_on_from_start
            || !argument_places.is_complete()
            || !inline_body.has_defaults_for(&argument_places)
            || argument_places
                .position_items
                .iter()
                .any(|&parameter_index| {
                    inline_body.written_parameter_items[parameter_index as usize]
                })
        {
            return false;
        }
        let inline_body = inline_body.clone();
        let positional_count = value_items.len() - name_items.len();
        let user_call = UserCall {
            callback_name: callback_name.clone(),
            value_items: argument_places
                .position_items
                .iter()
                .enumerate()
                .map(|(value_index, &parameter_index)| {
                    let argument_name = value_index
                        .checked_sub(positional_count)
                        .map(|name_index| name_items[name_index].argument_name.clone());
                    (parameter_index, argument_name.unwrap_or_default())
                })
                .collect(),
        };
        self.compile_inline_call(
            &inline_body,
            (value_items, &argument_places),
            line_number,
            target_slot,
            Some(Box::new(user_call)),
        );
        true
    }

    /// `$name(...)`, where the value is most likely one of a few functions
    /// of the program: each has a copy of its body here, which runs when it
    /// is the one the value holds. `None` when no body can be one, and then
    /// nothing is compiled.
    #[cfg(not(nphp_runtime))]
    fn compile_value_calls(
        &mut self,
        name_value: &ScriptExpression,
        argument_items: &[ScriptExpression],
        line_number: u32,
        target_slot: u32,
    ) -> Option<ValueCall> {
        if self.is_general_call || self.current_file_index != 0 {
            return None;
        }
        let mut likely_items = self
            .closure_sources
            .as_ref()?
            .list_likely(self.source_scope, name_value);
        if likely_items.is_empty() {
            return None;
        }
        if self.inline_body_items.is_empty() {
            self.lacks_bodies = true;
            return None;
        }
        let argument_places = ArgumentPlaces::list_in_order(argument_items.len());
        likely_items.retain(|&function_index| {
            self.find_copied_body(function_index, &argument_places)
                .is_some_and(|inline_body| {
                    inline_body.first_value_slot.is_none()
                        && inline_body.shared_parameters.is_empty()
                })
        });
        if likely_items.is_empty() {
            return None;
        }
        // The values as a function takes them that has no `&$name`.
        let plain_items: Vec<ScriptExpression> = argument_items
            .iter()
            .map(|argument_value| match argument_value {
                ScriptExpression::ShareFound(found_argument) => {
                    found_argument.argument_value.clone()
                }
                plain_value => plain_value.clone(),
            })
            .collect();
        let name_compiled = self.compile_value(name_value);
        let ValueOperand::SlotValue(closure_slot) = name_compiled.value_operand else {
            return Some(ValueCall {
                name_compiled,
                end_jumps: Vec::new(),
            });
        };
        let is_temporary = name_compiled.is_moved() && closure_slot >= self.variable_count;
        let start_index = self.instruction_items.len();
        let mut end_jumps = Vec::new();
        // The calls in the values are copied for one function only.
        let is_only_one = likely_items.len() == 1;
        for function_index in likely_items {
            if self.instruction_items.len() - start_index > MAX_LOOKED_STEPS {
                break;
            }
            let Some(inline_body) =
                view_copied_body(&self.inline_body_items, function_index as usize)
            else {
                continue;
            };
            let inline_body = inline_body.clone();
            let is_named = self.called_function_items[function_index as usize]
                .as_ref()
                .is_some_and(|called_function| !called_function.is_unnamed);
            let guard_index = self.emit_instruction(
                CodeInstruction::JumpUnlessClosure {
                    checked_slot: closure_slot,
                    function_index,
                    is_named,
                    target_index: 0,
                },
                InstructionPlace::default(),
            );
            let mut branch_start = self.enter_branch();
            self.is_general_call = !is_only_one;
            self.taken_closure = Some(closure_slot);
            self.compile_inline_call(
                &inline_body,
                (&plain_items, &argument_places),
                line_number,
                target_slot,
                None,
            );
            self.is_general_call = false;
            if is_temporary {
                self.release_temporary(closure_slot);
            }
            self.leave_branch(&mut branch_start);
            self.given_variable = None;
            end_jumps.push(self.emit_jump());
            self.patch_jump_here(guard_index);
        }
        Some(ValueCall {
            name_compiled,
            end_jumps,
        })
    }

    /// The rest of a call that [`Self::compile_value_calls`] started: that
    /// of a value that is another function, found as any is.
    #[cfg(not(nphp_runtime))]
    fn compile_general_call(
        &mut self,
        value_call: ValueCall,
        argument_items: &[ScriptExpression],
        line_number: u32,
        target_slot: u32,
    ) {
        let ValueCall {
            name_compiled,
            end_jumps,
        } = value_call;
        self.may_limit_time = true;
        self.is_general_call = true;
        let start_index = self.instruction_items.len();
        let mut branch_start = self.enter_branch();
        let callee_slot = self.allocate_temporary();
        let name_compiled = if self.is_name_changing(argument_items) {
            self.keep_called_value(name_compiled)
        } else {
            name_compiled
        };
        self.emit_instruction(
            CodeInstruction::FindFunction {
                target_slot: callee_slot,
                name_operand: name_compiled.value_operand,
                find_kind: FindKind::VariableCall,
            },
            create_place(line_number, [name_compiled.read_line, 0]),
        );
        self.refuse_found_callers(callee_slot, line_number);
        let argument_slot = self.slot_count;
        for _ in argument_items {
            self.allocate_temporary();
        }
        for (value_slot, argument_value) in (argument_slot..).zip(argument_items) {
            self.compile_found_value(argument_value, (value_slot, callee_slot));
        }
        self.emit_instruction(
            CodeInstruction::CallFound {
                target_slot,
                callee_slot,
                argument_slot,
                argument_count: argument_items.len() as u32,
            },
            create_place(line_number, [0, 0]),
        );
        self.leave_branch(&mut branch_start);
        self.is_general_call = false;
        self.general_count += self.instruction_items.len() - start_index;
        for end_jump in end_jumps {
            self.patch_jump_here(end_jump);
        }
    }

    /// [`Self::copy_taken_values`] of a call that waited for the steps of
    /// its copy: a value that none of them reads, and that is not what the
    /// call gives, is left where it is.
    #[cfg(not(nphp_runtime))]
    fn take_waiting_values(
        &mut self,
        inline_body: &InlineBody,
        (copied_items, return_operand): (&[CopiedStep], Option<ValueOperand>),
        slot_offset: u32,
        released_slots: &mut Vec<u32>,
    ) {
        if let Some(closure_slot) = self.waiting_closure.take() {
            let is_wanted = |taken_value: &TakenValue| {
                let own_slot = slot_offset + taken_value.variable_slot;
                taken_value.is_reference
                    || return_operand == Some(ValueOperand::SlotValue(own_slot))
                    || crate::settled_paths::may_use_slot(copied_items, own_slot)
            };
            self.copy_taken_values(inline_body, closure_slot, slot_offset, is_wanted);
            // The slot of one that is left there holds nothing.
            for taken_value in &inline_body.taken_items {
                if !is_wanted(taken_value) {
                    let own_slot = slot_offset + taken_value.variable_slot;
                    released_slots.retain(|&released_slot| released_slot != own_slot);
                }
            }
        }
    }

    /// Gives the variables of a closure's function that is copied at
    /// `slot_offset` what the closure in `closure_slot` has for them. No
    /// value of the call is worked out yet: from here on the closure may
    /// go.
    #[cfg(not(nphp_runtime))]
    fn copy_taken_values(
        &mut self,
        inline_body: &InlineBody,
        closure_slot: u32,
        slot_offset: u32,
        is_wanted: impl Fn(&TakenValue) -> bool,
    ) {
        for taken_value in &inline_body.taken_items {
            if !is_wanted(taken_value) {
                continue;
            }
            self.emit_closure_step(
                slot_offset + taken_value.variable_slot,
                ClosureStep::CopyTaken {
                    closure_slot,
                    value_index: taken_value.value_index,
                },
                0,
            );
        }
    }

    /// Whether each parameter with a type surely gets a value of it from
    /// these values of a call, or from its default value.
    fn are_surely_fitting(
        &self,
        inline_body: &InlineBody,
        (value_items, argument_places): (&[ScriptExpression], &ArgumentPlaces),
    ) -> bool {
        if value_items.iter().any(is_changing_variables) {
            return false;
        }
        (0..inline_body.parameter_count as usize).all(|parameter_index| {
            let Some(type_set) =
                self.find_checked_type((inline_body.function_index, parameter_index))
            else {
                return true;
            };
            let given_value = argument_places
                .position_items
                .iter()
                .position(|&position_index| position_index as usize == parameter_index)
                .and_then(|value_index| value_items.get(value_index));
            let value_types = match given_value {
                Some(ScriptExpression::ConstantValue(script_constant)) => {
                    TypeSet::find_value_type(view_constant(script_constant))
                }
                Some(&ScriptExpression::VariableRead { variable_slot, .. }) => {
                    self.known_types.find_slot_types(variable_slot as u32)
                }
                Some(_) => TypeSet::MIXED_TYPE,
                None => match inline_body.default_items.get(parameter_index) {
                    Some(&InlineDefault::WrittenValue(default_operand)) => {
                        self.find_operand_types(default_operand)
                    }
                    _ => TypeSet::MIXED_TYPE,
                },
            };
            type_set.has_types(value_types)
        })
    }

    /// The calls of the functions that the call by name found in
    /// `callee_slot` may call: those of the program with a parameter for
    /// each of its names, when they are few. Each runs as any call of that
    /// function when it is the one found. Gives the jumps to the call's end.
    fn compile_likely_calls(
        &mut self,
        callee_slot: u32,
        (argument_items, name_items): (&[ScriptExpression], &[ArgumentName]),
        line_number: u32,
        target_slot: u32,
    ) -> Vec<usize> {
        let mut end_jumps = Vec::new();
        if argument_items.iter().any(is_changing_variables) {
            return end_jumps;
        }
        let Some(first_name) = name_items.first() else {
            return end_jumps;
        };
        let named_items = self
            .parameter_function_map
            .get_or_insert_with(|| list_parameter_functions(&self.called_function_items))
            .get(&first_name.argument_name)
            .map_or(&[][..], Vec::as_slice);
        if named_items.len() > MAX_NAMED_FUNCTIONS {
            return end_jumps;
        }
        let likely_items: Vec<u32> = named_items
            .iter()
            .copied()
            .filter(|&function_index| {
                self.called_function_items[function_index as usize]
                    .as_ref()
                    .is_some_and(|called_function| {
                        called_function
                            .place_arguments(argument_items.len(), name_items)
                            .is_complete()
                    })
            })
            .take(MAX_LOOKED_BODIES + 1)
            .collect();
        if likely_items.len() > MAX_LOOKED_BODIES {
            return end_jumps;
        }
        let start_index = self.instruction_items.len();
        for function_index in likely_items {
            if self.instruction_items.len() - start_index > MAX_LOOKED_STEPS {
                break;
            }
            let guard_index = self.emit_instruction(
                CodeInstruction::JumpIfCompare {
                    comparison_operator: ComparisonOperator::IsIdentical,
                    jump_when: false,
                    left_operand: ValueOperand::SlotValue(callee_slot),
                    right_operand: ValueOperand::ConstantValue(i64::from(function_index)),
                    target_index: 0,
                },
                InstructionPlace::default(),
            );
            let mut branch_start = self.enter_branch();
            self.compile_known_call(
                function_index,
                (argument_items, name_items),
                line_number,
                target_slot,
            );
            self.leave_branch(&mut branch_start);
            end_jumps.push(self.emit_instruction(
                CodeInstruction::JumpTo { target_index: 0 },
                InstructionPlace::default(),
            ));
            let next_index = self.instruction_items.len() as u32;
            self.patch_jump(guard_index, next_index);
        }
        end_jumps
    }

    /// The values of a call that looks at them where they are, worked out
    /// in their order.
    /// A variable is copied when something after it could change it, or
    /// give a warning before its own: not when the call reads its values
    /// late (`reads_late`), as an operator does.
    fn compile_call_operands(
        &mut self,
        argument_items: &[ScriptExpression],
        line_number: u32,
        reads_late: bool,
    ) -> CallOperands {
        let mut call_operands = self.start_call_operands();
        for (argument_index, argument_value) in argument_items.iter().enumerate() {
            let are_rest_plain = reads_late
                || argument_items[argument_index + 1..]
                    .iter()
                    .all(|later_value| {
                        matches!(
                            later_value,
                            ScriptExpression::VariableRead { .. }
                                | ScriptExpression::ConstantValue(_)
                        )
                    });
            let late_compiled = match reads_late {
                true => self.compile_late(argument_value, false),
                false => None,
            };
            let argument_compiled = match late_compiled {
                Some(late_compiled) => late_compiled,
                None => self.compile_value(argument_value),
            };
            self.add_call_operand(
                &mut call_operands,
                argument_compiled,
                are_rest_plain,
                line_number,
            );
        }
        call_operands
    }

    fn start_call_operands(&self) -> CallOperands {
        CallOperands {
            argument_items: [PartOperand::NO_PART; SHORT_ARGUMENT_COUNT],
            argument_count: 0,
            operand_lines: [0; 2],
            call_bits: if self.is_strict_file() {
                STRICT_CALL_BIT
            } else {
                0
            },
        }
    }

    /// Adds the next value of a call: a variable is read by the call
    /// itself (`stays_variable`), or copied here.
    fn add_call_operand(
        &mut self,
        call_operands: &mut CallOperands,
        mut argument_compiled: CompiledValue,
        stays_variable: bool,
        line_number: u32,
    ) {
        let argument_index = usize::from(call_operands.argument_count);
        call_operands.argument_count += 1;
        let read_line = argument_compiled.read_line;
        let is_variable = matches!(
            argument_compiled.value_operand,
            ValueOperand::SlotValue(slot_index) if slot_index < self.variable_count
        ) || read_line > 0;
        let has_line = argument_index < call_operands.operand_lines.len()
            || read_line == 0
            || read_line == line_number;
        if is_variable && !(stays_variable && has_line) {
            argument_compiled = self.copy_read_value(argument_compiled, read_line);
        }
        if argument_compiled.is_moved() {
            call_operands.call_bits |= 1 << argument_index;
        }
        if let Some(operand_line) = call_operands.operand_lines.get_mut(argument_index) {
            *operand_line = argument_compiled.read_line;
        }
        call_operands.argument_items[argument_index] =
            PartOperand::create_part(match argument_compiled.value_operand {
                ValueOperand::ConstantValue(integer_value) => ValueOperand::ConstantItem(
                    self.find_constant_index(ScriptConstant::IntegerNumber(integer_value)),
                ),
                value_operand => value_operand,
            })
            .expect("a whole number is a constant item");
    }

    /// A call of a function on arrays that the script names, with as many
    /// values as it takes.
    fn compile_array_function(
        &mut self,
        function_number: i64,
        argument_items: &[ScriptExpression],
        line_number: u32,
        target_slot: u32,
    ) {
        #[cfg(not(nphp_runtime))]
        if self.compile_written_join(function_number, argument_items, line_number, target_slot) {
            return;
        }
        if matches!(
            find_part_number(function_number),
            JOIN_ITEMS_FUNCTION | JOIN_ITEMS_ALIAS_FUNCTION
        ) && let Some((mut join_instruction, join_place)) =
            self.join_written_list(argument_items, line_number)
        {
            join_instruction.set_target(target_slot);
            self.emit_instruction(join_instruction, join_place);
            return;
        }
        let is_joined = match argument_items.first() {
            Some(ScriptExpression::ConstantValue(ScriptConstant::TextBytes(format_bytes))) => {
                is_joined_format(function_number, format_bytes, argument_items.len())
            }
            _ => false,
        };
        let reads_late = reads_values_late(function_number);
        let mut call_operands =
            self.compile_call_operands(argument_items, line_number, is_joined || reads_late);
        if is_joined {
            // The join reads them now, in their order.
            let late_items = call_operands.argument_items.map(|part_operand| {
                part_operand
                    .find_operand()
                    .map(|value_operand| CompiledValue {
                        value_operand,
                        read_line: 0,
                    })
            });
            self.settle_late_reads(&late_items);
        } else if reads_late && argument_items.iter().any(is_shared_read) {
            self.settle_written_search(&mut call_operands, function_number);
            self.emit_shared_call(
                function_number,
                argument_items,
                call_operands,
                line_number,
                target_slot,
            );
            return;
        }
        let (mut call_instruction, call_place) =
            self.create_placed_call(&mut call_operands, function_number, line_number);
        call_instruction.set_target(target_slot);
        self.emit_instruction(call_instruction, call_place);
    }

    /// The step of a call whose values are worked out, with no target yet;
    /// what must run before it is emitted.
    fn create_placed_call(
        &mut self,
        call_operands: &mut CallOperands,
        function_number: i64,
        line_number: u32,
    ) -> (CodeInstruction, InstructionPlace) {
        if function_number == FORMAT_TEXT_FUNCTION
            && let Some(joined_parts) = self.join_written_format(call_operands, line_number)
        {
            return joined_parts;
        }
        self.settle_written_search(call_operands, function_number);
        (
            call_operands.create_array_call(function_number, 0),
            create_place(line_number, call_operands.operand_lines),
        )
    }

    /// `sprintf` with a format the script writes there that has only `%s`,
    /// `%d` and `%%`, one for each value: PHP makes a string with variables
    /// in it of it too (`zend_compile_func_sprintf`).
    fn join_written_format(
        &mut self,
        call_operands: &CallOperands,
        line_number: u32,
    ) -> Option<(CodeInstruction, InstructionPlace)> {
        let argument_count = usize::from(call_operands.argument_count);
        let value_items = call_operands.argument_items.get(1..argument_count)?;
        let format_operand = call_operands.argument_items[0].find_operand()?;
        let Some(ScriptConstant::TextBytes(format_bytes)) = self.find_constant(format_operand)
        else {
            return None;
        };
        let format_parts = split_plain_format(&format_bytes)?;
        let is_value = |format_part: &&FormatPart| !matches!(format_part, FormatPart::PlainText(_));
        if value_items.is_empty()
            || format_parts.len() > JOINED_PART_COUNT
            || format_parts.iter().filter(is_value).count() != value_items.len()
        {
            return None;
        }
        // Any other value written there is changed when the script runs.
        let has_other_constant = format_parts.iter().filter(is_value).zip(value_items).any(
            |(format_part, part_operand)| {
                part_operand
                    .find_operand()
                    .and_then(|value_operand| self.find_constant(value_operand))
                    .is_some_and(|written_value| match written_value {
                        ScriptConstant::IntegerNumber(_) => false,
                        ScriptConstant::TextBytes(_) => {
                            matches!(format_part, FormatPart::WholeValue)
                        }
                        _ => true,
                    })
            },
        );
        // The warning of a variable with no value has its own order.
        let has_unset_value = value_items.iter().any(|part_operand| {
            part_operand.find_slot().is_some_and(|slot_index| {
                slot_index < self.variable_count && !self.surely_set_slots.contains(&slot_index)
            })
        });
        if has_unset_value || has_other_constant {
            return None;
        }
        // With no warning possible, nothing is changed before the join: it
        // reads the values itself.
        let is_quiet = format_parts.iter().filter(is_value).zip(value_items).all(
            |(format_part, part_operand)| {
                let quiet_types = match format_part {
                    FormatPart::WholeValue => TypeSet::INTEGER_TYPE,
                    _ => TypeSet::INTEGER_TYPE.join_types(TypeSet::TEXT_TYPE),
                };
                part_operand.find_operand().is_some_and(|value_operand| {
                    quiet_types.has_types(self.find_operand_types(value_operand))
                })
            },
        );
        let mut value_operands = value_items
            .iter()
            .filter_map(|part_operand| part_operand.find_operand());
        let last_whole = format_parts
            .iter()
            .rposition(|format_part| matches!(format_part, FormatPart::WholeValue))
            .unwrap_or(0);
        let mut joined_items = Vec::with_capacity(format_parts.len());
        for (part_index, format_part) in format_parts.into_iter().enumerate() {
            // A value that warns does so in its turn.
            let cast_kind = match format_part {
                FormatPart::PlainText(plain_bytes) => {
                    joined_items.push(CompiledValue {
                        value_operand: self.add_constant(ScriptConstant::TextBytes(plain_bytes)),
                        read_line: 0,
                    });
                    continue;
                }
                FormatPart::TextValue if part_index < last_whole => Some(CastKind::JoinedPart),
                FormatPart::TextValue => None,
                FormatPart::WholeValue => Some(CastKind::IntegerNumber),
            };
            let source_operand = value_operands.next()?;
            let value_operand = match cast_kind {
                Some(cast_kind)
                    if !is_quiet && matches!(source_operand, ValueOperand::SlotValue(_)) =>
                {
                    let target_slot = self.allocate_temporary();
                    self.emit_instruction(
                        CodeInstruction::CastValue {
                            cast_kind,
                            target_slot,
                            source_operand,
                        },
                        create_place(line_number, [0, 0]),
                    );
                    ValueOperand::SlotValue(target_slot)
                }
                _ => source_operand,
            };
            joined_items.push(CompiledValue {
                value_operand,
                read_line: 0,
            });
        }
        Some(self.create_joined_parts(None, &joined_items, Some(line_number), false))
    }

    /// `array_merge($array, ['key' => $value])` or `array_replace`, where
    /// the elements of the later arrays are written in the call: they and
    /// the array go in slots one after the other, and are joined with no
    /// array made of them ([`MERGE_LISTED_JOIN`]). A call that needs more
    /// makes the arrays of those slots and is done as any other. `false`,
    /// with nothing emitted, for any other call.
    #[cfg(not(nphp_runtime))]
    fn compile_written_join(
        &mut self,
        function_number: i64,
        argument_items: &[ScriptExpression],
        line_number: u32,
        target_slot: u32,
    ) -> bool {
        let Some(join_number) = self.find_written_join(function_number, argument_items) else {
            return false;
        };
        let has_keys = join_number != MERGE_LISTED_JOIN;
        let (array_value, literal_values) = argument_items
            .split_first()
            .expect("a join has its first array");
        let literal_items: Vec<&[ArrayElement]> = literal_values
            .iter()
            .filter_map(|literal_value| match literal_value {
                ScriptExpression::ArrayLiteral { element_items, .. } => Some(&element_items[..]),
                _ => None,
            })
            .collect();
        let element_count = literal_items.iter().map(|items| items.len()).sum::<usize>() as u32;
        // Of a key `'text' . $variable` no string is made: the variable is
        // in the key's place, and the text comes after all the pairs.
        let key_parts: Vec<_> = literal_items
            .iter()
            .copied()
            .flatten()
            .map(|array_element| {
                let key_value = array_element.key_value.as_ref()?;
                let [text_value, end_value] = find_joined_parts(key_value)?;
                matches!(self.fold_array(text_value), Some(ScriptConstant::TextBytes(text_bytes))
                    if is_quick_key(&text_bytes))
                .then_some([text_value, end_value])
            })
            .collect();
        let part_bits = key_parts
            .iter()
            .enumerate()
            .filter(|(_, key_parts)| key_parts.is_some())
            .fold(0_u8, |part_bits, (key_index, _)| part_bits | 1 << key_index);
        let first_slot = self.slot_count;
        let first_text = first_slot + 1 + element_count * if has_keys { 2 } else { 1 };
        let value_count = first_text - first_slot + part_bits.count_ones();
        for _ in 0..value_count {
            self.allocate_temporary();
        }
        self.compile_into(array_value, first_slot);
        let mut next_slot = first_slot + 1;
        let written_items = literal_items.iter().copied().flatten();
        for (array_element, key_parts) in written_items.zip(&key_parts) {
            if let Some(key_value) = &array_element.key_value {
                let key_value = key_parts.map_or(key_value, |[_, end_value]| end_value);
                self.compile_into(key_value, next_slot);
                next_slot += 1;
            }
            self.compile_into(&array_element.element_value, next_slot);
            next_slot += 1;
        }
        debug_assert_eq!(next_slot, first_text);
        for [text_value, _] in key_parts.iter().flatten() {
            self.compile_into(text_value, next_slot);
            next_slot += 1;
        }
        let done_slot = self.allocate_temporary();
        self.emit_instruction(
            CodeInstruction::ChangeArray {
                target_slot: done_slot,
                changed_slot: target_slot,
                argument_slot: first_slot,
                argument_count: value_count,
                function_place: (FIRST_ARRAY_FUNCTION - join_number) as u8,
                call_bits: part_bits,
            },
            create_place(line_number, [0, 0]),
        );
        let done_jump = self.emit_instruction(
            CodeInstruction::JumpIfPresent {
                checked_slot: done_slot,
                jump_when: true,
                target_index: 0,
            },
            InstructionPlace::default(),
        );
        let mut branch_start = self.enter_branch();
        let mut call_operands = self.start_call_operands();
        let given_value = |value_slot: u32| CompiledValue {
            value_operand: ValueOperand::SlotValue(value_slot),
            read_line: 0,
        };
        self.add_call_operand(
            &mut call_operands,
            given_value(first_slot),
            true,
            line_number,
        );
        // The keys whose text was left out, each in the place of its end.
        let part_keys = (0..u8::BITS).filter(|key_index| part_bits >> key_index & 1 != 0);
        for (text_slot, key_index) in (first_text..).zip(part_keys) {
            let key_slot = first_slot + 1 + 2 * key_index;
            self.emit_instruction(
                CodeInstruction::JoinValues {
                    target_slot: key_slot,
                    left_operand: ValueOperand::SlotValue(text_slot),
                    right_operand: ValueOperand::SlotValue(key_slot),
                },
                create_place(line_number, [0, 0]),
            );
            self.release_temporary(text_slot);
        }
        let mut next_slot = first_slot + 1;
        for element_items in literal_items {
            let array_slot = self.allocate_temporary();
            let has_text = self.has_text_key(element_items);
            let room_count = if has_keys && element_items.len() == 1 {
                0
            } else {
                element_items.len()
            };
            self.emit_array_start(array_slot, false, (room_count, has_text), line_number);
            for array_element in element_items {
                let key_slot = has_keys.then(|| {
                    next_slot += 1;
                    next_slot - 1
                });
                self.emit_instruction(
                    CodeInstruction::AddElement {
                        target_slot: array_slot,
                        source_operand: ValueOperand::SlotValue(next_slot),
                        key_operand: key_slot.map(ValueOperand::SlotValue),
                        is_moved: true,
                    },
                    create_place(array_element.line_number, [0, 0]),
                );
                if let Some(key_slot) = key_slot {
                    self.release_temporary(key_slot);
                }
                next_slot += 1;
            }
            self.add_call_operand(
                &mut call_operands,
                given_value(array_slot),
                true,
                line_number,
            );
        }
        self.emit_instruction(
            call_operands.create_array_call(function_number, target_slot),
            create_place(line_number, call_operands.operand_lines),
        );
        self.leave_branch(&mut branch_start);
        self.patch_jump_here(done_jump);
        true
    }

    /// The join a call is, when [`Self::compile_written_join`] takes it:
    /// its first value is a variable that surely has a value, and the
    /// elements of the others are worked out in the order PHP does, with
    /// nothing to say of them but what the call itself says after.
    #[cfg(not(nphp_runtime))]
    fn find_written_join(
        &mut self,
        function_number: i64,
        argument_items: &[ScriptExpression],
    ) -> Option<i64> {
        let replaces_numbers = match function_number {
            MERGE_FUNCTION => false,
            REPLACE_ITEMS_FUNCTION => true,
            _ => return None,
        };
        let (array_value, literal_values) = argument_items.split_first()?;
        if literal_values.is_empty()
            || argument_items.len() > SHORT_ARGUMENT_COUNT
            || !self.is_set_variable(array_value)
        {
            return None;
        }
        let mut element_count = 0;
        let mut keyed_count = 0;
        let mut is_all_written = true;
        for literal_value in literal_values {
            let ScriptExpression::ArrayLiteral { element_items, .. } = literal_value else {
                return None;
            };
            element_count += element_items.len();
            if element_items.is_empty() || element_count > MOST_WRITTEN_PAIRS {
                return None;
            }
            is_all_written &= self.fold_array(literal_value).is_some();
            for array_element in element_items {
                let element_value = &array_element.element_value;
                if array_element.is_spread
                    || element_value.is_shared_element()
                    || matches!(element_value, ScriptExpression::VariableRead { .. })
                        && !self.is_set_variable(element_value)
                {
                    return None;
                }
                let Some(key_value) = &array_element.key_value else {
                    continue;
                };
                keyed_count += 1;
                let is_known = match self.fold_array(key_value) {
                    Some(ScriptConstant::TextBytes(key_bytes)) => is_quick_key(&key_bytes),
                    Some(ScriptConstant::IntegerNumber(key_number)) => {
                        replaces_numbers && key_number >= 0
                    }
                    Some(_) => return None,
                    // What the key says when it is none comes after the
                    // value is worked out here, and before it in PHP.
                    None => {
                        self.is_quiet_part(key_value)
                            && (self.is_quiet_part(element_value)
                                || self.fold_array(element_value).is_some())
                    }
                };
                if !is_known {
                    return None;
                }
            }
        }
        // One array that is written whole takes no time to make.
        if is_all_written {
            return None;
        }
        match (keyed_count, replaces_numbers) {
            (0, false) => Some(MERGE_LISTED_JOIN),
            _ if keyed_count != element_count => None,
            (_, false) => Some(MERGE_KEYED_JOIN),
            (_, true) => Some(REPLACE_KEYED_JOIN),
        }
    }

    /// Whether it reads a variable of the frame that surely has a value.
    #[cfg(not(nphp_runtime))]
    fn is_set_variable(&self, script_expression: &ScriptExpression) -> bool {
        matches!(script_expression, ScriptExpression::VariableRead { variable_slot, .. }
            if self.surely_set_slots.contains(&(*variable_slot as u32)))
    }

    /// Whether it is such a variable, or `'text' . $variable` of one.
    #[cfg(not(nphp_runtime))]
    fn is_quiet_part(&self, script_expression: &ScriptExpression) -> bool {
        self.is_set_variable(script_expression)
            || find_joined_parts(script_expression)
                .is_some_and(|[_, number_value]| self.is_set_variable(number_value))
    }

    /// `implode(', ', [$name, $other])`: the values of a list the script
    /// writes in the call, joined with no array made of them. `None`, with
    /// nothing emitted, for any other call ([`Self::is_joined_variable`]).
    fn join_written_list(
        &mut self,
        argument_items: &[ScriptExpression],
        line_number: u32,
    ) -> Option<(CodeInstruction, InstructionPlace)> {
        let (glue_bytes, element_items) = match argument_items {
            [ScriptExpression::ArrayLiteral { element_items, .. }] => (&[][..], element_items),
            [
                ScriptExpression::ConstantValue(ScriptConstant::TextBytes(glue_bytes)),
                ScriptExpression::ArrayLiteral { element_items, .. },
            ] => (&glue_bytes[..], element_items),
            _ => return None,
        };
        if !is_joined_count(element_items.len(), glue_bytes) {
            return None;
        }
        let mut value_items = Vec::with_capacity(element_items.len());
        for array_element in element_items {
            if array_element.key_value.is_some() || array_element.is_spread {
                return None;
            }
            value_items.push(match &array_element.element_value {
                ScriptExpression::ConstantValue(
                    script_constant @ (ScriptConstant::IntegerNumber(_)
                    | ScriptConstant::TextBytes(_)),
                ) => ValueOperand::ConstantItem(self.find_constant_index(script_constant.clone())),
                ScriptExpression::VariableRead { variable_slot, .. }
                    if self.is_joined_variable(*variable_slot as u32) =>
                {
                    ValueOperand::SlotValue(*variable_slot as u32)
                }
                _ => return None,
            });
        }
        Some(self.create_joined_list(glue_bytes, &value_items, line_number))
    }

    /// Whether a variable surely has a value that is no array: a join of it
    /// gives no warning, so it doesn't matter when it is read.
    fn is_joined_variable(&self, variable_slot: u32) -> bool {
        const JOINED_TYPES: TypeSet = TypeSet::NULL_TYPE
            .join_types(TypeSet::BOOLEAN_TYPE)
            .join_types(TypeSet::NUMBER_TYPE)
            .join_types(TypeSet::TEXT_TYPE);
        self.surely_set_slots.contains(&variable_slot)
            && JOINED_TYPES.has_types(self.known_types.find_slot_types(variable_slot))
    }

    /// The join of as many values as [`is_joined_count`] tells, with
    /// `glue_bytes` between them.
    fn create_joined_list(
        &mut self,
        glue_bytes: &[u8],
        value_items: &[ValueOperand],
        line_number: u32,
    ) -> (CodeInstruction, InstructionPlace) {
        let mut joined_items = Vec::with_capacity(JOINED_PART_COUNT);
        for &value_operand in value_items {
            if !glue_bytes.is_empty() && !joined_items.is_empty() {
                joined_items.push(CompiledValue {
                    value_operand: self.add_constant(ScriptConstant::TextBytes(glue_bytes.into())),
                    read_line: 0,
                });
            }
            joined_items.push(CompiledValue {
                value_operand,
                read_line: 0,
            });
        }
        self.create_joined_parts(None, &joined_items, Some(line_number), false)
    }

    /// The end of [`Self::compile_array_function`] with a variable used
    /// with `&` among its values: they are read now, in their order, and
    /// one with no value changes what the call shows, as it does where the
    /// call reads the variable itself ([`replace_operand`]).
    #[cold]
    #[inline(never)]
    fn emit_shared_call(
        &mut self,
        function_number: i64,
        argument_items: &[ScriptExpression],
        mut call_operands: CallOperands,
        line_number: u32,
        target_slot: u32,
    ) {
        let last_shared = argument_items
            .iter()
            .rposition(is_shared_read)
            .unwrap_or_default();
        let mut unset_jumps = Vec::new();
        let mut checked_items = Vec::new();
        for (argument_index, argument_value) in argument_items[..=last_shared].iter().enumerate() {
            let Some(value_operand) = call_operands.argument_items[argument_index].find_operand()
            else {
                continue;
            };
            let read_compiled = CompiledValue {
                value_operand,
                read_line: line_number,
            };
            let variable_slot = match argument_value {
                ScriptExpression::VariableByName { name_value, .. } => match **name_value {
                    ScriptExpression::SharedName {
                        variable_slot,
                        is_global: false,
                    } => variable_slot as u32,
                    _ => continue,
                },
                ScriptExpression::VariableRead { .. } => match value_operand {
                    ValueOperand::SlotValue(variable_slot)
                        if variable_slot < self.variable_count
                            && !self.surely_set_slots.contains(&variable_slot) =>
                    {
                        // It warns before those after it do.
                        let copied_value = self.copy_read_value(read_compiled, line_number);
                        call_operands.argument_items[argument_index] =
                            PartOperand::create_part(copied_value.value_operand)
                                .expect("a slot is a part");
                        variable_slot
                    }
                    _ => continue,
                },
                _ => continue,
            };
            self.settle_late_reads(&[Some(read_compiled)]);
            checked_items.push((argument_index, variable_slot));
        }
        let unset_number = |argument_index| match (function_number, argument_index) {
            (NAMED_SEARCH_FUNCTION, _) => Some(UNSET_SEARCH_FUNCTION),
            (NAMED_KEY_FUNCTION, 0) => Some(UNSET_KEY_FUNCTION),
            _ => None,
        };
        let mut unset_call = None;
        for (argument_index, variable_slot) in checked_items {
            let Some(unset_number) = unset_number(argument_index) else {
                continue;
            };
            // Goes on where the variable has a value: nothing is ever kept
            // at this place for a default value.
            let cache_index = self.constant_site_count;
            self.constant_site_count += 1;
            let start_index = self.emit_instruction(
                CodeInstruction::StartDefault {
                    parameter_slot: variable_slot,
                    cache_index,
                    is_left_out: false,
                    target_index: 0,
                },
                InstructionPlace::default(),
            );
            unset_jumps.push(self.emit_jump());
            self.patch_jump_here(start_index);
            unset_call = Some(unset_number);
        }
        let call_place = create_place(line_number, call_operands.operand_lines);
        self.emit_instruction(
            call_operands.create_array_call(function_number, target_slot),
            call_place,
        );
        let Some(unset_number) = unset_call else {
            return;
        };
        let end_jump = self.emit_jump();
        for unset_jump in unset_jumps {
            self.patch_jump_here(unset_jump);
        }
        self.emit_instruction(
            call_operands.create_array_call(unset_number, target_slot),
            call_place,
        );
        self.patch_jump_here(end_jump);
    }

    /// A call of a function of an extension that the script names, with
    /// values that have no names. They are worked out in their order; a
    /// variable is looked at where it is when nothing after it could
    /// change it, or give a warning before its own.
    #[cfg(not(nphp_runtime))]
    fn compile_extension_call(
        &mut self,
        function_index: FunctionIndex,
        argument_items: &[ScriptExpression],
        line_number: u32,
        target_slot: u32,
    ) {
        let function_entry = crate::extension_registry::find_entry(function_index);
        if argument_items.len() > SHORT_ARGUMENT_COUNT
            || function_entry.function_facts.short_routine.is_none()
        {
            let place_items: Vec<u32> = (0..argument_items.len() as u32).collect();
            self.compile_extension_slots(
                function_index,
                (argument_items, &place_items),
                line_number,
                target_slot,
            );
            return;
        }
        let call_operands = self.compile_call_operands(argument_items, line_number, false);
        self.emit_instruction(
            CodeInstruction::CallExtension {
                target_slot,
                function_index,
                argument_count: call_operands.argument_count,
                call_bits: call_operands.call_bits,
                argument_items: call_operands.argument_items,
            },
            create_place(line_number, call_operands.operand_lines),
        );
    }

    /// `in_array` in an array the script writes there: PHP looks for the
    /// value among its keys instead, when none is a number (or each is a
    /// string or a whole number, for a strict search), and takes a third
    /// value of any type but an array as a condition then, with no warning.
    fn settle_written_search(&mut self, call_operands: &mut CallOperands, function_number: i64) {
        let [_, array_operand, strict_operand, _] = call_operands.argument_items;
        if function_number != NAMED_SEARCH_FUNCTION || call_operands.argument_count != 3 {
            return;
        }
        let find_written =
            |part_operand: PartOperand| self.find_constant(part_operand.find_operand()?);
        let (Some(ScriptConstant::ArrayItems(written_array)), Some(strict_value)) =
            (find_written(array_operand), find_written(strict_operand))
        else {
            return;
        };
        if matches!(strict_value, ScriptConstant::ArrayItems(_)) {
            return;
        }
        let is_exact = test_condition(view_constant(&strict_value), &NoticeList::default());
        let has_keys_only = written_array
            .find_view()
            .read_place_items()
            .iter()
            .all(|item_value| match item_value.view_value() {
                ValueView::TextBytes(text_bytes) => {
                    is_exact || !matches!(parse_numeric_text(text_bytes), TextNumber::WholeText(_))
                }
                ValueView::IntegerNumber(_) => is_exact,
                _ => false,
            });
        if has_keys_only {
            call_operands.argument_items[2] = PartOperand::create_part(ValueOperand::ConstantItem(
                self.find_constant_index(ScriptConstant::BooleanValue(is_exact)),
            ))
            .expect("a constant item");
        }
    }

    /// Any other call of a function of an extension that the script names:
    /// each value in a slot of its own, that of the parameter
    /// `place_items` says.
    #[cfg(not(nphp_runtime))]
    fn compile_extension_slots(
        &mut self,
        function_index: FunctionIndex,
        (argument_items, place_items): (&[ScriptExpression], &[u32]),
        line_number: u32,
        target_slot: u32,
    ) {
        if crate::extension_registry::find_entry(function_index)
            .function_facts
            .calls_script
        {
            self.may_limit_time = true;
        }
        let argument_count = place_items
            .iter()
            .max()
            .map_or(0, |&last_place| last_place + 1);
        let argument_slot = self.slot_count;
        for _ in 0..argument_count {
            self.allocate_temporary();
        }
        for place_index in
            (0..argument_count).filter(|place_index| !place_items.contains(place_index))
        {
            self.emit_instruction(
                CodeInstruction::UnsetSlot {
                    variable_slot: argument_slot + place_index,
                    keeps_room: false,
                },
                InstructionPlace::default(),
            );
        }
        for (argument_value, &place_index) in argument_items.iter().zip(place_items) {
            self.compile_into(argument_value, argument_slot + place_index);
        }
        self.emit_instruction(
            CodeInstruction::CallExtensionSlots {
                target_slot,
                function_index,
                is_strict: self.is_strict_file(),
                argument_slot,
                argument_count,
            },
            create_place(line_number, [0, 0]),
        );
    }

    /// A call of one of nphp's own functions, for the names it may look for.
    #[cfg_attr(nphp_runtime, allow(unused_variables))]
    fn note_own_call(
        &mut self,
        own_number: Option<i64>,
        argument_items: &[ScriptExpression],
        has_names: bool,
    ) {
        #[cfg(not(nphp_runtime))]
        if let Some(own_number) = own_number {
            self.extension_needs
                .note_own_call(own_number, argument_items, has_names);
        }
    }

    /// The function a call by name calls, found before the call's values
    /// are worked out: the slot that keeps its number.
    fn compile_callee(
        &mut self,
        name_value: &ScriptExpression,
        find_kind: FindKind,
        line_number: u32,
        argument_count: Option<u32>,
        argument_items: &[ScriptExpression],
    ) -> u32 {
        let callee_slot = self.allocate_temporary();
        let own_number = find_own_number(name_value).or_else(|| {
            find_miscounted_number(name_value, argument_count?)
                .filter(|_| find_kind == FindKind::VariableCall)
        });
        if own_number.is_none_or(|own_number| {
            matches!(
                own_number,
                TIME_LIMIT_FUNCTION
                    | INI_SET_FUNCTION
                    | INI_ALTER_FUNCTION
                    | INI_RESTORE_FUNCTION
                    | USER_CALL_FUNCTION
            )
        }) {
            self.may_limit_time = true;
        }
        if let Some(own_number) = own_number {
            // One of nphp's own functions, named in the script: always
            // there, so not looked for.
            self.compile_into(
                &ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(own_number)),
                callee_slot,
            );
        } else {
            let name_compiled = self.compile_called_value(name_value, argument_items);
            #[cfg(not(nphp_runtime))]
            let found_jumps = self.compile_likely_names(
                (name_value, find_kind),
                name_compiled.value_operand,
                callee_slot,
            );
            self.emit_instruction(
                CodeInstruction::FindFunction {
                    target_slot: callee_slot,
                    name_operand: name_compiled.value_operand,
                    find_kind,
                },
                create_place(line_number, [name_compiled.read_line, 0]),
            );
            self.refuse_found_callers(callee_slot, line_number);
            #[cfg(not(nphp_runtime))]
            for found_jump in found_jumps {
                self.patch_jump_here(found_jump);
            }
        }
        callee_slot
    }

    /// Before a function is looked for by a value that is most likely
    /// `name(...)`: such a one's number is given at once. Gives the jumps
    /// past the search.
    #[cfg(not(nphp_runtime))]
    fn compile_likely_names(
        &mut self,
        (name_value, find_kind): (&ScriptExpression, FindKind),
        name_operand: ValueOperand,
        callee_slot: u32,
    ) -> Vec<usize> {
        let ValueOperand::SlotValue(checked_slot) = name_operand else {
            return Vec::new();
        };
        if find_kind != FindKind::VariableCall || self.current_file_index != 0 {
            return Vec::new();
        }
        let Some(closure_sources) = &self.closure_sources else {
            return Vec::new();
        };
        let mut likely_items = closure_sources.list_likely(self.source_scope, name_value);
        likely_items.retain(|&function_index| {
            self.called_function_items[function_index as usize]
                .as_ref()
                .is_some_and(|called_function| !called_function.is_unnamed)
        });
        likely_items
            .into_iter()
            .map(|function_index| {
                let guard_index = self.emit_instruction(
                    CodeInstruction::JumpUnlessClosure {
                        checked_slot,
                        function_index,
                        is_named: true,
                        target_index: 0,
                    },
                    InstructionPlace::default(),
                );
                self.emit_instruction(
                    CodeInstruction::CopyValue {
                        target_slot: callee_slot,
                        source_operand: ValueOperand::ConstantValue(i64::from(function_index)),
                    },
                    InstructionPlace::default(),
                );
                let found_jump = self.emit_jump();
                self.patch_jump_here(guard_index);
                found_jump
            })
            .collect()
    }

    /// Whether working out these values may change the variable that holds
    /// the function to call: at the top of a file, an error handler may.
    fn is_name_changing(&self, argument_items: &[ScriptExpression]) -> bool {
        if self.current_frame_index == 0 {
            return !argument_items.is_empty();
        }
        argument_items.iter().any(is_changing_variables)
    }

    /// The value a call finds its function by.
    fn compile_called_value(
        &mut self,
        name_value: &ScriptExpression,
        argument_items: &[ScriptExpression],
    ) -> CompiledValue {
        let name_compiled = self.compile_value(name_value);
        if self.is_name_changing(argument_items) {
            self.keep_called_value(name_compiled)
        } else {
            name_compiled
        }
    }

    /// Keeps the closure a variable holds until its call: a value the call
    /// works out may give the variable another.
    fn keep_called_value(&mut self, name_compiled: CompiledValue) -> CompiledValue {
        match name_compiled.value_operand {
            ValueOperand::SlotValue(name_slot)
                if self.has_closures && name_slot < self.variable_count =>
            {
                self.copy_read_value(name_compiled, name_compiled.read_line)
            }
            _ => name_compiled,
        }
    }

    /// Stops where the function found in `callee_slot` is one of PHP's that
    /// call another, in a script with parameters by reference: PHP warns
    /// of each value such a one gives a function by them.
    fn refuse_found_callers(&mut self, callee_slot: u32, line_number: u32) {
        if core::mem::take(&mut self.refuses_outside) {
            self.ask_parameter(
                callee_slot,
                AskedPlace::AnyPlace,
                AskedUse::RefuseUnbuilt,
                line_number,
            );
        }
        if !self.has_references {
            return;
        }
        // PHP's own functions are below the others.
        let mut emit_jump = |comparison_operator, compared_number| {
            self.emit_instruction(
                CodeInstruction::JumpIfCompare {
                    comparison_operator,
                    jump_when: true,
                    left_operand: ValueOperand::SlotValue(callee_slot),
                    right_operand: ValueOperand::ConstantValue(compared_number),
                    target_index: 0,
                },
                InstructionPlace::default(),
            )
        };
        let own_jump = emit_jump(ComparisonOperator::IsGreater, -1);
        let refuse_jumps = [
            USER_CALL_FUNCTION,
            ARRAY_CALL_FUNCTION,
            SET_HANDLER_FUNCTION,
            REGISTER_SHUTDOWN_FUNCTION,
        ]
        .map(|own_number| emit_jump(ComparisonOperator::IsIdentical, own_number));
        let other_jump = self.emit_jump();
        let refuse_index = self.find_next_index();
        for refuse_jump in refuse_jumps {
            self.patch_jump(refuse_jump, refuse_index);
        }
        self.emit_instruction(
            CodeInstruction::RefuseUnbuilt { is_call: true },
            create_place(line_number, [0, 0]),
        );
        let next_index = self.find_next_index();
        self.patch_jump(own_jump, next_index);
        self.patch_jump(other_jump, next_index);
    }

    /// The instructions of a body with jumps, or a `return` before its
    /// end ([`InlineBody::has_paths`]), copied where the call is: each
    /// jump goes where its instruction's copy is, each `return` copies its
    /// value where the call's goes and jumps past the copy, and the
    /// body's end gives `null`.
    fn copy_body_paths(
        &mut self,
        inline_body: &InlineBody,
        copied_call: &CopiedCall,
        (inline_site, target_slot): (u32, u32),
        #[cfg_attr(nphp_runtime, allow(unused_mut))] mut released_slots: Vec<u32>,
    ) -> Vec<u32> {
        let start_index = self.instruction_items.len();
        let temporary_start = copied_call.slot_offset + inline_body.variable_count;
        let mut nested_sites = Vec::new();
        #[cfg_attr(nphp_runtime, allow(unused_mut))]
        let mut step_items: Vec<CopiedStep> = inline_body
            .instruction_items
            .iter()
            .zip(&inline_body.place_items)
            .map(|(&code_instruction, &instruction_place)| {
                let copy_place = InstructionPlace {
                    inline_site: self.nest_site(
                        instruction_place.inline_site,
                        (copied_call, inline_site),
                        &mut nested_sites,
                    ),
                    ..instruction_place
                };
                (move_slots(code_instruction, copied_call), copy_place)
            })
            .collect();
        // In the script's own scope, `$GLOBALS['name']` is the variable.
        #[cfg(not(nphp_runtime))]
        if self.is_script_scope() && step_items.iter().any(|step| is_global_step(step.0)) {
            let mut followed_slots = Vec::new();
            step_items = crate::joined_globals::join_paths(
                &step_items,
                (
                    temporary_start,
                    copied_call.slot_offset + inline_body.parameter_count,
                ),
                &mut released_slots,
                |global_slot| self.has_surely_value(global_slot),
                &mut followed_slots,
            );
            self.show_followed(inline_site, &followed_slots);
        }
        #[cfg(not(nphp_runtime))]
        {
            step_items = crate::settled_paths::settle_steps(step_items, &self.constant_items);
            self.take_waiting_values(
                inline_body,
                (&step_items, None),
                copied_call.slot_offset,
                &mut released_slots,
            );
        }
        // Whether a path comes to the body's end, past its last `return`.
        let is_end_reached = !matches!(
            step_items.last(),
            Some((CodeInstruction::ReturnValue { .. }, _))
        ) || step_items.iter().any(|&(code_instruction, _)| {
            find_jump_target(code_instruction) == Some(step_items.len() as u32)
        });
        let given_items = InlineBody::list_given_values(&step_items, temporary_start);
        // Where each instruction's copy starts: a `return` takes two, or
        // only its jump when the value is written where the call's goes.
        let mut copy_index = self.instruction_items.len() as u32;
        let mut copy_items = Vec::with_capacity(step_items.len() + 1);
        for (body_index, (code_instruction, _)) in step_items.iter().enumerate() {
            copy_items.push(copy_index);
            copy_index += match code_instruction {
                // The last one is where the copy ends: it needs no jump.
                CodeInstruction::ReturnValue { .. } => {
                    u32::from(!given_items[body_index])
                        + u32::from(is_end_reached || body_index + 1 != step_items.len())
                }
                _ => 1,
            };
        }
        // The body's end: `null`, then past the copy.
        copy_items.push(copy_index);
        let past_index = copy_index + u32::from(is_end_reached);
        let null_operand = self.add_constant(ScriptConstant::NullValue);
        let mut end_place = InstructionPlace {
            inline_site,
            ..InstructionPlace::default()
        };
        for (body_index, &(moved_step, copy_place)) in step_items.iter().enumerate() {
            let is_given = given_items.get(body_index + 1) == Some(&true);
            end_place = copy_place;
            match moved_step {
                CodeInstruction::ReturnValue { return_operand } => {
                    if !given_items[body_index] {
                        let given_instruction = CodeInstruction::CopyValue {
                            target_slot,
                            source_operand: return_operand,
                        };
                        self.emit_instruction(
                            move_taken_value(given_instruction, inline_body, copied_call),
                            copy_place,
                        );
                    }
                    if is_end_reached || body_index + 1 != step_items.len() {
                        self.emit_instruction(
                            CodeInstruction::JumpTo {
                                target_index: past_index,
                            },
                            copy_place,
                        );
                    }
                }
                moved_instruction => {
                    // One in a slot stays: a jump may lead there with
                    // another value.
                    let moved_instruction = match moved_instruction {
                        CodeInstruction::CheckType {
                            source_operand: ValueOperand::SlotValue(_),
                            ..
                        } => moved_instruction,
                        _ => self
                            .settle_check(moved_instruction)
                            .unwrap_or(moved_instruction),
                    };
                    let moved_instruction = if is_given {
                        let given_instruction = change_target(moved_instruction, target_slot)
                            .expect("a value given at once has a target to change");
                        move_taken_value(given_instruction, inline_body, copied_call)
                    } else {
                        moved_instruction
                    };
                    let jump_index = self.emit_instruction(moved_instruction, copy_place);
                    if let Some(target_index) = find_jump_target(moved_instruction) {
                        self.aim_jump(jump_index, copy_items[target_index as usize]);
                    }
                }
            }
        }
        if is_end_reached {
            self.emit_instruction(
                CodeInstruction::CopyValue {
                    target_slot,
                    source_operand: null_operand,
                },
                end_place,
            );
        }
        // Only the copy's own jumps are in it: what it writes isn't known
        // after them, but for what its type says it gives.
        self.known_types.forget_after(start_index.saturating_sub(1));
        self.note_types(CodeInstruction::FinishCall {
            function_index: inline_body.function_index,
            argument_count: 0,
            target_slot,
            leaves_gap: false,
        });
        released_slots
    }

    /// The block compiled so far, which ends there.
    /// A compiler of a program whose script has `variable_count`
    /// variables.
    fn create_compiler(variable_count: u32) -> BlockCompiler {
        BlockCompiler {
            text_items: Vec::new(),
            constant_items: Vec::new(),
            constant_key_items: Vec::new(),
            constant_index_map: NameMap::default(),
            slot_count: variable_count,
            variable_count,
            instruction_items: Vec::new(),
            place_items: Vec::new(),
            inline_body_items: Vec::new(),
            #[cfg(not(nphp_runtime))]
            linked_body_items: Vec::new(),
            #[cfg(not(nphp_runtime))]
            name_guard: None,
            #[cfg(not(nphp_runtime))]
            link_count_slot: NO_RESULT_SLOT,
            current_file_index: 0,
            current_frame_index: 0,
            current_function: None,
            constant_site_count: 0,
            place_path_items: Vec::new(),
            inline_site_items: Vec::new(),
            named_call_items: Vec::new(),
            called_function_items: Vec::new(),
            parameter_function_map: None,
            level_items: Vec::new(),
            label_place_map: NameMap::default(),
            #[cfg(not(nphp_runtime))]
            next_walk_number: None,
            #[cfg(not(nphp_runtime))]
            walk_slot_map: NameMap::default(),
            waiting_name_items: Vec::new(),
            late_read_items: Vec::new(),
            surely_set_slots: Vec::new(),
            unset_scope: UnsetScope::default(),
            written_names: None,
            shared_slot_map: Rc::new(SharedSlotMap::create_empty()),
            makes_arriving: false,
            #[cfg(not(nphp_runtime))]
            closure_sources: None,
            #[cfg(not(nphp_runtime))]
            source_scope: None,
            #[cfg(not(nphp_runtime))]
            lacks_bodies: false,
            #[cfg(not(nphp_runtime))]
            is_general_call: false,
            #[cfg(not(nphp_runtime))]
            general_count: 0,
            #[cfg(not(nphp_runtime))]
            taken_closure: None,
            #[cfg(not(nphp_runtime))]
            waiting_closure: None,
            strict_file_items: Vec::new(),
            uses_eval: false,
            has_closures: false,
            piped_slots: Vec::new(),
            has_references: false,
            refuses_outside: false,
            spread_sharing: None,
            returned_check: None,
            known_types: KnownTypes::default(),
            call_target_items: Vec::new(),
            spread_name_items: Vec::new(),
            is_compiling_body: false,
            kept_array_slot: None,
            given_variable: None,
            unused_slot: None,
            may_limit_time: false,
            #[cfg(not(nphp_runtime))]
            extension_needs: crate::extension_needs::ExtensionNeeds::default(),
            global_name_items: Vec::new(),
            global_slot_items: Vec::new(),
            shared_global_slots: Vec::new(),
            shares_globals: false,
            changes_outside: false,
            keeps_files: false,
            static_start: 0,
            outside_end: 0,
            static_start_items: Vec::new(),
            is_arriving_code: false,
            named_read_slots: None,
            known_array_items: Vec::new(),
            keeps_known_arrays: false,
            root_assign_slot: None,
            is_statement_steady: false,
            built_array_end: usize::MAX,
        }
    }

    fn take_block(&mut self, file_index: usize, frame_index: usize) -> CodeBlock {
        self.surely_set_slots.clear();
        self.known_array_items.clear();
        self.built_array_end = usize::MAX;
        self.label_place_map.clear();
        #[cfg(not(nphp_runtime))]
        self.walk_slot_map.clear();
        self.known_types.forget_all();
        CodeBlock {
            instruction_items: core::mem::take(&mut self.instruction_items),
            place_items: core::mem::take(&mut self.place_items),
            file_index,
            frame_index,
            body_function: None,
        }
    }

    /// The blocks of the files whose variables are those of the scope of
    /// `frame_function`, in the frame `frame_index`. An included file's
    /// block starts by switching on the functions it declares.
    fn compile_file_blocks(
        &mut self,
        file_items: &mut [ScriptFile],
        frame_function: Option<usize>,
        frame_index: usize,
        file_block_items: &mut [Option<CodeBlock>],
    ) {
        for (file_index, script_file) in file_items.iter_mut().enumerate() {
            if script_file.frame_function != frame_function {
                continue;
            }
            // Room for what most code needs, so that the lists don't grow
            // many times.
            let statement_list = core::mem::take(&mut script_file.statement_list);
            let instruction_count = statement_list.len() * 4;
            self.instruction_items.reserve(instruction_count);
            self.place_items.reserve(instruction_count);
            self.current_file_index = file_index;
            self.current_frame_index = frame_index as u32;
            for source_notice in &script_file.notice_items {
                let text_index = self.text_items.len() as u32;
                self.text_items
                    .push(source_notice.error_message.clone().into_bytes());
                self.emit_instruction(
                    CodeInstruction::GiveNotice {
                        error_level: source_notice.error_level as u32,
                        text_index,
                    },
                    create_place(source_notice.line_number, [0, 0]),
                );
            }
            #[cfg(not(nphp_runtime))]
            self.start_static_variables(file_index);
            if file_index != 0 {
                for &(function_index, line_number) in &script_file.declared_function_items {
                    self.emit_instruction(
                        CodeInstruction::DeclareFunction {
                            function_index: function_index as u32,
                        },
                        create_place(line_number, [0, 0]),
                    );
                }
            }
            self.compile_statement_list(&statement_list);
            let mut code_block = self.take_block(file_index, frame_index);
            code_block.instruction_items.shrink_to_fit();
            code_block.place_items.shrink_to_fit();
            file_block_items[file_index] = Some(code_block);
        }
    }

    /// What runs here can take the values of variables away: those
    /// surely have one no more.
    fn forget_unset(&mut self, code_instruction: CodeInstruction) {
        match code_instruction {
            CodeInstruction::UnsetSlot { variable_slot, .. } => self
                .surely_set_slots
                .retain(|&set_slot| set_slot != variable_slot),
            CodeInstruction::EvalCode { .. } | CodeInstruction::IncludePath { .. } => {
                self.surely_set_slots.clear()
            }
            CodeInstruction::UnsetByName { frame_index, .. } if frame_index != GLOBAL_FRAME => {
                self.surely_set_slots.clear();
            }
            CodeInstruction::IncludeFile { .. } => self.forget_reached(None),
            _ => {}
        }
    }

    /// The variables that can lose their values in this scope surely have
    /// one no more, but for `kept_slot`.
    fn forget_reached(&mut self, kept_slot: Option<u32>) {
        let unset_scope = &self.unset_scope;
        self.surely_set_slots.retain(|&set_slot| {
            Some(set_slot) == kept_slot || !unset_scope.may_unset(set_slot as usize)
        });
    }

    /// The name a call of the function `function_index` looks for when it
    /// runs, as the call writes it; `None` when what it runs is known, or
    /// that nothing has the name.
    fn find_looked_name<'name>(
        &'name self,
        function_index: usize,
        written_name: Option<&'name str>,
    ) -> Option<&'name str> {
        let call_target = &self.call_target_items[function_index];
        if call_target.is_on_from_start {
            return None;
        }
        written_name.or(call_target.looked_name.as_deref())
    }

    /// The variables that surely have a value, kept for
    /// [`Self::leave_branch`].
    fn enter_branch(&self) -> BranchStart {
        BranchStart {
            set_length: self.surely_set_slots.len(),
            set_slots: self
                .unset_scope
                .may_forget_any()
                .then(|| self.surely_set_slots.clone()),
        }
    }

    /// After a branch that may not run: what it gave a value stays in it,
    /// and what it took a value from has none for sure, after the other
    /// branches too, whatever they give it (`branch_start` forgets it).
    fn leave_branch(&mut self, branch_start: &mut BranchStart) {
        match &mut branch_start.set_slots {
            None => self.surely_set_slots.truncate(branch_start.set_length),
            Some(set_slots) => {
                self.surely_set_slots
                    .retain(|set_slot| set_slots.contains(set_slot));
                set_slots.clone_from(&self.surely_set_slots);
            }
        }
    }

    /// A function's parameters have values when it starts: a call that
    /// gives fewer stops.
    fn mark_parameters(&mut self, parameter_count: u32) {
        for variable_slot in 0..parameter_count {
            self.mark_slot_set(variable_slot);
        }
    }

    /// A variable surely has a value from here on.
    fn mark_slot_set(&mut self, variable_slot: u32) {
        if self.unset_scope.is_reached_outside(variable_slot as usize) {
            return;
        }
        // Where values can be taken away, each branch looks at them all.
        if self.unset_scope.may_forget_any() && self.surely_set_slots.len() >= MAX_WATCHED_VARIABLES
        {
            return;
        }
        if !self.surely_set_slots.contains(&variable_slot) {
            self.surely_set_slots.push(variable_slot);
        }
    }

    /// Inlined, so that each instruction is written once, in its place.
    /// Not in the piece for `eval`, which has 37 KB less code for it.
    #[cfg_attr(not(nphp_runtime), inline(always))]
    #[cfg_attr(nphp_runtime, inline(never))]
    fn emit_instruction(
        &mut self,
        code_instruction: CodeInstruction,
        instruction_place: InstructionPlace,
    ) -> usize {
        let (code_instruction, instruction_place) = match code_instruction {
            CodeInstruction::ReadByName { .. }
            | CodeInstruction::WriteByName { .. }
            | CodeInstruction::UnsetByName { .. }
            | CodeInstruction::LinkByName { .. }
                if !self.global_name_items.is_empty() =>
            {
                self.create_global_step(code_instruction, instruction_place)
            }
            _ => (code_instruction, instruction_place),
        };
        if let Some(read_slots) = &mut self.named_read_slots
            && let CodeInstruction::ReadByName { target_slot, .. }
            | CodeInstruction::ReadShared { target_slot, .. }
            | CodeInstruction::ReadGlobal { target_slot, .. } = code_instruction
            && target_slot >= self.variable_count
        {
            read_slots.push(target_slot);
        }
        if !self.waiting_name_items.is_empty() {
            self.settle_waiting_name(code_instruction, instruction_place.instruction_line);
        }
        self.forget_unset(code_instruction);
        self.note_types(code_instruction);
        #[cfg(not(nphp_runtime))]
        self.extension_needs
            .note_instruction(code_instruction, &self.constant_items);
        self.instruction_items.push(code_instruction);
        self.place_items.push(instruction_place);
        self.instruction_items.len() - 1
    }

    /// A step on a variable found by its name, whose name is one
    /// [`Self::add_global_name`] gave: on the script's own variable,
    /// whatever frame runs.
    #[cold]
    #[inline(never)]
    fn create_global_step(
        &mut self,
        code_instruction: CodeInstruction,
        mut instruction_place: InstructionPlace,
    ) -> (CodeInstruction, InstructionPlace) {
        let (CodeInstruction::ReadByName { name_operand, .. }
        | CodeInstruction::WriteByName { name_operand, .. }
        | CodeInstruction::LinkByName { name_operand, .. }
        | CodeInstruction::UnsetByName { name_operand, .. }) = code_instruction
        else {
            return (code_instruction, instruction_place);
        };
        let Some(name_index) = find_global_name(name_operand) else {
            return (code_instruction, instruction_place);
        };
        let (inner_name, known_place) = self.global_name_items[name_index];
        let known_slot = match known_place {
            Some(KnownPlace::OwnShared(variable_slot, is_global)) => {
                let mut shared_step = create_shared_step(code_instruction, variable_slot);
                if let CodeInstruction::ReadShared { frame_index, .. } = &mut shared_step
                    && is_global
                {
                    *frame_index = GLOBAL_FRAME;
                }
                return (shared_step, instruction_place);
            }
            Some(
                KnownPlace::ScriptGlobal(global_slot) | KnownPlace::LinkedVariable(global_slot),
            ) => Some(global_slot),
            None => None,
        };
        let is_linked = matches!(known_place, Some(KnownPlace::LinkedVariable(_)));
        let is_script_frame = self.current_frame_index == 0 && !self.is_arriving_code;
        if known_slot.is_none() {
            instruction_place.operand_lines[0] = inner_name.read_line;
        }
        let global_instruction = match (code_instruction, known_slot) {
            (
                CodeInstruction::ReadByName {
                    target_slot,
                    is_quiet,
                    is_taken,
                    ..
                },
                Some(global_slot),
            ) => CodeInstruction::ReadGlobal {
                target_slot,
                global_slot,
                is_quiet: is_quiet || is_linked,
                is_taken,
            },
            (CodeInstruction::WriteByName { source_operand, .. }, Some(target_slot))
                if is_script_frame =>
            {
                CodeInstruction::CopyValue {
                    target_slot,
                    source_operand,
                }
            }
            (CodeInstruction::WriteByName { source_operand, .. }, Some(global_slot)) => {
                CodeInstruction::WriteGlobal {
                    global_slot,
                    source_operand,
                }
            }
            (CodeInstruction::UnsetByName { .. }, Some(variable_slot)) if is_script_frame => {
                CodeInstruction::UnsetSlot {
                    variable_slot,
                    keeps_room: false,
                }
            }
            (CodeInstruction::UnsetByName { .. }, Some(global_slot)) => {
                CodeInstruction::UnsetGlobal { global_slot }
            }
            (mut named_instruction, _) => {
                if let CodeInstruction::ReadByName {
                    name_operand,
                    frame_index,
                    ..
                }
                | CodeInstruction::WriteByName {
                    name_operand,
                    frame_index,
                    ..
                }
                | CodeInstruction::LinkByName {
                    name_operand,
                    frame_index,
                    ..
                }
                | CodeInstruction::UnsetByName {
                    name_operand,
                    frame_index,
                } = &mut named_instruction
                {
                    *name_operand = inner_name.value_operand;
                    *frame_index = GLOBAL_FRAME;
                }
                named_instruction
            }
        };
        (global_instruction, instruction_place)
    }

    /// The name of a variable of the script's own, as an operand only the
    /// steps on variables found by name take, and [`Self::settle_name`].
    fn add_global_name(
        &mut self,
        name_value: &ScriptExpression,
        global_index: Option<usize>,
    ) -> CompiledValue {
        // One used with `&` is found by its name, which leaves what shares
        // its value as it is.
        let known_slot = global_index
            .map(|global_index| self.global_slot_items[global_index])
            .filter(|global_slot| !self.shared_global_slots.contains(global_slot));
        let inner_name = match known_slot {
            Some(_) => CompiledValue {
                value_operand: ValueOperand::ConstantValue(0),
                read_line: 0,
            },
            None => self.compile_value(name_value),
        };
        self.push_known_name(inner_name, known_slot.map(KnownPlace::ScriptGlobal))
    }

    /// The operand for a name [`Self::create_global_step`] looks up.
    fn push_known_name(
        &mut self,
        inner_name: CompiledValue,
        known_place: Option<KnownPlace>,
    ) -> CompiledValue {
        self.global_name_items.push((inner_name, known_place));
        CompiledValue {
            value_operand: ValueOperand::ConstantItem(
                GLOBAL_NAME_BASE + self.global_name_items.len() as u32 - 1,
            ),
            read_line: 0,
        }
    }

    /// Before the first instruction that finds a variable by a name that
    /// waits ([`BlockCompiler::compile_steady_name`]): the name is made a
    /// string there, where PHP makes it one, with the warning of an
    /// array or of NAN. The instructions after it read that string, so
    /// the warning comes once.
    #[inline(never)]
    fn settle_waiting_name(&mut self, code_instruction: CodeInstruction, line_number: u32) {
        let (CodeInstruction::ReadByName { name_operand, .. }
        | CodeInstruction::WriteByName { name_operand, .. }
        | CodeInstruction::LinkByName { name_operand, .. }
        | CodeInstruction::UnsetByName { name_operand, .. }) = code_instruction
        else {
            return;
        };
        let Some(waiting_index) = self
            .waiting_name_items
            .iter()
            .position(|&(settled_slot, _)| name_operand == ValueOperand::SlotValue(settled_slot))
        else {
            return;
        };
        let (settled_slot, source_operand) = self.waiting_name_items.swap_remove(waiting_index);
        self.settle_late_reads(&[Some(CompiledValue {
            value_operand: source_operand,
            read_line: 0,
        })]);
        self.emit_instruction(
            CodeInstruction::CastValue {
                cast_kind: CastKind::JoinedPart,
                target_slot: settled_slot,
                source_operand,
            },
            create_place(line_number, [0, 0]),
        );
    }

    fn allocate_temporary(&mut self) -> u32 {
        self.slot_count += 1;
        self.slot_count - 1
    }

    /// The operand for a value written in the script.
    fn add_constant(&mut self, script_constant: ScriptConstant) -> ValueOperand {
        if let ScriptConstant::IntegerNumber(integer_value) = script_constant {
            return ValueOperand::ConstantValue(integer_value);
        }
        ValueOperand::ConstantItem(self.find_constant_index(script_constant))
    }

    /// The operand for a string written in the script: no memory is taken
    /// for one that is there already.
    fn add_text(&mut self, text_bytes: &[u8]) -> ValueOperand {
        let constant_key = find_text_key(text_bytes);
        let same_index = self.find_same_constant(constant_key, |known_constant| {
            matches!(known_constant, ScriptConstant::TextBytes(known_bytes)
                if *known_bytes == text_bytes)
        });
        ValueOperand::ConstantItem(same_index.unwrap_or_else(|| {
            self.push_constant(ScriptConstant::TextBytes(text_bytes.to_vec()), constant_key)
        }))
    }

    /// The constant item of a value written in the script, made when
    /// there is none yet.
    fn find_constant_index(&mut self, script_constant: ScriptConstant) -> u32 {
        let constant_key = find_constant_key(&script_constant);
        self.find_same_constant(constant_key, |known_constant| {
            is_same_constant(known_constant, &script_constant)
        })
        .unwrap_or_else(|| self.push_constant(script_constant, constant_key))
    }

    /// The constant item with this key for which `is_same` holds.
    fn find_same_constant(
        &self,
        constant_key: u64,
        is_same: impl Fn(&ScriptConstant) -> bool,
    ) -> Option<u32> {
        // A few keys are compared one by one, which takes less than a map.
        if self.constant_items.len() < MAPPED_CONSTANT_COUNT {
            return (0..)
                .zip(&self.constant_key_items)
                .find(|&(known_index, &known_key)| {
                    known_key == constant_key && is_same(&self.constant_items[known_index as usize])
                })
                .map(|(known_index, _)| known_index);
        }
        self.constant_index_map
            .get(&constant_key)
            .copied()
            .filter(|&known_index| is_same(&self.constant_items[known_index as usize]))
    }

    fn push_constant(&mut self, script_constant: ScriptConstant, constant_key: u64) -> u32 {
        let constant_index = self.constant_items.len() as u32;
        self.constant_items.push(script_constant);
        self.constant_key_items.push(constant_key);
        if self.constant_items.len() == MAPPED_CONSTANT_COUNT {
            // `extend`, not `collect`: in the runtime's piece a collected
            // map brings a sort of its own kind of pair with it.
            self.constant_index_map
                .extend(self.constant_key_items.iter().copied().zip(0..));
        } else if self.constant_items.len() > MAPPED_CONSTANT_COUNT {
            self.constant_index_map.insert(constant_key, constant_index);
        }
        constant_index
    }

    /// The index of a path `__FILE__` or `__DIR__` gives, with the text
    /// joined to it.
    fn find_place_index(&mut self, place_text: &str, added_bytes: &[u8]) -> u32 {
        let known_index = self.place_path_items.iter().position(|place_item| {
            place_item.place_text == place_text && place_item.added_bytes == added_bytes
        });
        known_index.unwrap_or_else(|| {
            self.place_path_items.push(PlaceItem {
                place_text: String::from(place_text),
                added_bytes: added_bytes.to_vec(),
            });
            self.place_path_items.len() - 1
        }) as u32
    }

    /// The value written in the script that an operand stands for.
    fn find_constant(&self, value_operand: ValueOperand) -> Option<ScriptConstant> {
        match value_operand {
            ValueOperand::ConstantValue(integer_value) => {
                Some(ScriptConstant::IntegerNumber(integer_value))
            }
            ValueOperand::ConstantItem(constant_index) => {
                Some(self.constant_items[constant_index as usize].clone())
            }
            ValueOperand::SlotValue(_) => None,
        }
    }

    /// The instruction for `target = left <operation> right`, whose sides
    /// are compiled, in the order PHP looks at them.
    fn emit_written_pair(
        &mut self,
        pair_operation: PairOperation,
        (left_value, right_value): (&ScriptExpression, &ScriptExpression),
        (left_compiled, right_compiled): (CompiledValue, CompiledValue),
        (line_number, target_slot): (u32, u32),
    ) {
        let compiled_sides = turn_sides(
            pair_operation,
            (
                find_side_rank(left_value, left_compiled),
                find_side_rank(right_value, right_compiled),
            ),
            (left_compiled, right_compiled),
        );
        self.emit_pair(pair_operation, compiled_sides, line_number, target_slot);
    }

    /// The instruction for `target = left <operation> right`, with the sides
    /// in the order PHP looks at them ([`turn_sides`]).
    fn emit_pair(
        &mut self,
        pair_operation: PairOperation,
        (left_compiled, right_compiled): (CompiledValue, CompiledValue),
        line_number: u32,
        target_slot: u32,
    ) {
        let (left_operand, right_operand) =
            (left_compiled.value_operand, right_compiled.value_operand);
        self.emit_instruction(
            match pair_operation {
                PairOperation::ComputeArithmetic(arithmetic_operator)
                | PairOperation::ComputeConstant(arithmetic_operator) => {
                    CodeInstruction::ArithmeticValue {
                        arithmetic_operator,
                        target_slot,
                        left_operand,
                        right_operand,
                    }
                }
                PairOperation::JoinText => CodeInstruction::JoinValues {
                    target_slot,
                    left_operand,
                    right_operand,
                },
                PairOperation::CompareBoth(comparison_operator) => CodeInstruction::CompareValues {
                    comparison_operator,
                    target_slot,
                    left_operand,
                    right_operand,
                },
            },
            create_pair_place(line_number, left_compiled, right_compiled),
        );
    }

    /// `left <operation> right` on two values written in the script,
    /// worked out now; `None` when it fails, to fail when it runs.
    fn fold_pair(
        &mut self,
        pair_operation: PairOperation,
        left_operand: ValueOperand,
        right_operand: ValueOperand,
    ) -> Option<ValueOperand> {
        let left_constant = self.find_constant(left_operand)?;
        let right_constant = self.find_constant(right_operand)?;
        let (left_view, right_view) = (
            view_constant(&left_constant),
            view_constant(&right_constant),
        );
        // PHP's warnings are given where it runs: such a value is not
        // worked out now.
        let notice_list = NoticeList::default();
        let folded_constant = match pair_operation {
            PairOperation::ComputeArithmetic(arithmetic_operator)
            | PairOperation::ComputeConstant(arithmetic_operator)
                if let ValueView::TextBytes(left_bytes) = left_view
                    && is_text_operation(arithmetic_operator, left_view, right_view) =>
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
                ScriptConstant::TextBytes(result_bytes)
            }
            PairOperation::ComputeArithmetic(arithmetic_operator)
            | PairOperation::ComputeConstant(arithmetic_operator) => {
                match compute_arithmetic(arithmetic_operator, left_view, right_view, &notice_list)
                    .ok()?
                {
                    NumberValue::IntegerNumber(integer_value) => {
                        ScriptConstant::IntegerNumber(integer_value)
                    }
                    NumberValue::FloatNumber(float_value) => {
                        ScriptConstant::FloatNumber(float_value)
                    }
                }
            }
            PairOperation::CompareBoth(comparison_operator) => ScriptConstant::BooleanValue(
                compare_values(comparison_operator, left_view, right_view),
            ),
            PairOperation::JoinText => {
                let (mut left_buffer, mut right_buffer) =
                    (ValueBuffer::default(), ValueBuffer::default());
                let left_text = format_value(left_view, &mut left_buffer, &notice_list);
                let right_text = format_value(right_view, &mut right_buffer, &notice_list);
                ScriptConstant::TextBytes([left_text, right_text].concat())
            }
        };
        if notice_list.has_notices() {
            return None;
        }
        Some(self.add_constant(folded_constant))
    }

    /// Code that jumps when `condition_value` counts as `jump_when`, and
    /// goes on when not: gives the jumps, for the caller to aim. `&&` and
    /// `||` work out their right side only when the left doesn't decide.
    fn compile_branch(
        &mut self,
        condition_value: &ScriptExpression,
        jump_when: bool,
    ) -> Vec<usize> {
        match condition_value {
            #[cfg(not(nphp_runtime))]
            ScriptExpression::ArePlain {
                slot_items,
                looks_for_handler,
            } => {
                debug_assert!(!jump_when, "it is only the condition of an `if`");
                self.link_count_slot = self.allocate_temporary();
                self.emit_shared_jumps(slot_items, *looks_for_handler, true)
            }
            ScriptExpression::NotValue(negated_value) => {
                self.compile_branch(negated_value, !jump_when)
            }
            ScriptExpression::LogicValue {
                logic_operator,
                left_value,
                right_value,
            } => {
                // `||` is decided by a true left side, `&&` by a false one.
                let decided_when = *logic_operator == LogicOperator::LogicalOr;
                if decided_when == jump_when {
                    let mut jump_items = self.compile_branch(left_value, jump_when);
                    jump_items.extend(self.compile_branch(right_value, jump_when));
                    jump_items
                } else {
                    let skip_jumps = self.compile_branch(left_value, !jump_when);
                    let jump_items = self.compile_branch(right_value, jump_when);
                    let skip_index = self.instruction_items.len() as u32;
                    for jump_index in skip_jumps {
                        self.patch_jump(jump_index, skip_index);
                    }
                    jump_items
                }
            }
            ScriptExpression::CastValue {
                cast_kind: CastKind::BooleanValue,
                inner_value,
                line_number,
            } => {
                let jump_items = self.compile_branch(inner_value, jump_when);
                // A value written in the script (NAN) has no line.
                for &jump_index in &jump_items {
                    let instruction_line = &mut self.place_items[jump_index].instruction_line;
                    if *instruction_line == 0 {
                        *instruction_line = *line_number;
                    }
                }
                jump_items
            }
            ScriptExpression::CheckPresent { checked_items } => {
                let mut missing_jumps = Vec::new();
                for checked_value in checked_items {
                    let read_count = self.count_named_reads();
                    let checked_operand = self.compile_checked(checked_value);
                    match self.release_held_value(read_count, checked_operand, true) {
                        Some(condition_operand) => {
                            missing_jumps.push(self.emit_instruction(
                                CodeInstruction::JumpIfValue {
                                    condition_operand,
                                    jump_when: false,
                                    target_index: 0,
                                },
                                InstructionPlace::default(),
                            ));
                        }
                        None => missing_jumps.extend(self.emit_missing_jump(checked_operand)),
                    }
                }
                self.finish_check(missing_jumps, !jump_when)
            }
            ScriptExpression::CheckEmpty(checked_value) => {
                let (ScriptExpression::VariableRead { .. }
                | ScriptExpression::VariableByName { .. }
                | ScriptExpression::ReadOffset { .. }) = &**checked_value
                else {
                    return self.compile_branch(checked_value, !jump_when);
                };
                let read_count = self.count_named_reads();
                let checked_operand = self.compile_checked(checked_value);
                let checked_operand = self
                    .release_held_value(read_count, checked_operand, false)
                    .unwrap_or(checked_operand);
                // A variable may have no value; what is read has one.
                let mut empty_jumps = Vec::new();
                if let ScriptExpression::VariableRead { variable_slot, .. } = &**checked_value
                    && !self.surely_set_slots.contains(&(*variable_slot as u32))
                {
                    empty_jumps.extend(self.emit_missing_jump(checked_operand));
                }
                empty_jumps.push(self.emit_instruction(
                    CodeInstruction::JumpIfValue {
                        condition_operand: checked_operand,
                        jump_when: false,
                        target_index: 0,
                    },
                    create_place(find_expression_line(checked_value), [0, 0]),
                ));
                self.finish_check(empty_jumps, jump_when)
            }
            ScriptExpression::CompareValues {
                comparison_operator,
                left_value,
                right_value,
                line_number,
            } if !is_constant_expression(condition_value) => {
                if self.named_read_slots.is_some() && may_compare_array(left_value, right_value) {
                    let read_count = self.count_named_reads();
                    let condition_slot = self.allocate_temporary();
                    self.compile_into(condition_value, condition_slot);
                    self.release_named_reads(read_count, None);
                    return vec![self.emit_instruction(
                        CodeInstruction::JumpIfValue {
                            condition_operand: ValueOperand::SlotValue(condition_slot),
                            jump_when,
                            target_index: 0,
                        },
                        InstructionPlace::default(),
                    )];
                }
                let (left_compiled, right_compiled) =
                    self.compile_sides(left_value, right_value, *line_number);
                vec![self.emit_compare_jump(
                    (*comparison_operator, jump_when),
                    (left_compiled, right_compiled),
                    *line_number,
                )]
            }
            // Let go of before the jump, whichever way it goes.
            ScriptExpression::VariableByName { line_number, .. }
                if let Some(read_slots) = &self.named_read_slots =>
            {
                let read_count = read_slots.len();
                let source_operand = self.compile_value(condition_value).value_operand;
                let condition_slot = self.allocate_temporary();
                self.emit_instruction(
                    CodeInstruction::CastValue {
                        cast_kind: CastKind::BooleanValue,
                        target_slot: condition_slot,
                        source_operand,
                    },
                    create_place(*line_number, [0, 0]),
                );
                self.release_named_reads(read_count, None);
                vec![self.emit_instruction(
                    CodeInstruction::JumpIfValue {
                        condition_operand: ValueOperand::SlotValue(condition_slot),
                        jump_when,
                        target_index: 0,
                    },
                    create_place(*line_number, [0, 0]),
                )]
            }
            _ => {
                let start_index = self.instruction_items.len();
                let temporary_start = self.slot_count;
                let read_count = self.count_named_reads();
                let compiled_value = self.compile_condition(condition_value);
                let condition_operand = compiled_value.value_operand;
                if let ScriptExpression::ReadOffset { .. } = condition_value {
                    self.release_named_reads(read_count, None);
                }
                // A comparison into a temporary value just made, then the
                // jump on it (a call whose body gives a comparison): one
                // jump on the comparison, when no jump made here goes past
                // the comparison.
                let end_index = self.instruction_items.len();
                if let ValueOperand::SlotValue(condition_slot) = condition_operand
                    && condition_slot >= temporary_start
                    && end_index > start_index
                    && let CodeInstruction::CompareValues {
                        comparison_operator,
                        target_slot,
                        left_operand,
                        right_operand,
                    } = self.instruction_items[end_index - 1]
                    && target_slot == condition_slot
                    && !self.instruction_items[start_index..end_index].iter().any(
                        |code_instruction| {
                            find_jump_target(*code_instruction) == Some(end_index as u32)
                        },
                    )
                {
                    self.instruction_items[end_index - 1] =
                        if comparison_operator == ComparisonOperator::IsLess && jump_when {
                            CodeInstruction::JumpIfLess {
                                left_operand,
                                right_operand,
                                target_index: 0,
                            }
                        } else {
                            CodeInstruction::JumpIfCompare {
                                comparison_operator,
                                jump_when,
                                left_operand,
                                right_operand,
                                target_index: 0,
                            }
                        };
                    return vec![end_index - 1];
                }
                // Known now: always jumps, or never (NAN fails when it runs).
                if let Some(script_constant) = self.find_constant(condition_operand)
                    && let Some(is_true) = test_constant(&script_constant)
                {
                    if is_true != jump_when {
                        return Vec::new();
                    }
                    return vec![self.emit_instruction(
                        CodeInstruction::JumpTo { target_index: 0 },
                        InstructionPlace::default(),
                    )];
                }
                vec![self.emit_instruction(
                    CodeInstruction::JumpIfValue {
                        condition_operand,
                        jump_when,
                        target_index: 0,
                    },
                    create_place(
                        find_expression_line(condition_value),
                        [compiled_value.read_line, 0],
                    ),
                )]
            }
        }
    }

    /// The jump taken when a comparison gives `jump_when`.
    fn emit_compare_jump(
        &mut self,
        (comparison_operator, jump_when): (ComparisonOperator, bool),
        (left_compiled, right_compiled): (CompiledValue, CompiledValue),
        line_number: u32,
    ) -> usize {
        let (left_operand, right_operand) =
            (left_compiled.value_operand, right_compiled.value_operand);
        if let ValueOperand::ConstantItem(constant_index) = right_operand
            && is_equality(comparison_operator)
            && matches!(
                &self.constant_items[constant_index as usize],
                ScriptConstant::TextBytes(text_bytes) if text_bytes.len() == 1
            )
            && let Some(CodeInstruction::ReadOffset {
                target_slot,
                is_compared,
                ..
            }) = self.instruction_items.last_mut()
            && left_operand == ValueOperand::SlotValue(*target_slot)
        {
            *is_compared = true;
        }
        let jump_instruction = if comparison_operator == ComparisonOperator::IsLess && jump_when {
            CodeInstruction::JumpIfLess {
                left_operand,
                right_operand,
                target_index: 0,
            }
        } else {
            CodeInstruction::JumpIfCompare {
                comparison_operator,
                jump_when,
                left_operand,
                right_operand,
                target_index: 0,
            }
        };
        self.emit_instruction(
            jump_instruction,
            create_pair_place(line_number, left_compiled, right_compiled),
        )
    }

    /// A jump taken when a variable or what was read has no value, or is
    /// `null`; none for a value that is there for sure.
    fn emit_missing_jump(&mut self, checked_operand: ValueOperand) -> Option<usize> {
        let ValueOperand::SlotValue(checked_slot) = checked_operand else {
            return None;
        };
        Some(self.emit_instruction(
            CodeInstruction::JumpIfPresent {
                checked_slot,
                jump_when: false,
                target_index: 0,
            },
            InstructionPlace::default(),
        ))
    }

    /// The end of `isset` or `empty` in a branch: `found_jumps` are taken
    /// when the answer is known early, which is when the branch jumps
    /// (`jumps_when_found`) or goes on.
    fn finish_check(&mut self, found_jumps: Vec<usize>, jumps_when_found: bool) -> Vec<usize> {
        if jumps_when_found {
            return found_jumps;
        }
        let other_jump = self.emit_instruction(
            CodeInstruction::JumpTo { target_index: 0 },
            InstructionPlace::default(),
        );
        let next_index = self.instruction_items.len() as u32;
        for jump_index in found_jumps {
            self.patch_jump(jump_index, next_index);
        }
        vec![other_jump]
    }

    /// Aims a jump made by [`Self::compile_branch`] or a `JumpTo`.
    fn patch_jump(&mut self, jump_index: usize, target_index: u32) {
        if target_index as usize == self.instruction_items.len() {
            self.known_types.forget_after(jump_index);
        }
        // Code that may not have run meets the code after it here.
        self.known_array_items.clear();
        self.aim_jump(jump_index, target_index);
    }

    /// Has the jump go to the label, once that has a place.
    fn aim_label_jump(&mut self, jump_index: usize, label_index: usize) {
        let label_place = self.label_place_map.entry(label_index).or_default();
        match label_place.place_index {
            Some(place_index) => self.patch_jump(jump_index, place_index),
            None => label_place.waiting_jumps.push(jump_index),
        }
    }

    /// The jumps taken when one of the variables is a reference that
    /// something else has too (one that nothing else has is the variable's
    /// plain value again, as PHP makes no difference between them), or, with
    /// `looks_for_handler`, a handler of errors is set.
    #[cfg(not(nphp_runtime))]
    fn emit_shared_jumps(
        &mut self,
        slot_items: &[u32],
        looks_for_handler: bool,
        starts_loop: bool,
    ) -> Vec<usize> {
        let mut jump_items = Vec::new();
        // The value a variable has back may be another.
        self.known_array_items.clear();
        let mut left_slots = slot_items;
        while let Some(&first_slot) = left_slots.first() {
            let near_count = left_slots.partition_point(|&slot| slot - first_slot < u64::BITS);
            let slot_bits = left_slots[..near_count]
                .iter()
                .fold(0, |slot_bits, &slot| slot_bits | 1 << (slot - first_slot));
            left_slots = &left_slots[near_count..];
            // One count is for one list of slots.
            let is_whole = near_count == slot_items.len();
            jump_items.push(self.emit_instruction(
                CodeInstruction::JumpIfShared {
                    starts_loop,
                    looks_for_handler: looks_for_handler && jump_items.is_empty(),
                    first_slot,
                    slot_bits,
                    count_slot: if is_whole {
                        self.link_count_slot
                    } else {
                        NO_RESULT_SLOT
                    },
                    target_index: 0,
                },
                InstructionPlace::default(),
            ));
        }
        jump_items
    }

    fn aim_jump(&mut self, jump_index: usize, target_index: u32) {
        change_jump_target(&mut self.instruction_items[jump_index], target_index);
    }

    fn compile_statement_list(&mut self, statement_list: &[ScriptStatement]) {
        // What a list of statements starts and ends with may be jumped to.
        self.known_array_items.clear();
        let was_keeping = self.keeps_known_arrays;
        for script_statement in statement_list {
            let (is_straight, is_steady) = match script_statement {
                ScriptStatement::PrintText(_) => (true, true),
                ScriptStatement::EchoValue { echo_value, .. } => {
                    (true, !is_changing_variables(echo_value))
                }
                // The value a call gives is worked out once, after the
                // statements before it.
                ScriptStatement::ReturnValue {
                    return_value: Some(return_value),
                    ..
                } => (true, !is_changing_variables(return_value)),
                ScriptStatement::EvaluateExpression(script_expression) => {
                    let is_steady = match script_expression {
                        ScriptExpression::AssignVariable {
                            variable_slot,
                            assigned_value,
                            ..
                        } => {
                            self.root_assign_slot = Some(*variable_slot as u32);
                            !is_changing_variables(assigned_value)
                        }
                        ScriptExpression::CombineAssign {
                            assign_target: AssignTarget::VariableSlot(_),
                            right_value,
                            ..
                        } => !is_changing_variables(right_value),
                        _ => false,
                    };
                    (true, is_steady)
                }
                _ => (false, false),
            };
            // A statement that branches or loops: its own values run more
            // than once, or after code that may not have run.
            if !is_straight {
                self.known_array_items.clear();
            }
            self.keeps_known_arrays = is_straight;
            self.is_statement_steady = is_steady;
            self.compile_statement(script_statement);
            self.is_statement_steady = false;
            self.root_assign_slot = None;
            if !is_straight {
                self.known_array_items.clear();
            }
        }
        self.keeps_known_arrays = was_keeping;
        self.known_array_items.clear();
    }

    /// The array `variable_slot` was given and still holds, when what it
    /// holds is known here ([`KnownArray`]).
    fn find_known_array(&self, variable_slot: u32) -> Option<&KnownArray> {
        if !self.keeps_known_arrays {
            return None;
        }
        let known_array = self
            .known_array_items
            .iter()
            .rev()
            .find(|known_array| known_array.variable_slot == variable_slot)?;
        let later_instructions = self.instruction_items.get(known_array.start_index..)?;
        (later_instructions.len() <= MAX_KNOWN_DISTANCE
            && later_instructions
                .iter()
                .all(|&later_instruction| is_keeping_array(known_array, later_instruction)))
        .then_some(known_array)
    }

    /// Whether an array written in the script can be a [`KnownArray`] of
    /// `variable_slot`: the variables it reads are added to `read_slots`,
    /// and its elements counted in `element_count`.
    fn is_known_literal(
        &self,
        element_items: &[ArrayElement],
        variable_slot: u32,
        (read_slots, element_count): (&mut Vec<u32>, &mut usize),
        depth_left: usize,
    ) -> bool {
        *element_count += element_items.len();
        if element_items.is_empty()
            || *element_count > MAX_KNOWN_ELEMENTS
            || find_key_kind(element_items).is_none()
        {
            return false;
        }
        element_items
            .iter()
            .all(|array_element| match &array_element.element_value {
                ScriptExpression::ConstantValue(script_constant) => {
                    !matches!(script_constant, ScriptConstant::ArrayItems(_))
                }
                ScriptExpression::VariableRead {
                    variable_slot: read_slot,
                    ..
                } => {
                    let read_slot = *read_slot as u32;
                    read_slots.push(read_slot);
                    read_slot != variable_slot && self.surely_set_slots.contains(&read_slot)
                }
                ScriptExpression::ArrayLiteral {
                    element_items: inner_items,
                    ..
                } => {
                    depth_left > 0
                        && self.is_known_literal(
                            inner_items,
                            variable_slot,
                            (read_slots, element_count),
                            depth_left - 1,
                        )
                }
                _ => false,
            })
    }

    /// After `$variable = [...]`, a statement of its own: the array is
    /// known from here on, when it can be ([`KnownArray`]).
    fn keep_known_array(&mut self, variable_slot: u32, element_items: &[ArrayElement]) {
        self.known_array_items
            .retain(|known_array| known_array.variable_slot != variable_slot);
        let mut read_slots = Vec::new();
        let mut element_count = 0;
        if !self.keeps_known_arrays
            || !self.is_known_literal(
                element_items,
                variable_slot,
                (&mut read_slots, &mut element_count),
                MAX_KNOWN_DEPTH,
            )
        {
            return;
        }
        if self.known_array_items.len() >= MAX_KNOWN_ARRAYS {
            self.known_array_items.remove(0);
        }
        self.known_array_items.push(KnownArray {
            variable_slot,
            start_index: self.instruction_items.len(),
            element_items: element_items.to_vec(),
            read_slots,
        });
    }

    /// The elements `...<value>` adds, when they are known: those of an
    /// array written there, or of a [`KnownArray`].
    fn find_spread_elements(&self, spread_value: &ScriptExpression) -> Option<&[ArrayElement]> {
        match spread_value {
            ScriptExpression::VariableRead { variable_slot, .. } => self
                .find_known_array(*variable_slot as u32)
                .map(|known_array| &known_array.element_items[..]),
            _ => None,
        }
    }

    /// `[...$first, <value>, ...$second]` as an array with no `...`, when
    /// what each `...` adds is known: a list when no element has a key,
    /// or a table whose keys all stay strings, where a later key takes
    /// the place of the same one before it, as PHP's `...` does.
    fn flatten_array_spreads(&self, element_items: &[ArrayElement]) -> Option<Vec<ArrayElement>> {
        let mut flat_items: Vec<ArrayElement> = Vec::new();
        // Which of them the array's own elements are: their values may
        // do more than read, so each is worked out, and none is dropped.
        let mut own_count = 0;
        let mut is_keyed = None;
        for array_element in element_items {
            let added_items = match array_element.is_spread {
                true => self.find_spread_elements(&array_element.element_value)?,
                false => core::slice::from_ref(array_element),
            };
            for added_element in added_items {
                let key_bytes = match &added_element.key_value {
                    Some(key_value) => Some(find_plain_key(key_value)?),
                    None => None,
                };
                if *is_keyed.get_or_insert(key_bytes.is_some()) != key_bytes.is_some()
                    || flat_items.len() >= MAX_KNOWN_ELEMENTS
                {
                    return None;
                }
                let same_index = key_bytes.and_then(|key_bytes| {
                    flat_items.iter().position(|flat_element| {
                        flat_element.key_value.as_ref().and_then(find_plain_key) == Some(key_bytes)
                    })
                });
                match same_index {
                    // The value it takes the place of is never worked out.
                    Some(same_index) => {
                        if own_count > 0 || !array_element.is_spread {
                            return None;
                        }
                        flat_items[same_index].element_value = added_element.element_value.clone();
                    }
                    None => flat_items.push(ArrayElement {
                        is_spread: false,
                        ..added_element.clone()
                    }),
                }
            }
            own_count += usize::from(!array_element.is_spread);
        }
        Some(flat_items)
    }

    /// The values of a call with `...<value>` among them, as a call that
    /// writes each: when what every `...` adds is a list that is known.
    fn flatten_call_spreads(
        &self,
        argument_items: &[ScriptExpression],
    ) -> Option<Vec<ScriptExpression>> {
        let mut flat_items = Vec::new();
        for argument_value in argument_items {
            let ScriptExpression::SpreadValue { spread_value, .. } = argument_value else {
                flat_items.push(argument_value.clone());
                continue;
            };
            let added_items = match &**spread_value {
                ScriptExpression::ArrayLiteral { element_items, .. } => &element_items[..],
                other_value => self.find_spread_elements(other_value)?,
            };
            if find_key_kind(added_items) != Some(false)
                || flat_items.len() + added_items.len() > MAX_KNOWN_ELEMENTS
            {
                return None;
            }
            flat_items.extend(
                added_items
                    .iter()
                    .map(|added_element| added_element.element_value.clone()),
            );
        }
        Some(flat_items)
    }

    /// What `script_expression` is worth as an expression that reads no
    /// array, when it reads a [`KnownArray`]: `$pair[0]`, `count($pair)`,
    /// `[...$pair, 3]` and `add_pair(...$pair)`.
    fn find_known_value(&self, script_expression: &ScriptExpression) -> Option<ScriptExpression> {
        match script_expression {
            ScriptExpression::ReadOffset { .. } if !self.known_array_items.is_empty() => {
                let mut key_values = Vec::new();
                let mut container_value = script_expression;
                let mut read_line = 0;
                while let ScriptExpression::ReadOffset {
                    container_value: inner_container,
                    key_value,
                    line_number,
                } = container_value
                {
                    key_values.push(&**key_value);
                    read_line = read_line.max(*line_number);
                    container_value = inner_container;
                }
                let ScriptExpression::VariableRead { variable_slot, .. } = container_value else {
                    return None;
                };
                let known_array = self.find_known_array(*variable_slot as u32)?;
                let mut element_items = &known_array.element_items[..];
                let mut found_value = None;
                for key_value in key_values.into_iter().rev() {
                    if found_value.is_some() {
                        return None;
                    }
                    match &find_known_element(element_items, key_value)?.element_value {
                        ScriptExpression::ArrayLiteral {
                            element_items: inner_items,
                            ..
                        } => element_items = inner_items,
                        // Read here: what it warns of names this line.
                        ScriptExpression::VariableRead { variable_slot, .. } => {
                            found_value = Some(ScriptExpression::VariableRead {
                                variable_slot: *variable_slot,
                                line_number: read_line,
                            });
                        }
                        other_value => found_value = Some(other_value.clone()),
                    }
                }
                found_value
            }
            ScriptExpression::CallByName {
                name_value,
                argument_items,
                find_kind: FindKind::VariableCall,
                ..
            } if !self.known_array_items.is_empty()
                && let [
                    ScriptExpression::VariableRead {
                        variable_slot: counted_slot,
                        ..
                    },
                ] = &argument_items[..]
                && let Some(COUNT_FUNCTION | SIZE_FUNCTION) = find_own_number(name_value) =>
            {
                let known_array = self.find_known_array(*counted_slot as u32)?;
                Some(ScriptExpression::ConstantValue(
                    ScriptConstant::IntegerNumber(known_array.element_items.len() as i64),
                ))
            }
            ScriptExpression::ArrayLiteral {
                element_items,
                line_number,
            } if !self.known_array_items.is_empty()
                && element_items
                    .iter()
                    .any(|array_element| array_element.is_spread) =>
            {
                Some(ScriptExpression::ArrayLiteral {
                    element_items: self.flatten_array_spreads(element_items)?,
                    line_number: *line_number,
                })
            }
            ScriptExpression::CallFunction {
                function_index,
                written_name,
                argument_items,
                argument_lines,
                line_number,
            } if has_spread(argument_items) && self.spread_sharing.is_none() => {
                Some(ScriptExpression::CallFunction {
                    function_index: *function_index,
                    written_name: written_name.clone(),
                    argument_items: self.flatten_call_spreads(argument_items)?,
                    argument_lines: argument_lines.clone(),
                    line_number: *line_number,
                })
            }
            _ => None,
        }
    }

    /// Prints text outside the tags.
    fn emit_text(&mut self, text_bytes: Vec<u8>) {
        let text_index = self.text_items.len() as u32;
        self.text_items.push(text_bytes);
        self.emit_instruction(
            CodeInstruction::PrintText { text_index },
            InstructionPlace::default(),
        );
    }

    /// Lets go of the values read by name since `start_count` of them were:
    /// an array that is still held would be copied when it is written.
    fn release_named_reads(&mut self, start_count: usize, kept_operand: Option<ValueOperand>) {
        let Some(read_slots) = &mut self.named_read_slots else {
            return;
        };
        for read_slot in read_slots.split_off(start_count.min(read_slots.len())) {
            if kept_operand != Some(ValueOperand::SlotValue(read_slot)) {
                self.release_temporary(read_slot);
            }
        }
    }

    /// How many values were read by name in the statement so far.
    fn count_named_reads(&self) -> usize {
        self.named_read_slots.as_ref().map_or(0, Vec::len)
    }

    /// Lets go of what a condition read by name, before its jump: the
    /// statements after it may write an array it looked at. When that is
    /// `checked_operand` itself, gives whether it has a value
    /// (`tests_present`), or counts as true.
    fn release_held_value(
        &mut self,
        read_count: usize,
        checked_operand: ValueOperand,
        tests_present: bool,
    ) -> Option<ValueOperand> {
        let read_slots = self.named_read_slots.as_ref()?;
        let is_held = matches!(checked_operand, ValueOperand::SlotValue(checked_slot)
            if read_slots[read_count..].contains(&checked_slot));
        let condition_operand = if is_held {
            let condition_slot = self.allocate_temporary();
            let look_instruction = if tests_present {
                CodeInstruction::CompareValues {
                    comparison_operator: ComparisonOperator::NotIdentical,
                    target_slot: condition_slot,
                    left_operand: checked_operand,
                    right_operand: self.add_constant(ScriptConstant::NullValue),
                }
            } else {
                CodeInstruction::CastValue {
                    cast_kind: CastKind::BooleanValue,
                    target_slot: condition_slot,
                    source_operand: checked_operand,
                }
            };
            self.emit_instruction(look_instruction, InstructionPlace::default());
            Some(ValueOperand::SlotValue(condition_slot))
        } else {
            None
        };
        self.release_named_reads(read_count, None);
        condition_operand
    }

    fn compile_statement(&mut self, script_statement: &ScriptStatement) {
        let read_count = self.count_named_reads();
        self.compile_plain_statement(script_statement);
        debug_assert!(self.late_read_items.is_empty(), "a read nothing waits for");
        self.release_named_reads(read_count, None);
    }

    fn compile_plain_statement(&mut self, script_statement: &ScriptStatement) {
        match script_statement {
            ScriptStatement::PrintText(text_bytes) => {
                self.emit_text(text_bytes.clone());
            }
            ScriptStatement::EchoValue {
                echo_value,
                line_number,
            } => {
                let compiled_value = self.compile_value(echo_value);
                self.emit_instruction(
                    CodeInstruction::EchoValue {
                        echo_operand: compiled_value.value_operand,
                    },
                    create_place(*line_number, [compiled_value.read_line, 0]),
                );
            }
            ScriptStatement::UnsetVariable {
                assign_target,
                line_number,
            } => self.compile_unset(assign_target, *line_number),
            ScriptStatement::EvaluateExpression(script_expression) => {
                self.compile_effect(script_expression)
            }
            ScriptStatement::IfBranch {
                branch_items,
                else_list,
            } => {
                // Each condition jumps past its block when false; each block
                // but the last jumps to the end.
                let mut end_jumps = Vec::new();
                // What a branch gives a value stays in that branch.
                let mut branch_start = self.enter_branch();
                for (branch_index, condition_branch) in branch_items.iter().enumerate() {
                    let false_jumps = self.compile_branch(&condition_branch.condition_value, false);
                    self.compile_statement_list(&condition_branch.body_list);
                    self.leave_branch(&mut branch_start);
                    let is_last = branch_index + 1 == branch_items.len() && else_list.is_empty();
                    if !is_last {
                        end_jumps.push(self.emit_instruction(
                            CodeInstruction::JumpTo { target_index: 0 },
                            InstructionPlace::default(),
                        ));
                    }
                    let next_index = self.instruction_items.len() as u32;
                    for jump_index in false_jumps {
                        self.patch_jump(jump_index, next_index);
                    }
                }
                self.compile_statement_list(else_list);
                self.leave_branch(&mut branch_start);
                let end_index = self.instruction_items.len() as u32;
                for jump_index in end_jumps {
                    self.patch_jump(jump_index, end_index);
                }
            }
            ScriptStatement::WhileLoop {
                condition_value,
                body_list,
                line_number,
            } => {
                // goto condition; body: ...; condition: if true goto body.
                let jump_index = self.emit_jump();
                let body_index = self.find_next_index();
                self.known_types.forget_all();
                // The body may not run, and the condition runs first; it
                // also runs after the body.
                self.forget_reached(None);
                let mut branch_start = self.enter_branch();
                self.level_items.push(LevelJumps::default());
                self.compile_statement_list(body_list);
                self.leave_branch(&mut branch_start);
                self.patch_jump_here(jump_index);
                let leave_jumps = self.end_loop_body();
                self.compile_loop_end(Some(condition_value), body_index, *line_number);
                self.land_jumps(leave_jumps);
            }
            ScriptStatement::DoLoop {
                body_list,
                condition_value,
                line_number,
            } => {
                // body: ...; condition: if true goto body. What the body
                // gives a value may be skipped by a `continue`.
                let body_index = self.find_next_index();
                self.known_types.forget_all();
                self.forget_reached(None);
                let mut branch_start = self.enter_branch();
                self.level_items.push(LevelJumps::default());
                self.compile_statement_list(body_list);
                self.leave_branch(&mut branch_start);
                let leave_jumps = self.end_loop_body();
                self.compile_loop_end(Some(condition_value), body_index, *line_number);
                self.land_jumps(leave_jumps);
            }
            ScriptStatement::ForLoop {
                start_items,
                condition_items,
                step_items,
                body_list,
                line_number,
            } => {
                // start; goto condition; body: ...; step; condition: if
                // left < right goto body. One jump per turn of the loop.
                for start_expression in start_items {
                    self.compile_effect(start_expression);
                }
                // With no condition, the body is next.
                let start_jump = (!condition_items.is_empty()).then(|| self.emit_jump());
                let body_index = self.find_next_index();
                self.known_types.forget_all();
                // The body and the step may not run, and the condition
                // runs first. What the step gives a value has it again.
                let stepped_slot = match &step_items[..] {
                    [
                        ScriptExpression::StepVariable {
                            assign_target: AssignTarget::VariableSlot(variable_slot),
                            ..
                        },
                    ] if !condition_items.iter().any(is_changing_variables) => {
                        Some(*variable_slot as u32)
                    }
                    _ => None,
                };
                self.forget_reached(stepped_slot);
                let mut branch_start = self.enter_branch();
                self.level_items.push(LevelJumps::default());
                self.compile_statement_list(body_list);
                let leave_jumps = self.end_loop_body();
                for step_expression in step_items {
                    self.compile_effect(step_expression);
                }
                self.leave_branch(&mut branch_start);
                if let Some(start_jump) = start_jump {
                    self.patch_jump_here(start_jump);
                }
                let (last_condition, first_conditions) = match condition_items.split_last() {
                    Some((last_condition, first_conditions)) => {
                        (Some(last_condition), first_conditions)
                    }
                    None => (None, &[][..]),
                };
                for condition_value in first_conditions {
                    self.compile_effect(condition_value);
                }
                self.compile_loop_end(last_condition, body_index, *line_number);
                self.land_jumps(leave_jumps);
            }
            ScriptStatement::SwitchBranch {
                subject_value,
                case_items,
                line_number,
            } => self.compile_switch(subject_value, case_items, *line_number),
            ScriptStatement::WalkArray {
                walked_value,
                value_target,
                key_target,
                body_list,
                line_number,
            } => {
                let array_walk = if value_target.has_shared_target() {
                    self.start_shared_walk(
                        walked_value,
                        value_target,
                        key_target.as_ref(),
                        *line_number,
                    )
                } else {
                    let walked_compiled = self.compile_value(walked_value);
                    self.start_walk(
                        walked_compiled,
                        value_target,
                        key_target.as_ref(),
                        *line_number,
                    )
                };
                self.compile_statement_list(body_list);
                self.finish_walk(array_walk);
            }
            ScriptStatement::LeaveLoop { level_count } => {
                self.release_walks(*level_count as usize - 1);
                let jump_index = self.emit_jump();
                self.find_level(*level_count).leave_jumps.push(jump_index);
            }
            ScriptStatement::ContinueLoop { level_count } => {
                self.release_walks(*level_count as usize - 1);
                let jump_index = self.emit_jump();
                self.find_level(*level_count)
                    .continue_jumps
                    .push(jump_index);
            }
            ScriptStatement::DeclareFunction {
                function_index,
                line_number,
            } => {
                self.emit_instruction(
                    CodeInstruction::DeclareFunction {
                        function_index: *function_index as u32,
                    },
                    create_place(*line_number, [0, 0]),
                );
            }
            ScriptStatement::LinkVariable(linked_variable) => {
                self.compile_link(linked_variable);
            }
            #[cfg(not(nphp_runtime))]
            ScriptStatement::LeavePlain {
                slot_items,
                looks_for_handler,
                label_index,
            } => {
                let jump_items = self.emit_shared_jumps(slot_items, *looks_for_handler, false);
                for jump_index in jump_items {
                    self.aim_label_jump(jump_index, *label_index);
                }
            }
            #[cfg(not(nphp_runtime))]
            ScriptStatement::ShareWalk(walk_number) => {
                self.next_walk_number = Some(*walk_number);
            }
            ScriptStatement::PlaceLabel(label_index) => {
                // A `goto` may come from where no variable has a value.
                self.surely_set_slots.clear();
                self.known_types.forget_all();
                let next_index = self.find_next_index();
                let label_place = self.label_place_map.entry(*label_index).or_default();
                label_place.place_index = Some(next_index);
                for jump_index in core::mem::take(&mut label_place.waiting_jumps) {
                    self.patch_jump(jump_index, next_index);
                }
            }
            ScriptStatement::JumpToLabel {
                label_index,
                line_number,
            } => {
                // Going back, it is where the time limit stops a loop.
                let jump_index = self.emit_instruction(
                    CodeInstruction::JumpTo { target_index: 0 },
                    create_place(*line_number, [0, 0]),
                );
                self.aim_label_jump(jump_index, *label_index);
            }
            ScriptStatement::ReturnValue {
                return_value,
                line_number,
            } => {
                let compiled_value = match return_value {
                    Some(return_value) => self.compile_value(return_value),
                    None => CompiledValue {
                        value_operand: self.add_constant(ScriptConstant::NullValue),
                        read_line: 0,
                    },
                };
                let compiled_value = if return_value
                    .as_ref()
                    .is_some_and(ScriptExpression::is_shared_element)
                {
                    self.check_given_reference(compiled_value, *line_number)
                } else {
                    self.check_returned(compiled_value, *line_number)
                };
                let return_operand = compiled_value.value_operand;
                // A function's frame ends with it, and a file's goes on.
                if !self.is_compiling_body {
                    self.release_walks(self.level_items.len());
                } else {
                    self.end_shared_walks();
                    // It may be copied into the frame that calls it.
                    self.release_named_reads(0, Some(return_operand));
                }
                self.emit_instruction(
                    if self.is_compiling_body {
                        CodeInstruction::ReturnValue { return_operand }
                    } else {
                        CodeInstruction::ReturnFromFile { return_operand }
                    },
                    create_place(*line_number, [compiled_value.read_line, 0]),
                );
            }
        }
    }

    /// [`Self::check_returned`] in a function that gives a reference, whose
    /// value is what the type is checked of.
    #[cold]
    #[inline(never)]
    fn check_given_reference(
        &mut self,
        compiled_value: CompiledValue,
        line_number: u32,
    ) -> CompiledValue {
        let ValueOperand::SlotValue(reference_slot) = compiled_value.value_operand else {
            unreachable!("a reference is in a slot")
        };
        let held_slot = self.read_reference(reference_slot);
        let instruction_count = self.instruction_items.len();
        let checked_value = self.check_returned(
            CompiledValue {
                value_operand: ValueOperand::SlotValue(held_slot),
                read_line: 0,
            },
            line_number,
        );
        if self.instruction_items.len() == instruction_count {
            // It says no type: nothing was checked.
            self.instruction_items.pop();
            self.place_items.pop();
        } else {
            self.emit_instruction(
                CodeInstruction::WriteShared {
                    variable_slot: reference_slot,
                    source_operand: checked_value.value_operand,
                },
                InstructionPlace::default(),
            );
        }
        self.release_temporary(held_slot);
        compiled_value
    }

    /// [`CodeInstruction::BindResult`].
    fn bind_result(
        &mut self,
        target_slot: u32,
        source_slot: u32,
        (notice_text, line_number): (Option<&str>, u32),
    ) {
        let text_index = notice_text.map(|notice_text| {
            self.text_items.push(notice_text.as_bytes().to_vec());
            self.text_items.len() as u32 - 1
        });
        self.emit_instruction(
            CodeInstruction::BindResult {
                target_slot,
                source_slot,
                text_index,
            },
            create_place(line_number, [0, 0]),
        );
    }

    /// What a call gives, as what is done with it needs it.
    #[cold]
    #[inline(never)]
    fn compile_shared_call(&mut self, shared_call: &SharedCall, target_slot: u32) {
        let result_slot = self.allocate_temporary();
        self.compile_into(&shared_call.call_expression, result_slot);
        let notice_text = shared_call.shared_use.find_notice();
        if notice_text.is_some() {
            self.bind_result(
                NO_RESULT_SLOT,
                result_slot,
                (notice_text, shared_call.line_number),
            );
        }
        self.emit_instruction(
            match shared_call.shared_use {
                SharedUse::ReadValue => CodeInstruction::ReadShared {
                    target_slot,
                    variable_slot: result_slot,
                    frame_index: self.current_frame_index,
                    is_quiet: true,
                    is_taken: false,
                },
                _ => CodeInstruction::ShareSlot {
                    target_slot,
                    source_slot: result_slot,
                },
            },
            InstructionPlace::default(),
        );
        // A reference kept there would count as one of the script's.
        self.release_reference(result_slot);
        self.release_temporary(result_slot);
    }

    /// Lets go of the reference or the array in a temporary value.
    fn release_reference(&mut self, reference_slot: u32) {
        self.emit_instruction(
            CodeInstruction::UnsetSlot {
                variable_slot: reference_slot,
                keeps_room: false,
            },
            InstructionPlace::default(),
        );
    }

    /// `<target> = &<call>`; the slot of its value, if `gives_value`.
    #[cold]
    #[inline(never)]
    fn compile_shared_result(&mut self, assign_shared: &AssignShared, gives_value: bool) -> u32 {
        let AssignShared {
            assign_target,
            source_value: ScriptExpression::SharedCall(shared_call),
            line_number,
        } = assign_shared
        else {
            unreachable!("only a call is assigned so")
        };
        let place_items = match assign_target {
            AssignTarget::TextOffset {
                base_target,
                key_items,
                ..
            } => Some((base_target, self.compile_key_list(base_target, key_items))),
            _ => None,
        };
        let named_target = match assign_target {
            AssignTarget::NamedVariable {
                name_value,
                line_number,
            } if find_shared_slot(assign_target).is_none() => {
                Some((self.compile_value(name_value), *line_number))
            }
            _ => None,
        };
        let result_slot = self.allocate_temporary();
        self.compile_into(&shared_call.call_expression, result_slot);
        let target_slot = find_shared_slot(assign_target).unwrap_or(NO_RESULT_SLOT);
        if target_slot == NO_RESULT_SLOT || !self.retarget_reference(result_slot, target_slot) {
            self.bind_result(
                target_slot,
                result_slot,
                (shared_call.shared_use.find_notice(), *line_number),
            );
        }
        let value_slot = match gives_value {
            true => self.read_reference(match target_slot {
                NO_RESULT_SLOT => result_slot,
                _ => target_slot,
            }),
            false => NO_RESULT_SLOT,
        };
        if let Some((base_target, (name_operand, compiled_items))) = place_items {
            self.emit_reference_store(
                (base_target, name_operand),
                &compiled_items,
                (result_slot, *line_number),
            );
            self.release_reference(result_slot);
        }
        if let Some((name_compiled, line_number)) = named_target {
            self.emit_name_link(name_compiled, (result_slot, true), line_number);
        }
        value_slot
    }

    /// Whether the last instruction took an element's reference for
    /// `result_slot`: it gives it to the variable in `target_slot` itself
    /// then, as `$target = &$list[$key]` does.
    fn retarget_reference(&mut self, result_slot: u32, target_slot: u32) -> bool {
        let Some(share_index) = self.instruction_items.iter().rposition(|code_instruction| {
            // A copied call lets go of its temporary values after it.
            match *code_instruction {
                CodeInstruction::PathKey { .. } => false,
                CodeInstruction::UnsetSlot { variable_slot, .. } => {
                    variable_slot < self.variable_count
                        || [result_slot, target_slot].contains(&variable_slot)
                }
                _ => true,
            }
        }) else {
            return false;
        };
        let CodeInstruction::ChangePath {
            result_slot: taken_slot,
            container_slot,
            path_action: PathAction::TakeReference,
            ..
        } = &mut self.instruction_items[share_index]
        else {
            return false;
        };
        if *taken_slot != result_slot || *container_slot == target_slot {
            return false;
        }
        *taken_slot = target_slot;
        self.note_types(self.instruction_items[share_index]);
        true
    }

    /// A jump to aim later.
    fn emit_jump(&mut self) -> usize {
        self.emit_instruction(
            CodeInstruction::JumpTo { target_index: 0 },
            InstructionPlace::default(),
        )
    }

    /// The index of the next instruction.
    fn find_next_index(&self) -> u32 {
        self.instruction_items.len() as u32
    }

    /// Aims a jump at the next instruction.
    fn patch_jump_here(&mut self, jump_index: usize) {
        self.patch_jump(jump_index, self.find_next_index());
    }

    /// The loop or `switch` a `break` or `continue` of `level_count`
    /// levels leaves.
    fn find_level(&mut self, level_count: u32) -> &mut LevelJumps {
        let level_index = self.level_items.len() - level_count as usize;
        &mut self.level_items[level_index]
    }

    /// `foreach` up to its body, over a value worked out.
    fn start_walk(
        &mut self,
        walked_compiled: CompiledValue,
        value_target: &AssignTarget,
        key_target: Option<&AssignTarget>,
        line_number: u32,
    ) -> ArrayWalk {
        let list_slot = self.allocate_walk();
        self.emit_instruction(
            CodeInstruction::StartWalk {
                list_slot,
                source_operand: walked_compiled.value_operand,
                is_moved: walked_compiled.is_moved(),
            },
            create_place(line_number, [walked_compiled.read_line, 0]),
        );
        // goto next; body: ...; next: if there is one goto body.
        let start_jump = self.emit_jump();
        let body_index = self.find_next_index();
        self.known_types.forget_all();
        self.forget_reached(None);
        let branch_start = self.enter_branch();
        self.level_items.push(LevelJumps {
            walked_slot: Some(list_slot),
            ..LevelJumps::default()
        });
        // PHP gives the value its place first, then the key.
        let value_slot = self.find_walked_slot(value_target, true);
        let key_slot = key_target.map_or(NO_RESULT_SLOT, |key_target| {
            self.find_walked_slot(
                key_target,
                matches!(value_target, AssignTarget::VariableSlot(_)),
            )
        });
        for (written_target, written_slot) in
            [(Some(value_target), value_slot), (key_target, key_slot)]
        {
            match written_target {
                Some(AssignTarget::VariableSlot(variable_slot))
                    if *variable_slot as u32 == written_slot =>
                {
                    self.mark_slot_set(written_slot);
                }
                Some(written_target) => {
                    self.emit_target_store(written_target, written_slot, line_number);
                }
                None => {}
            }
        }
        ArrayWalk {
            is_shared_walk: false,
            walked_slot: list_slot,
            list_slot,
            value_slot,
            key_slot,
            start_jump,
            body_index,
            branch_start,
            line_number,
        }
    }

    /// The slots of a `foreach`: its list and the place of the next element.
    fn allocate_walk(&mut self) -> u32 {
        #[cfg(not(nphp_runtime))]
        if let Some(walk_number) = self.next_walk_number.take() {
            if let Some(&list_slot) = self.walk_slot_map.get(&walk_number) {
                return list_slot;
            }
            let list_slot = self.allocate_walk();
            self.walk_slot_map.insert(walk_number, list_slot);
            return list_slot;
        }
        let list_slot = self.allocate_temporary();
        self.allocate_temporary();
        list_slot
    }

    /// [`Self::start_walk`] by reference.
    #[cold]
    #[inline(never)]
    fn start_shared_walk(
        &mut self,
        walked_value: &ScriptExpression,
        value_target: &AssignTarget,
        key_target: Option<&AssignTarget>,
        line_number: u32,
    ) -> ArrayWalk {
        let list_slot = self.allocate_walk();
        let mut walked_slot = list_slot;
        if let ScriptExpression::WalkVariable { variable_slot } = walked_value {
            walked_slot = *variable_slot as u32;
            // PHP warns of a variable with no value first.
            if !self.surely_set_slots.contains(&walked_slot) {
                let present_jump = self.emit_instruction(
                    CodeInstruction::JumpIfPresent {
                        checked_slot: walked_slot,
                        jump_when: true,
                        target_index: 0,
                    },
                    InstructionPlace::default(),
                );
                self.emit_instruction(
                    CodeInstruction::CopyValue {
                        target_slot: list_slot,
                        source_operand: ValueOperand::SlotValue(walked_slot),
                    },
                    create_place(line_number, [line_number, 0]),
                );
                self.patch_jump_here(present_jump);
            }
        } else if let ScriptExpression::ShareVariable { variable_slot } = walked_value {
            // PHP warns of a variable with no value first.
            // One with no value stays so.
            self.emit_instruction(
                CodeInstruction::ReadShared {
                    target_slot: list_slot,
                    variable_slot: *variable_slot as u32,
                    frame_index: self.current_frame_index,
                    is_quiet: false,
                    is_taken: false,
                },
                create_place(line_number, [0, 0]),
            );
            let null_operand = self.add_constant(ScriptConstant::NullValue);
            let empty_jump = self.emit_instruction(
                CodeInstruction::JumpIfCompare {
                    comparison_operator: ComparisonOperator::IsIdentical,
                    jump_when: true,
                    left_operand: ValueOperand::SlotValue(list_slot),
                    right_operand: null_operand,
                    target_index: 0,
                },
                InstructionPlace::default(),
            );
            self.compile_into(walked_value, list_slot);
            let start_index = self.find_next_index();
            self.patch_jump(empty_jump, start_index);
        } else {
            self.compile_into(walked_value, list_slot);
        }
        self.emit_instruction(
            CodeInstruction::StartSharedWalk {
                list_slot,
                walked_slot,
            },
            create_place(line_number, [line_number, 0]),
        );
        let start_jump = self.emit_jump();
        let body_index = self.find_next_index();
        self.known_types.forget_all();
        self.forget_reached(None);
        let branch_start = self.enter_branch();
        self.level_items.push(LevelJumps {
            walked_slot: Some(list_slot),
            is_shared_walk: true,
            ..LevelJumps::default()
        });
        let value_slot = match value_target {
            AssignTarget::SharedTarget(inner_target)
                if let Some(variable_slot) = find_shared_slot(inner_target) =>
            {
                variable_slot
            }
            _ => self.allocate_temporary(),
        };
        let key_slot = key_target.map_or(NO_RESULT_SLOT, |_| self.allocate_temporary());
        match value_target {
            AssignTarget::SharedTarget(inner_target) => {
                if find_shared_slot(inner_target).is_none() {
                    self.store_reference(inner_target, value_slot);
                }
            }
            AssignTarget::ElementList { pattern_items } => {
                self.take_shared_elements(pattern_items, value_slot);
                self.release_temporary(value_slot);
            }
            _ => unreachable!("a loop by reference has one"),
        }
        if let Some(key_target) = key_target {
            self.emit_target_store(key_target, key_slot, line_number);
        }
        ArrayWalk {
            is_shared_walk: true,
            walked_slot,
            list_slot,
            value_slot,
            key_slot,
            start_jump,
            body_index,
            branch_start,
            line_number,
        }
    }

    /// Makes `assign_target` the reference that is in the temporary value
    /// `reference_slot`, which goes.
    fn store_reference(&mut self, assign_target: &AssignTarget, reference_slot: u32) {
        if let Some(variable_slot) = find_shared_slot(assign_target) {
            self.emit_instruction(
                CodeInstruction::MoveValue {
                    target_slot: variable_slot,
                    source_slot: reference_slot,
                },
                InstructionPlace::default(),
            );
            return;
        }
        if let AssignTarget::NamedVariable {
            name_value,
            line_number,
        } = assign_target
        {
            let name_compiled = self.compile_value(name_value);
            self.emit_name_link(name_compiled, (reference_slot, true), *line_number);
            return;
        }
        let AssignTarget::TextOffset {
            base_target,
            key_items,
            line_number,
        } = assign_target
        else {
            unreachable!("the reader refuses `&` of anything else")
        };
        let (name_operand, compiled_items) = self.compile_key_list(base_target, key_items);
        self.emit_reference_store(
            (base_target, name_operand),
            &compiled_items,
            (reference_slot, *line_number),
        );
    }

    /// [`CodeInstruction::LinkByName`]: the variable's reference into
    /// `linked_slot`, or, with `is_stored`, the one there to the variable.
    fn emit_name_link(
        &mut self,
        name_compiled: CompiledValue,
        (linked_slot, is_stored): (u32, bool),
        line_number: u32,
    ) {
        self.emit_instruction(
            CodeInstruction::LinkByName {
                linked_slot,
                name_operand: name_compiled.value_operand,
                frame_index: self.current_frame_index,
                is_stored,
                checked_slot: NO_RESULT_SLOT,
                own_frame: self.current_frame_index,
            },
            create_place(line_number, [name_compiled.read_line, 0]),
        );
    }

    /// The name for a [`CodeInstruction::LinkByName`] that comes next: a
    /// variable used with `&` is one it looks through itself.
    fn compile_link_name(&mut self, name_value: &ScriptExpression) -> CompiledValue {
        if let ScriptExpression::VariableByName {
            name_value: shared_name,
            line_number,
        } = name_value
            && let ScriptExpression::SharedName {
                variable_slot,
                is_global: false,
            } = **shared_name
        {
            return CompiledValue {
                value_operand: ValueOperand::SlotValue(variable_slot as u32),
                read_line: *line_number,
            };
        }
        self.compile_value(name_value)
    }

    /// `global $$name;`: the name is read for each of the two variables, as
    /// PHP does.
    #[cold]
    #[inline(never)]
    fn compile_name_link(&mut self, name_value: &ScriptExpression, line_number: u32) {
        let name_compiled = self.compile_link_name(name_value);
        let global_name = self.push_known_name(name_compiled, None);
        let linked_slot = self.allocate_temporary();
        self.emit_name_link(global_name, (linked_slot, false), line_number);
        // A variable alone is read again, with its warning; any other name
        // is worked out once.
        let own_name = match find_changed_target(name_value) {
            Some(AssignTarget::VariableSlot(_)) => self.compile_value(name_value),
            Some(ref named_target) if find_shared_slot(named_target).is_some() => {
                self.compile_link_name(name_value)
            }
            _ => name_compiled,
        };
        self.emit_name_link(own_name, (linked_slot, true), line_number);
    }

    /// [`Self::store_reference`] in an element, once its keys are worked
    /// out.
    fn emit_reference_store(
        &mut self,
        (base_target, name_operand): (&AssignTarget, Option<ValueOperand>),
        compiled_items: &[Option<CompiledValue>],
        (reference_slot, line_number): (u32, u32),
    ) {
        let source_compiled = CompiledValue {
            value_operand: ValueOperand::SlotValue(reference_slot),
            read_line: 0,
        };
        self.emit_path_change(
            (base_target, name_operand),
            compiled_items,
            (
                PathAction::StoreReference,
                Some(source_compiled),
                line_number,
            ),
            NO_RESULT_SLOT,
        );
    }

    /// The slot in the script's own frame of what `global` or `static`
    /// links a variable with.
    #[cfg(not(nphp_runtime))]
    fn find_linked_slot(&self, linked_place: LinkedPlace) -> u32 {
        match linked_place {
            LinkedPlace::GlobalVariable(global_index) => self.global_slot_items[global_index],
            LinkedPlace::StaticVariable(static_index) => self.static_start + static_index as u32,
        }
    }

    /// `global $name;` or `static $name = <value>;`.
    #[cfg(not(nphp_runtime))]
    fn compile_link(&mut self, linked_variable: &LinkedVariable) {
        let global_slot = self.find_linked_slot(linked_variable.linked_place);
        if let Some(initial_value) = &linked_variable.initial_value {
            self.compile_first_value(initial_value, global_slot);
        }
        let shared_slot = match &linked_variable.shared_target {
            Some(AssignTarget::SharedTarget(shared_target)) => find_shared_slot(shared_target),
            _ => None,
        };
        let link_instruction = match (shared_slot, linked_variable.linked_place) {
            (Some(target_slot), _) if self.current_frame_index == 0 => CodeInstruction::ShareSlot {
                target_slot,
                source_slot: global_slot,
            },
            (Some(target_slot), _) => CodeInstruction::ShareGlobal {
                target_slot,
                global_slot,
            },
            (None, LinkedPlace::GlobalVariable(_)) => CodeInstruction::FillGlobal { global_slot },
            (None, LinkedPlace::StaticVariable(_)) => return,
        };
        self.emit_instruction(link_instruction, InstructionPlace::default());
    }

    /// The value a `static` variable starts with, worked out when its
    /// declaration first runs: the slot after its own says whether it did.
    #[cfg(not(nphp_runtime))]
    fn compile_first_value(&mut self, initial_value: &ScriptExpression, global_slot: u32) {
        let known_jump = self.emit_known_jump(global_slot + 1);
        let mut branch_start = self.enter_branch();
        let value_compiled = self.compile_value(initial_value);
        // A call in it may have run the declaration too: the value that
        // one worked out stays.
        let again_jump = self.emit_known_jump(global_slot + 1);
        for (written_slot, source_compiled) in [
            (global_slot, value_compiled),
            (
                global_slot + 1,
                CompiledValue {
                    value_operand: ValueOperand::ConstantValue(1),
                    read_line: 0,
                },
            ),
        ] {
            self.emit_instruction(
                CodeInstruction::WriteGlobal {
                    global_slot: written_slot,
                    source_operand: source_compiled.value_operand,
                },
                create_place(source_compiled.read_line, [source_compiled.read_line, 0]),
            );
        }
        self.leave_branch(&mut branch_start);
        self.patch_jump_here(again_jump);
        self.patch_jump_here(known_jump);
    }

    /// Jumps when a slot of the script's own frame has a value.
    #[cfg(not(nphp_runtime))]
    fn emit_known_jump(&mut self, global_slot: u32) -> usize {
        let checked_slot = self.allocate_temporary();
        self.emit_instruction(
            CodeInstruction::ReadGlobal {
                target_slot: checked_slot,
                global_slot,
                is_quiet: true,
                is_taken: false,
            },
            InstructionPlace::default(),
        );
        self.emit_instruction(
            CodeInstruction::JumpIfPresent {
                checked_slot,
                jump_when: true,
                target_index: 0,
            },
            InstructionPlace::default(),
        )
    }

    /// What `static` variables have when a file starts: the first file
    /// gives those of every function their written values, and each file
    /// makes those of its own code new.
    #[cfg(not(nphp_runtime))]
    fn start_static_variables(&mut self, file_index: usize) {
        let start_items = core::mem::take(&mut self.static_start_items);
        for static_start in &start_items {
            if static_start.file_index != file_index {
                continue;
            }
            let global_slot =
                self.find_linked_slot(LinkedPlace::StaticVariable(static_start.static_index));
            if static_start.is_fresh && file_index != 0 {
                for unset_slot in [global_slot, global_slot + 1] {
                    self.emit_instruction(
                        CodeInstruction::UnsetGlobal {
                            global_slot: unset_slot,
                        },
                        InstructionPlace::default(),
                    );
                }
            }
            if let Some(start_value) = &static_start.start_value {
                let value_compiled = self.compile_value(start_value);
                self.emit_instruction(
                    CodeInstruction::WriteGlobal {
                        global_slot,
                        source_operand: value_compiled.value_operand,
                    },
                    InstructionPlace::default(),
                );
            }
        }
        self.static_start_items = start_items;
    }

    #[cfg(nphp_runtime)]
    fn find_linked_slot(&self, linked_place: LinkedPlace) -> u32 {
        match linked_place {}
    }

    #[cfg(nphp_runtime)]
    fn compile_link(&mut self, linked_variable: &LinkedVariable) {
        match linked_variable.linked_place {}
    }

    /// The slot of `$GLOBALS['name']`, whose name is written in the script.
    fn find_global_target(&self, shared_target: &AssignTarget) -> Option<u32> {
        let AssignTarget::NamedVariable { name_value, .. } = shared_target else {
            return None;
        };
        match **name_value {
            ScriptExpression::GlobalName {
                global_index: Some(global_index),
                ..
            } => Some(self.global_slot_items[global_index]),
            _ => None,
        }
    }

    /// `&<target>`: its reference into `target_slot`.
    fn compile_share(&mut self, shared_target: &AssignTarget, target_slot: u32) {
        if let Some(global_slot) = self.find_global_target(shared_target) {
            self.emit_instruction(
                CodeInstruction::ShareGlobal {
                    target_slot,
                    global_slot,
                },
                InstructionPlace::default(),
            );
            return;
        }
        if let Some(source_slot) = find_shared_slot(shared_target) {
            self.emit_instruction(
                CodeInstruction::ShareSlot {
                    target_slot,
                    source_slot,
                },
                InstructionPlace::default(),
            );
            return;
        }
        if let AssignTarget::NamedVariable {
            name_value,
            line_number,
        } = shared_target
        {
            let name_compiled = self.compile_link_name(name_value);
            self.emit_name_link(name_compiled, (target_slot, false), *line_number);
            return;
        }
        let AssignTarget::TextOffset {
            base_target,
            key_items,
            line_number,
        } = shared_target
        else {
            unreachable!("the reader refuses `&` of anything else")
        };
        let (name_operand, compiled_items) = self.compile_key_list(base_target, key_items);
        self.emit_path_change(
            (base_target, name_operand),
            &compiled_items,
            (PathAction::TakeReference, None, *line_number),
            target_slot,
        );
    }

    /// [`Self::take_elements`] of a list with `&` in it, from the variable
    /// or the element whose reference is in `source_slot`.
    #[cold]
    #[inline(never)]
    fn take_shared_elements(&mut self, pattern_items: &[Option<PatternElement>], source_slot: u32) {
        for (element_index, pattern_element) in pattern_items.iter().enumerate() {
            let Some(pattern_element) = pattern_element else {
                continue;
            };
            let line_number = pattern_element.line_number;
            let index_value = ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(
                element_index as i64,
            ));
            let key_value = pattern_element.key_value.as_ref().unwrap_or(&index_value);
            if !pattern_element.element_target.has_shared_target() {
                let held_slot = self.read_reference(source_slot);
                self.take_elements(
                    &[Some(PatternElement {
                        key_value: Some(key_value.clone()),
                        element_target: pattern_element.element_target.clone(),
                        line_number,
                    })],
                    CompiledValue {
                        value_operand: ValueOperand::SlotValue(held_slot),
                        read_line: 0,
                    },
                );
                self.release_temporary(held_slot);
                continue;
            }
            let element_slot = self.allocate_temporary();
            self.compile_share(
                &AssignTarget::TextOffset {
                    base_target: Box::new(AssignTarget::NamedVariable {
                        name_value: Box::new(ScriptExpression::SharedName {
                            is_global: false,
                            variable_slot: source_slot as usize,
                        }),
                        line_number,
                    }),
                    key_items: vec![Some(key_value.clone())],
                    line_number,
                },
                element_slot,
            );
            match &pattern_element.element_target {
                AssignTarget::SharedTarget(inner_target) => {
                    self.store_reference(inner_target, element_slot);
                }
                AssignTarget::ElementList { pattern_items } => {
                    self.take_shared_elements(pattern_items, element_slot);
                    self.release_temporary(element_slot);
                }
                _ => unreachable!("it was looked for just above"),
            }
        }
    }

    /// The value of the reference in `reference_slot`, in a temporary value.
    fn read_reference(&mut self, reference_slot: u32) -> u32 {
        let target_slot = self.allocate_temporary();
        self.emit_instruction(
            CodeInstruction::ReadShared {
                target_slot,
                variable_slot: reference_slot,
                frame_index: self.current_frame_index,
                is_quiet: true,
                is_taken: false,
            },
            InstructionPlace::default(),
        );
        target_slot
    }

    /// Where a `foreach` puts a value or a key: the variable itself, or a
    /// temporary value to give what has another form.
    fn find_walked_slot(&mut self, written_target: &AssignTarget, is_direct: bool) -> u32 {
        match written_target {
            AssignTarget::VariableSlot(variable_slot) if is_direct => *variable_slot as u32,
            _ => self.allocate_temporary(),
        }
    }

    /// `<target> = <the temporary value in source_slot>`, which goes.
    fn emit_target_store(
        &mut self,
        written_target: &AssignTarget,
        source_slot: u32,
        line_number: u32,
    ) {
        let source_compiled = CompiledValue {
            value_operand: ValueOperand::SlotValue(source_slot),
            read_line: 0,
        };
        match written_target {
            AssignTarget::VariableSlot(variable_slot) => {
                self.emit_instruction(
                    CodeInstruction::MoveValue {
                        target_slot: *variable_slot as u32,
                        source_slot,
                    },
                    InstructionPlace::default(),
                );
                self.mark_slot_set(*variable_slot as u32);
            }
            AssignTarget::NamedVariable {
                name_value,
                line_number,
            } => {
                let name_compiled = self.compile_value(name_value);
                self.emit_named_value(name_compiled, source_compiled, *line_number);
                self.emit_instruction(
                    CodeInstruction::UnsetSlot {
                        variable_slot: source_slot,
                        keeps_room: false,
                    },
                    InstructionPlace::default(),
                );
            }
            AssignTarget::TextOffset {
                base_target,
                key_items,
                ..
            } => {
                let (name_operand, compiled_items) = self.compile_key_list(base_target, key_items);
                self.emit_offset_write(
                    (base_target, name_operand),
                    &compiled_items,
                    (source_compiled, line_number),
                    NO_RESULT_SLOT,
                );
            }
            AssignTarget::ElementList { pattern_items } => {
                self.take_elements(pattern_items, source_compiled);
                self.release_temporary(source_slot);
            }
            AssignTarget::SharedTarget(_) => {
                unreachable!("what has one takes references")
            }
        }
    }

    /// Lets go of a temporary value.
    fn release_temporary(&mut self, value_slot: u32) {
        self.emit_instruction(
            CodeInstruction::UnsetSlot {
                variable_slot: value_slot,
                keeps_room: false,
            },
            InstructionPlace::default(),
        );
    }

    /// `[$first, $second] = <value>`; `target_slot` gets the value, when it
    /// is used.
    fn compile_take_apart(
        &mut self,
        pattern_items: &[Option<PatternElement>],
        source_value: &ScriptExpression,
        target_slot: Option<u32>,
    ) {
        if source_value.is_shared_element() {
            let source_slot = self.allocate_temporary();
            self.compile_into(source_value, source_slot);
            self.take_shared_elements(pattern_items, source_slot);
            if let Some(target_slot) = target_slot {
                let held_slot = self.read_reference(source_slot);
                self.give_result(target_slot, held_slot);
            }
            self.release_temporary(source_slot);
            return;
        }
        if target_slot.is_none()
            && let ScriptExpression::ArrayLiteral { element_items, .. } = source_value
            && self.pass_elements(pattern_items, element_items, false)
        {
            return;
        }
        // An array the variable was just given: its elements are where
        // they came from.
        if target_slot.is_none()
            && let ScriptExpression::VariableRead { variable_slot, .. } = source_value
            && let Some(known_array) = self.find_known_array(*variable_slot as u32)
        {
            let element_items = known_array.element_items.clone();
            if self.pass_elements(pattern_items, &element_items, true) {
                return;
            }
        }
        let mut source_compiled = self.compile_value(source_value);
        if target_slot.is_none()
            && source_compiled.read_line == 0
            && let ValueOperand::SlotValue(source_slot) = source_compiled.value_operand
            && self.pass_built_elements(pattern_items, source_slot)
        {
            return;
        }
        // PHP reads a variable the list writes, or one with no value, once.
        if let ValueOperand::SlotValue(source_slot) = source_compiled.value_operand
            && source_compiled.read_line > 0
            && (!self.surely_set_slots.contains(&source_slot)
                || is_pattern_changing(pattern_items, source_slot))
        {
            source_compiled = self.copy_read_value(source_compiled, source_compiled.read_line);
        }
        self.take_elements(pattern_items, source_compiled);
        let temporary_slot = match source_compiled.value_operand {
            ValueOperand::SlotValue(source_slot) if source_compiled.read_line == 0 => {
                Some(source_slot)
            }
            _ => None,
        };
        match (target_slot, temporary_slot) {
            (Some(target_slot), Some(source_slot)) => {
                self.emit_instruction(
                    CodeInstruction::MoveValue {
                        target_slot,
                        source_slot,
                    },
                    InstructionPlace::default(),
                );
            }
            (Some(target_slot), None) => {
                self.emit_instruction(
                    CodeInstruction::CopyValue {
                        target_slot,
                        source_operand: source_compiled.value_operand,
                    },
                    create_place(source_compiled.read_line, [source_compiled.read_line, 0]),
                );
            }
            (None, Some(source_slot)) => self.release_temporary(source_slot),
            (None, None) => {}
        }
    }

    /// `[$tens, $ones] = split_number($number)`, where the function's body
    /// was copied here and ends with `return [<tens>, <ones>]`: the array
    /// is in the temporary value `source_slot`, and nothing else sees it.
    /// Each value goes where the list wants it as it is worked out, and no
    /// array is made. `false`, with nothing done, when it can't: a target
    /// that is no variable, or one the body's copy reads or writes, a key
    /// that isn't written in the script or that the array lacks, or an
    /// element the array has from the script itself.
    fn pass_built_elements(
        &mut self,
        pattern_items: &[Option<PatternElement>],
        source_slot: u32,
    ) -> bool {
        let end_index = self.instruction_items.len();
        if self.built_array_end != end_index {
            return false;
        }
        let Some(CodeInstruction::MoveValue {
            target_slot,
            source_slot: array_slot,
        }) = self.instruction_items.last().copied()
        else {
            return false;
        };
        if target_slot != source_slot {
            return false;
        }
        // Where the array starts, as a copy of one written in the script.
        let first_index = end_index.saturating_sub(MAX_BUILT_DISTANCE);
        let Some((start_index, template_index)) =
            (first_index..end_index - 1)
                .rev()
                .find_map(
                    |instruction_index| match self.instruction_items[instruction_index] {
                        CodeInstruction::CopyValue {
                            target_slot,
                            source_operand: ValueOperand::ConstantItem(constant_index),
                        } if target_slot == array_slot => Some((instruction_index, constant_index)),
                        _ => None,
                    },
                )
        else {
            return false;
        };
        let ScriptConstant::ArrayItems(template_array) =
            &self.constant_items[template_index as usize]
        else {
            return false;
        };
        let template_view = template_array.find_view();
        // The variable each place of the array goes to.
        let mut place_targets = vec![None; template_view.count_places()];
        let mut target_slots = Vec::new();
        for (pattern_index, pattern_element) in pattern_items.iter().enumerate() {
            let Some(pattern_element) = pattern_element else {
                continue;
            };
            let AssignTarget::VariableSlot(variable_slot) = pattern_element.element_target else {
                return false;
            };
            let array_key = match &pattern_element.key_value {
                None => ArrayKey::WholeNumber(pattern_index as i64),
                Some(ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(
                    key_number,
                ))) => ArrayKey::WholeNumber(*key_number),
                Some(key_value) => match find_plain_key(key_value) {
                    Some(key_bytes) => ArrayKey::TextKey(key_bytes),
                    None => return false,
                },
            };
            let Some(place_index) = template_view.find_key_place(array_key) else {
                return false;
            };
            let variable_slot = variable_slot as u32;
            if place_targets[place_index].is_some() || target_slots.contains(&variable_slot) {
                return false;
            }
            place_targets[place_index] = Some(variable_slot);
            target_slots.push(variable_slot);
        }
        // What is between: values worked out, and each put in its place.
        let mut is_place_filled = vec![false; place_targets.len()];
        for &built_instruction in &self.instruction_items[start_index + 1..end_index - 1] {
            let is_reading_target = list_read_slots(built_instruction)
                .into_iter()
                .flatten()
                .any(|read_slot| target_slots.contains(&read_slot) || read_slot == array_slot);
            let written_slot = match built_instruction {
                CodeInstruction::SetPlace {
                    target_slot,
                    place_index,
                    ..
                } if target_slot == array_slot => {
                    let Some(is_filled) = is_place_filled.get_mut(place_index as usize) else {
                        return false;
                    };
                    if core::mem::replace(is_filled, true) {
                        return false;
                    }
                    None
                }
                CodeInstruction::CopyValue { target_slot, .. }
                | CodeInstruction::ArithmeticValue { target_slot, .. }
                | CodeInstruction::JoinValues { target_slot, .. }
                | CodeInstruction::CompareValues { target_slot, .. }
                | CodeInstruction::NotValue { target_slot, .. }
                | CodeInstruction::CastValue { target_slot, .. }
                | CodeInstruction::RandomInto { target_slot, .. } => Some(target_slot),
                _ => return false,
            };
            if is_reading_target
                || written_slot.is_some_and(|written_slot| {
                    written_slot == array_slot || target_slots.contains(&written_slot)
                })
            {
                return false;
            }
        }
        // Each place a target takes is one the body gives a value.
        let is_given = place_targets
            .iter()
            .zip(&is_place_filled)
            .all(|(place_target, is_filled)| place_target.is_none() || *is_filled);
        if !is_given {
            return false;
        }
        let built_instructions = self.instruction_items.split_off(start_index);
        let built_places = self.place_items.split_off(start_index);
        self.known_types.forget_after(start_index.saturating_sub(1));
        let built_count = built_instructions.len();
        let between_pairs = built_instructions
            .into_iter()
            .zip(built_places)
            .take(built_count - 1)
            .skip(1);
        for (built_instruction, built_place) in between_pairs {
            let CodeInstruction::SetPlace {
                source_operand,
                place_index,
                is_moved,
                ..
            } = built_instruction
            else {
                self.emit_instruction(built_instruction, built_place);
                continue;
            };
            let Some(variable_slot) = place_targets[place_index as usize] else {
                // No target: read all the same, for PHP's warning of a
                // variable with no value.
                if !is_moved && let ValueOperand::SlotValue(_) = source_operand {
                    let unused_slot = self.allocate_temporary();
                    self.emit_instruction(
                        CodeInstruction::CopyValue {
                            target_slot: unused_slot,
                            source_operand,
                        },
                        built_place,
                    );
                }
                continue;
            };
            // A temporary value the instruction before made: that one
            // writes the variable itself.
            let last_index = self.instruction_items.len().wrapping_sub(1);
            let retargeted_instruction = match source_operand {
                ValueOperand::SlotValue(moved_slot) if is_moved && last_index >= start_index => {
                    let last_instruction = self.instruction_items[last_index];
                    (find_written_slot(last_instruction) == Some(moved_slot))
                        .then(|| change_target(last_instruction, variable_slot))
                        .flatten()
                }
                _ => None,
            };
            match (retargeted_instruction, source_operand) {
                (Some(retargeted_instruction), _) => {
                    self.instruction_items[last_index] = retargeted_instruction;
                    self.note_types(retargeted_instruction);
                }
                (None, ValueOperand::SlotValue(moved_slot)) if is_moved => {
                    self.emit_instruction(
                        CodeInstruction::MoveValue {
                            target_slot: variable_slot,
                            source_slot: moved_slot,
                        },
                        InstructionPlace::default(),
                    );
                }
                (None, source_operand) => {
                    self.emit_instruction(
                        CodeInstruction::CopyValue {
                            target_slot: variable_slot,
                            source_operand,
                        },
                        built_place,
                    );
                }
            }
            self.mark_slot_set(variable_slot);
        }
        true
    }

    /// `[$first, $second] = [$second, $first]`, whose array nothing else
    /// sees: each value goes from where it is worked out to its target, with
    /// no array made. `false`, with nothing done, when it can't.
    /// `is_only_read`: the elements are those of a [`KnownArray`], which
    /// only read, so one with no target is not worked out.
    fn pass_elements(
        &mut self,
        pattern_items: &[Option<PatternElement>],
        element_items: &[ArrayElement],
        is_only_read: bool,
    ) -> bool {
        if !is_passing_elements(pattern_items, element_items) {
            return false;
        }
        // `[$first, [$second, $third]] = [1, [2, 3]]`: one list of targets
        // and one of values, in the order PHP works the values out and
        // then gives them.
        let has_inner_list = pattern_items.iter().flatten().any(|pattern_element| {
            matches!(
                pattern_element.element_target,
                AssignTarget::ElementList { .. }
            )
        });
        if has_inner_list {
            let mut flat_pattern = Vec::new();
            let mut flat_elements = Vec::new();
            let is_flattened = flatten_pattern(
                pattern_items,
                element_items,
                (&mut flat_pattern, &mut flat_elements),
            );
            if is_flattened {
                return self.pass_elements(&flat_pattern, &flat_elements, is_only_read);
            }
        }
        let mut later_change = false;
        let mut changed_items = vec![false; element_items.len()];
        for (element_index, array_element) in element_items.iter().enumerate().rev() {
            changed_items[element_index] = later_change;
            later_change = later_change || is_changing_variables(&array_element.element_value);
        }
        let mut compiled_items = Vec::with_capacity(element_items.len());
        for (element_index, array_element) in element_items.iter().enumerate() {
            if is_only_read && !matches!(pattern_items.get(element_index), Some(Some(_))) {
                compiled_items.push(CompiledValue {
                    value_operand: ValueOperand::ConstantValue(0),
                    read_line: 0,
                });
                continue;
            }
            let element_compiled = self.compile_value(&array_element.element_value);
            // A variable is read where it is only when it surely has a
            // value, which nothing changes before its target gets it.
            let is_steady = match element_compiled.value_operand {
                ValueOperand::SlotValue(source_slot) if element_compiled.read_line > 0 => {
                    self.surely_set_slots.contains(&source_slot)
                        && !changed_items[element_index]
                        && pattern_items.get(element_index).is_some_and(|own_element| {
                            matches!(
                                own_element,
                                None | Some(PatternElement {
                                    element_target: AssignTarget::VariableSlot(_),
                                    ..
                                })
                            ) && !is_pattern_changing(&pattern_items[..element_index], source_slot)
                        })
                }
                _ => true,
            };
            compiled_items.push(if is_steady {
                element_compiled
            } else {
                self.copy_read_value(element_compiled, array_element.line_number)
            });
        }
        for (pattern_element, element_compiled) in pattern_items.iter().zip(&compiled_items) {
            let Some(pattern_element) = pattern_element else {
                continue;
            };
            match (
                &pattern_element.element_target,
                element_compiled.value_operand,
            ) {
                (element_target, ValueOperand::SlotValue(source_slot))
                    if element_compiled.read_line == 0 =>
                {
                    self.emit_target_store(
                        element_target,
                        source_slot,
                        pattern_element.line_number,
                    );
                }
                (AssignTarget::VariableSlot(variable_slot), source_operand) => {
                    self.emit_instruction(
                        CodeInstruction::CopyValue {
                            target_slot: *variable_slot as u32,
                            source_operand,
                        },
                        create_place(pattern_element.line_number, [element_compiled.read_line, 0]),
                    );
                    self.mark_slot_set(*variable_slot as u32);
                }
                (element_target, source_operand) => {
                    let copy_slot = self.allocate_temporary();
                    self.emit_instruction(
                        CodeInstruction::CopyValue {
                            target_slot: copy_slot,
                            source_operand,
                        },
                        create_place(pattern_element.line_number, [element_compiled.read_line, 0]),
                    );
                    self.emit_target_store(element_target, copy_slot, pattern_element.line_number);
                }
            }
        }
        true
    }

    /// The elements of `source_compiled`, each into its target, in order.
    fn take_elements(
        &mut self,
        pattern_items: &[Option<PatternElement>],
        source_compiled: CompiledValue,
    ) {
        for (element_index, pattern_element) in pattern_items.iter().enumerate() {
            let Some(pattern_element) = pattern_element else {
                continue;
            };
            let line_number = pattern_element.line_number;
            let key_compiled = match &pattern_element.key_value {
                Some(key_value) => self.compile_value(key_value),
                None => CompiledValue {
                    value_operand: ValueOperand::ConstantValue(element_index as i64),
                    read_line: 0,
                },
            };
            let element_slot = match &pattern_element.element_target {
                AssignTarget::VariableSlot(variable_slot) => *variable_slot as u32,
                _ => self.allocate_temporary(),
            };
            self.emit_instruction(
                CodeInstruction::ReadOffset {
                    target_slot: element_slot,
                    container_operand: source_compiled.value_operand,
                    key_operand: key_compiled.value_operand,
                    read_kind: OffsetReadKind::ListRead,
                    is_compared: false,
                },
                create_pair_place(line_number, source_compiled, key_compiled),
            );
            match &pattern_element.element_target {
                AssignTarget::VariableSlot(_) => self.mark_slot_set(element_slot),
                element_target => self.emit_target_store(element_target, element_slot, line_number),
            }
        }
    }

    /// `...$rest`: the values of the call past the parameters, at the start
    /// of a function's body.
    fn collect_rest(&mut self, parameter_count: u32, line_number: u32, is_reference: bool) {
        self.emit_instruction(
            CodeInstruction::ListArguments {
                target_slot: parameter_count,
                frame_index: self.current_frame_index,
                first_position: parameter_count,
                keeps_references: is_reference,
            },
            create_place(line_number, [0, 0]),
        );
        self.mark_slot_set(parameter_count);
    }

    /// An array with no element in `array_slot`, to add those written to.
    /// The first `...<value>` makes the room itself.
    fn emit_array_start(
        &mut self,
        array_slot: u32,
        starts_with_spread: bool,
        (element_count, has_keys): (usize, bool),
        line_number: u32,
    ) {
        let start_instruction = if starts_with_spread {
            let empty_array = ScriptConstant::ArrayItems(ArrayValue::create_empty());
            CodeInstruction::CopyValue {
                target_slot: array_slot,
                source_operand: self.add_constant(empty_array),
            }
        } else {
            CodeInstruction::StartArray {
                target_slot: array_slot,
                element_count: element_count as u32,
                has_keys,
            }
        };
        self.emit_instruction(start_instruction, create_place(line_number, [0, 0]));
    }

    /// `...<source>` into the array being made in `array_slot`.
    fn emit_spread(
        &mut self,
        array_slot: u32,
        source_compiled: CompiledValue,
        (later_count, is_call): (usize, bool),
        line_number: u32,
    ) {
        self.emit_instruction(
            CodeInstruction::SpreadArray {
                target_slot: array_slot,
                source_operand: source_compiled.value_operand,
                later_count: later_count as u32,
                is_call,
            },
            create_place(line_number, [source_compiled.read_line, 0]),
        );
        if source_compiled.is_moved()
            && let ValueOperand::SlotValue(source_slot) = source_compiled.value_operand
        {
            self.release_temporary(source_slot);
        }
    }

    /// [`CodeInstruction::ShareSpread`] for each function the call may be
    /// one of: before `spread_value` is read, when it is a variable, or
    /// before the call.
    #[cold]
    #[inline(never)]
    fn share_spread(
        &mut self,
        spread_sharing: &Option<SpreadSources>,
        callee_slot: u32,
        (array_slot, line_number): (u32, u32),
        spread_value: Option<&ScriptExpression>,
    ) {
        let Some(SpreadSources {
            sharing_items,
            is_found,
            asked_way,
        }) = spread_sharing
        else {
            return;
        };
        let source_slot = match spread_value {
            Some(spread_value) => {
                let source_slot = find_changed_target(spread_value)
                    .as_ref()
                    .and_then(find_shared_slot);
                let Some(source_slot) = source_slot else {
                    return;
                };
                source_slot
            }
            None => NO_RESULT_SLOT,
        };
        for (function_index, sharing_bytes) in sharing_items {
            if spread_value.is_some() && SpreadSharing::read_bytes(sharing_bytes).gives_warnings() {
                continue;
            }
            let next_jump =
                is_found.then(|| self.emit_function_look(callee_slot, *function_index, false));
            let text_index = self.text_items.len() as u32;
            self.text_items.push(sharing_bytes.clone());
            self.emit_instruction(
                CodeInstruction::ShareSpread {
                    array_slot,
                    source_slot,
                    sharing_source: SharingSource::WrittenText(text_index),
                },
                create_place(line_number, [0, 0]),
            );
            if let Some(next_jump) = next_jump {
                let next_index = self.instruction_items.len() as u32;
                self.patch_jump(next_jump, next_index);
            }
        }
        if let &Some(sharing_way) = asked_way
            && (spread_value.is_none() || sharing_way == SpreadSharing::ELEMENT_WAY)
        {
            self.emit_instruction(
                CodeInstruction::ShareSpread {
                    array_slot,
                    source_slot,
                    sharing_source: SharingSource::FoundCallee {
                        callee_slot,
                        sharing_way,
                    },
                },
                create_place(line_number, [0, 0]),
            );
        }
    }

    /// [`CodeInstruction::AskParameter`]; gives the slot of the answer.
    fn ask_parameter(
        &mut self,
        callee_slot: u32,
        asked_place: AskedPlace,
        asked_use: AskedUse,
        line_number: u32,
    ) -> u32 {
        let target_slot = self.allocate_temporary();
        self.emit_instruction(
            CodeInstruction::AskParameter {
                target_slot,
                callee_slot,
                asked_place,
                asked_use,
            },
            create_place(line_number, [0, 0]),
        );
        target_slot
    }

    /// Goes on elsewhere when the function in `callee_slot`, one of other
    /// code, takes the parameter by reference (`jump_when`), or when it
    /// doesn't.
    fn emit_parameter_look(
        &mut self,
        callee_slot: u32,
        asked_place: AskedPlace,
        jump_when: bool,
    ) -> usize {
        let answer_slot = self.ask_parameter(callee_slot, asked_place, AskedUse::GiveAnswer, 0);
        self.emit_instruction(
            CodeInstruction::JumpIfCompare {
                comparison_operator: ComparisonOperator::IsIdentical,
                jump_when,
                left_operand: ValueOperand::SlotValue(answer_slot),
                right_operand: ValueOperand::ConstantValue(1),
                target_index: 0,
            },
            InstructionPlace::default(),
        )
    }

    fn find_asked_place(&mut self, asked_parameter: &AskedParameter) -> AskedPlace {
        match asked_parameter {
            AskedParameter::PlaceNumber(place_number) => AskedPlace::PlaceNumber(*place_number),
            AskedParameter::ParameterName(parameter_name) => {
                self.text_items.push(parameter_name.as_bytes().to_vec());
                AskedPlace::NamedText(self.text_items.len() as u32 - 1)
            }
        }
    }

    /// Goes on elsewhere when the function whose number is in
    /// `callee_slot` is `function_index` (`jump_when`), or when it isn't.
    fn emit_function_look(
        &mut self,
        callee_slot: u32,
        function_index: usize,
        jump_when: bool,
    ) -> usize {
        let mut callee_slot = callee_slot;
        if self.has_closures {
            let number_slot = self.allocate_temporary();
            self.emit_closure_step(number_slot, ClosureStep::ReadNumber { callee_slot }, 0);
            callee_slot = number_slot;
        }
        self.emit_instruction(
            CodeInstruction::JumpIfCompare {
                comparison_operator: ComparisonOperator::IsIdentical,
                jump_when,
                left_operand: ValueOperand::SlotValue(callee_slot),
                right_operand: ValueOperand::ConstantValue(function_index as i64),
                target_index: 0,
            },
            InstructionPlace::default(),
        )
    }

    /// A call whose values are the elements of an array: `name(...$values)`
    /// or `call_user_func_array(name, $values)`. The function is found first
    /// (`found_name`: by a name and a kind; its number otherwise), then the
    /// values are worked out, in one array, then it is called.
    fn compile_spread_call(
        &mut self,
        found_name: Option<(&ScriptExpression, FindKind)>,
        function_number: i64,
        argument_items: &[ScriptExpression],
        (line_number, target_slot): (u32, u32),
    ) {
        let spread_sharing = self.spread_sharing.take();
        let number_slot = self.allocate_temporary();
        // The function's number, then the array.
        let callee_slot = self.allocate_temporary();
        let array_slot = self.allocate_temporary();
        let mut is_array_call = false;
        match found_name {
            Some((name_value, find_kind)) => {
                is_array_call = find_kind == FindKind::ArrayCall;
                let name_compiled = self.compile_called_value(name_value, argument_items);
                self.emit_instruction(
                    CodeInstruction::FindFunction {
                        target_slot: callee_slot,
                        name_operand: name_compiled.value_operand,
                        find_kind,
                    },
                    create_place(line_number, [name_compiled.read_line, 0]),
                );
                self.refuse_found_callers(callee_slot, line_number);
            }
            None => {
                self.emit_instruction(
                    CodeInstruction::CopyValue {
                        target_slot: callee_slot,
                        source_operand: ValueOperand::ConstantValue(function_number),
                    },
                    InstructionPlace::default(),
                );
            }
        }
        match argument_items {
            [ScriptExpression::SpreadValue { spread_value, .. }] => {
                self.share_spread(
                    &spread_sharing,
                    callee_slot,
                    (NO_RESULT_SLOT, line_number),
                    Some(spread_value),
                );
                self.compile_into(spread_value, array_slot);
            }
            [values_value] if is_array_call => self.compile_into(values_value, array_slot),
            _ => self.compile_value_list(
                argument_items,
                &spread_sharing,
                (array_slot, callee_slot),
                line_number,
            ),
        }
        self.share_spread(
            &spread_sharing,
            callee_slot,
            (array_slot, line_number),
            None,
        );
        self.emit_instruction(
            CodeInstruction::CopyValue {
                target_slot: number_slot,
                source_operand: ValueOperand::ConstantValue(if is_array_call {
                    SPREAD_ARRAY_CALL
                } else {
                    SPREAD_CALL
                }),
            },
            InstructionPlace::default(),
        );
        self.emit_instruction(
            CodeInstruction::CallFound {
                target_slot,
                callee_slot: number_slot,
                argument_slot: callee_slot,
                argument_count: 2,
            },
            create_place(line_number, [0, 0]),
        );
    }

    /// The values of a call with `...` among them, in one array.
    fn compile_value_list(
        &mut self,
        argument_items: &[ScriptExpression],
        spread_sharing: &Option<SpreadSources>,
        (array_slot, callee_slot): (u32, u32),
        line_number: u32,
    ) {
        self.emit_array_start(
            array_slot,
            matches!(argument_items[0], ScriptExpression::SpreadValue { .. }),
            (argument_items.len(), false),
            line_number,
        );
        for (argument_index, argument_value) in argument_items.iter().enumerate() {
            if let ScriptExpression::SpreadValue {
                spread_value,
                line_number: spread_line,
            } = argument_value
            {
                self.share_spread(
                    spread_sharing,
                    callee_slot,
                    (array_slot, line_number),
                    Some(spread_value),
                );
                let source_compiled = self.compile_value(spread_value);
                self.emit_spread(
                    array_slot,
                    source_compiled,
                    (argument_items.len() - 1 - argument_index, true),
                    *spread_line,
                );
                continue;
            }
            if spread_sharing.is_some() {
                let reference_slot = self.allocate_temporary();
                match argument_value {
                    ScriptExpression::ShareFound(found_argument) => {
                        self.compile_found_argument(found_argument, (reference_slot, callee_slot))
                    }
                    _ => self.compile_into(argument_value, reference_slot),
                }
                self.emit_reference_store(
                    (&AssignTarget::VariableSlot(array_slot as usize), None),
                    &[None],
                    (reference_slot, line_number),
                );
                continue;
            }
            let source_compiled = self.compile_value(argument_value);
            self.emit_instruction(
                CodeInstruction::AddElement {
                    target_slot: array_slot,
                    source_operand: source_compiled.value_operand,
                    key_operand: None,
                    is_moved: source_compiled.is_moved(),
                },
                create_place(line_number, [source_compiled.read_line, 0]),
            );
        }
    }

    /// The end of a `foreach`, after its body.
    fn finish_walk(&mut self, array_walk: ArrayWalk) {
        let ArrayWalk {
            is_shared_walk,
            walked_slot,
            list_slot,
            value_slot,
            key_slot,
            start_jump,
            body_index,
            mut branch_start,
            line_number,
        } = array_walk;
        self.leave_branch(&mut branch_start);
        self.patch_jump_here(start_jump);
        let leave_jumps = self.end_loop_body();
        let (next_instruction, next_place) = if is_shared_walk {
            (
                CodeInstruction::WalkShared {
                    list_slot,
                    walked_slot,
                    value_slot,
                    key_slot,
                    target_index: 0,
                },
                create_place(line_number, [0, 0]),
            )
        } else {
            (
                CodeInstruction::WalkNext {
                    list_slot,
                    value_slot,
                    key_slot,
                    target_index: 0,
                },
                InstructionPlace::default(),
            )
        };
        let next_jump = self.emit_instruction(next_instruction, next_place);
        self.aim_back_jumps([next_jump], body_index, line_number);
        // Code from `eval` in a compiled program keeps to the ordinary turns.
        #[cfg(not(nphp_runtime))]
        if is_shared_walk && key_slot == NO_RESULT_SLOT && walked_slot != list_slot {
            self.add_plain_walk(
                [list_slot, walked_slot, value_slot],
                (start_jump, body_index as usize, next_jump),
                line_number,
            );
        }
        self.land_jumps(leave_jumps);
        self.emit_walk_release((list_slot, is_shared_walk));
    }

    /// The turns of a `foreach` by reference once more, after it, for a
    /// body that only calculates with numbers ([`copy_plain_body`]): the
    /// loop starts there, and goes on in the ordinary turns, from its
    /// [`CodeInstruction::WalkShared`] at `walk_index`, at the first
    /// element that is no number.
    #[cfg(not(nphp_runtime))]
    #[cold]
    #[inline(never)]
    fn add_plain_walk(
        &mut self,
        [list_slot, walked_slot, value_slot]: [u32; 3],
        (start_jump, body_index, walk_index): (usize, usize, usize),
        line_number: u32,
    ) {
        if self.unset_scope.has_labels {
            return;
        }
        let plain_slot = self.allocate_temporary();
        let Some(plain_body) = copy_plain_body(
            &self.instruction_items[body_index..walk_index],
            body_index as u32,
            (
                [list_slot, walked_slot, value_slot, plain_slot],
                self.variable_count,
            ),
            |constant_index| {
                matches!(
                    self.constant_items[constant_index as usize],
                    ScriptConstant::FloatNumber(_)
                )
            },
        ) else {
            self.release_temporary(plain_slot);
            return;
        };
        let end_jump = self.emit_jump();
        self.patch_jump_here(start_jump);
        self.known_types.forget_all();
        self.emit_instruction(
            CodeInstruction::StartPlainWalk {
                list_slot,
                walked_slot,
                plain_slot,
                read_slots: plain_body.read_slots,
                target_index: walk_index as u32,
            },
            InstructionPlace::default(),
        );
        let plain_start = self.find_next_index();
        for (code_instruction, source_index) in plain_body.instruction_items {
            let copied_index = self.emit_instruction(
                code_instruction,
                self.place_items[body_index + source_index],
            );
            if let Some(target_index) = find_jump_target(code_instruction) {
                self.patch_jump(copied_index, plain_start + target_index);
            }
        }
        let turn_index = self.emit_instruction(
            CodeInstruction::TurnPlainWalk {
                list_slot,
                walked_slot,
                value_slot,
                plain_slot,
                target_index: 0,
            },
            create_place(line_number, [0, 0]),
        );
        self.aim_back_jumps([turn_index], plain_start, line_number);
        let walk_jump = self.emit_jump();
        self.aim_back_jumps([walk_jump], walk_index as u32, line_number);
        self.known_types.forget_all();
        self.patch_jump_here(end_jump);
        self.release_temporary(plain_slot);
    }

    /// Ends the loops by reference around a `return`: their records aren't
    /// the frame's to let go of.
    fn end_shared_walks(&mut self) {
        let walked_slots: Vec<u32> = self
            .level_items
            .iter()
            .rev()
            .filter(|level_jumps| level_jumps.is_shared_walk)
            .filter_map(|level_jumps| level_jumps.walked_slot)
            .collect();
        for walked_slot in walked_slots {
            self.emit_walk_release((walked_slot, true));
        }
    }

    /// Lets go of the array a `foreach` went over: one kept would make the
    /// next write to the variable it came from copy it.
    fn emit_walk_release(&mut self, (list_slot, is_shared_walk): (u32, bool)) {
        self.emit_instruction(
            if is_shared_walk {
                CodeInstruction::EndSharedWalk { list_slot }
            } else {
                CodeInstruction::UnsetSlot {
                    variable_slot: list_slot,
                    keeps_room: false,
                }
            },
            InstructionPlace::default(),
        );
    }

    /// Lets go of the arrays of the `level_count` innermost loops, which a
    /// jump leaves.
    fn release_walks(&mut self, level_count: usize) {
        let walked_slots: Vec<(u32, bool)> = self
            .level_items
            .iter()
            .rev()
            .take(level_count)
            .filter_map(|level_jumps| Some((level_jumps.walked_slot?, level_jumps.is_shared_walk)))
            .collect();
        for walked_slot in walked_slots {
            self.emit_walk_release(walked_slot);
        }
    }

    /// The end of a loop's body, where its `continue`s go on; gives the
    /// jumps of its `break`s, for where the loop ends.
    fn end_loop_body(&mut self) -> Vec<usize> {
        let LevelJumps {
            leave_jumps,
            continue_jumps,
            ..
        } = self.level_items.pop().expect("the loop is being compiled");
        self.land_jumps(continue_jumps);
        leave_jumps
    }

    /// Jumps that go on here: what may lose its value on the way has none
    /// for sure.
    fn land_jumps(&mut self, jump_items: Vec<usize>) {
        if jump_items.is_empty() {
            return;
        }
        self.forget_reached(None);
        for jump_index in jump_items {
            self.patch_jump_here(jump_index);
        }
    }

    /// The end of a loop: back to its body when the condition is true, or
    /// when there is none.
    fn compile_loop_end(
        &mut self,
        condition_value: Option<&ScriptExpression>,
        body_index: u32,
        line_number: u32,
    ) {
        let back_jumps = match condition_value {
            Some(condition_value) => self.compile_branch(condition_value, true),
            None => vec![self.emit_jump()],
        };
        self.aim_back_jumps(back_jumps, body_index, line_number);
    }

    /// Aims the jumps at the end of a loop at its body.
    fn aim_back_jumps(
        &mut self,
        back_jumps: impl IntoIterator<Item = usize>,
        body_index: u32,
        line_number: u32,
    ) {
        for jump_index in back_jumps {
            self.patch_jump(jump_index, body_index);
            // A jump that always goes back (`while (true)`) has the
            // loop's line: where the time limit stops an empty loop
            // (epic 16, story 6).
            if self.place_items[jump_index].instruction_line == 0 {
                self.place_items[jump_index].instruction_line = line_number;
            }
        }
    }

    /// `switch (<subject>) { ... }`: each case's value is compared in
    /// order, then come the statements of all of them.
    fn compile_switch(
        &mut self,
        subject_value: &ScriptExpression,
        case_items: &[SwitchCase],
        line_number: u32,
    ) {
        let subject_compiled = self.compile_waiting_value(subject_value);
        let mut branch_start = self.enter_branch();
        let compared_items: Vec<(&ScriptExpression, u32)> = case_items
            .iter()
            .filter_map(|switch_case| {
                let case_value = switch_case.case_value.as_ref()?;
                Some((case_value, switch_case.line_number))
            })
            .collect();
        let mut compared_jumps = self
            .compile_cases(
                ComparisonOperator::IsEqual,
                (subject_value, subject_compiled, line_number),
                (&compared_items, false),
            )
            .into_iter();
        let case_jumps: Vec<Vec<usize>> = case_items
            .iter()
            .map(|switch_case| match switch_case.case_value {
                Some(_) => compared_jumps.next().unwrap_or_default(),
                None => Vec::new(),
            })
            .collect();
        self.leave_branch(&mut branch_start);
        self.drop_late_read(subject_compiled);
        let other_jump = self.emit_jump();
        self.level_items.push(LevelJumps::default());
        let mut default_index = None;
        for (switch_case, jump_items) in case_items.iter().zip(case_jumps) {
            if switch_case.case_value.is_none() {
                default_index = Some(self.find_next_index());
                self.known_types.forget_after(other_jump);
            }
            for jump_index in jump_items {
                self.patch_jump_here(jump_index);
            }
            self.compile_statement_list(&switch_case.body_list);
            // The next case's statements run after these, or without.
            self.leave_branch(&mut branch_start);
        }
        let leave_jumps = self.end_loop_body();
        match default_index {
            Some(default_index) => self.patch_jump(other_jump, default_index),
            None => self.patch_jump_here(other_jump),
        }
        self.land_jumps(leave_jumps);
    }

    /// The jumps of each case of a `switch` or a `match`
    /// ([`Self::compile_case`]). A subject that is a variable used with `&`
    /// is read before the first comparison, and again for a case that may
    /// change it: the ones after are compared with what was read then. One
    /// with no value warns for each case, unless PHP reads it once: then
    /// the cases are there again, each with its own read.
    fn compile_cases(
        &mut self,
        comparison_operator: ComparisonOperator,
        (subject_value, subject_compiled, subject_line): (&ScriptExpression, CompiledValue, u32),
        (compared_items, is_read_once): (&[(&ScriptExpression, u32)], bool),
    ) -> Vec<Vec<usize>> {
        let [first_item, later_items @ ..] = compared_items else {
            return Vec::new();
        };
        let subject_item = (subject_value, subject_compiled, subject_line);
        let mut case_jumps = vec![self.compile_subject_case(
            comparison_operator,
            subject_item,
            *first_item,
            [false, is_read_once],
        )];
        let warns_again = !is_read_once && is_shared_read(subject_value) && !later_items.is_empty();
        // The piece for `eval` has the shorter way alone.
        let is_written = cfg!(not(nphp_runtime))
            && later_items
                .iter()
                .all(|(case_value, _)| matches!(case_value, ScriptExpression::ConstantValue(_)));
        let mut missing_jumps = Vec::new();
        let mut end_jump = None;
        if warns_again
            && is_written
            && let ValueOperand::SlotValue(checked_slot) = subject_compiled.value_operand
        {
            let present_jump = self.emit_instruction(
                CodeInstruction::JumpIfPresent {
                    checked_slot,
                    jump_when: true,
                    target_index: 0,
                },
                InstructionPlace::default(),
            );
            for later_item in later_items {
                missing_jumps.push(self.compile_subject_case(
                    comparison_operator,
                    subject_item,
                    *later_item,
                    [true, false],
                ));
            }
            end_jump = Some(self.emit_jump());
            self.patch_jump_here(present_jump);
        }
        let mut missing_jumps = missing_jumps.into_iter();
        for later_item in later_items {
            let mut jump_items = self.compile_subject_case(
                comparison_operator,
                subject_item,
                *later_item,
                [warns_again && !is_written, is_read_once],
            );
            jump_items.extend(missing_jumps.next().unwrap_or_default());
            case_jumps.push(jump_items);
        }
        if let Some(end_jump) = end_jump {
            self.patch_jump_here(end_jump);
        }
        case_jumps
    }

    /// One of [`Self::compile_cases`], which reads the subject again when
    /// `reads_again`, or when the case may change it.
    fn compile_subject_case(
        &mut self,
        comparison_operator: ComparisonOperator,
        (subject_value, subject_compiled, subject_line): (&ScriptExpression, CompiledValue, u32),
        (case_value, case_line): (&ScriptExpression, u32),
        [reads_again, is_read_once]: [bool; 2],
    ) -> Vec<usize> {
        if (reads_again || is_changing_variables(case_value))
            && let ValueOperand::SlotValue(subject_slot) = subject_compiled.value_operand
        {
            self.read_late_again(subject_value, subject_slot);
        }
        // It is read where the case is.
        if !is_read_once {
            for (late_slot, _, read_place) in &mut self.late_read_items {
                if subject_compiled.value_operand == ValueOperand::SlotValue(*late_slot) {
                    read_place.instruction_line = case_line;
                }
            }
        }
        self.compile_case(
            comparison_operator,
            (subject_compiled, subject_line),
            (case_value, case_line),
        )
    }

    /// The jumps taken when `case_value` is equal to the subject of a
    /// `switch` (`==`) or of a `match` (`===`), which is read again for
    /// each, as PHP does.
    fn compile_case(
        &mut self,
        comparison_operator: ComparisonOperator,
        (subject_compiled, subject_line): (CompiledValue, u32),
        (case_value, case_line): (&ScriptExpression, u32),
    ) -> Vec<usize> {
        let is_loose = comparison_operator == ComparisonOperator::IsEqual;
        if let Some(ScriptConstant::BooleanValue(wanted_value)) =
            self.find_constant(subject_compiled.value_operand)
            && (is_loose || case_value.gives_boolean())
        {
            // `switch (true)`: the case is a condition.
            let jump_items = self.compile_branch(case_value, wanted_value);
            for &jump_index in &jump_items {
                let instruction_line = &mut self.place_items[jump_index].instruction_line;
                if *instruction_line == 0 {
                    *instruction_line = subject_line;
                }
            }
            return jump_items;
        }
        let case_compiled = self.compile_waiting_value(case_value);
        self.settle_late_reads(&[Some(subject_compiled), Some(case_compiled)]);
        self.emit_case_jump(
            comparison_operator,
            subject_compiled,
            (case_compiled, case_line),
        )
        .into_iter()
        .collect()
    }

    /// The jump taken when a case's value is equal to the subject; none
    /// when it never is.
    fn emit_case_jump(
        &mut self,
        comparison_operator: ComparisonOperator,
        subject_compiled: CompiledValue,
        (case_compiled, case_line): (CompiledValue, u32),
    ) -> Option<usize> {
        if let Some(folded_operand) = self.fold_pair(
            PairOperation::CompareBoth(comparison_operator),
            subject_compiled.value_operand,
            case_compiled.value_operand,
        ) {
            return match self.find_constant(folded_operand) {
                Some(ScriptConstant::BooleanValue(true)) => Some(self.emit_jump()),
                _ => None,
            };
        }
        let read_compiled = CompiledValue {
            value_operand: subject_compiled.value_operand,
            read_line: if subject_compiled.read_line > 0 {
                case_line
            } else {
                0
            },
        };
        Some(self.emit_instruction(
            CodeInstruction::JumpIfCompare {
                comparison_operator,
                jump_when: true,
                left_operand: read_compiled.value_operand,
                right_operand: case_compiled.value_operand,
                target_index: 0,
            },
            create_pair_place(case_line, read_compiled, case_compiled),
        ))
    }

    /// `match (<subject>) { ... }` into `target_slot`, or for what it does
    /// when its value isn't used.
    fn compile_match(
        &mut self,
        (subject_value, subject_line): (&ScriptExpression, u32),
        arm_items: &[MatchArm],
        target_slot: Option<u32>,
    ) {
        let mut subject_compiled = self.compile_waiting_value(subject_value);
        let condition_count: usize = arm_items
            .iter()
            .map(|match_arm| match_arm.condition_items.len())
            .sum();
        // With only whole numbers and strings to look for, and more than
        // one, PHP reads the subject once; else again for each value.
        let is_read_once = condition_count != 1
            && arm_items.iter().all(|match_arm| {
                match_arm
                    .condition_items
                    .iter()
                    .all(|(condition_value, _)| {
                        matches!(
                            condition_value.find_fixed_kind(),
                            Some(FixedKind::WholeNumber | FixedKind::TextBytes)
                        )
                    })
            });
        if is_read_once
            && condition_count > 0
            && subject_compiled.read_line > 0
            && let ValueOperand::SlotValue(subject_slot) = subject_compiled.value_operand
            && !self.surely_set_slots.contains(&subject_slot)
        {
            subject_compiled = self.copy_read_value(subject_compiled, subject_compiled.read_line);
        }
        let mut branch_start = self.enter_branch();
        let compared_items: Vec<(&ScriptExpression, u32)> = arm_items
            .iter()
            .flat_map(|match_arm| &match_arm.condition_items)
            .map(|(condition_value, condition_line)| (condition_value, *condition_line))
            .collect();
        let stop_line = match compared_items.last() {
            Some(&(_, condition_line)) if !is_read_once => condition_line,
            _ => subject_line,
        };
        let mut compared_jumps = self
            .compile_cases(
                ComparisonOperator::IsIdentical,
                (subject_value, subject_compiled, subject_line),
                (&compared_items, is_read_once),
            )
            .into_iter();
        let mut arm_jumps: Vec<Vec<usize>> = arm_items
            .iter()
            .map(|match_arm| {
                let condition_count = match_arm.condition_items.len();
                compared_jumps
                    .by_ref()
                    .take(condition_count)
                    .flatten()
                    .collect()
            })
            .collect();
        self.leave_branch(&mut branch_start);
        let has_default = arm_items
            .iter()
            .any(|match_arm| match_arm.condition_items.is_empty());
        if has_default {
            self.drop_late_read(subject_compiled);
            let default_jump = self.emit_jump();
            for (match_arm, jump_items) in arm_items.iter().zip(&mut arm_jumps) {
                if match_arm.condition_items.is_empty() {
                    jump_items.push(default_jump);
                }
            }
        } else {
            self.settle_late_reads(&[Some(subject_compiled)]);
            self.emit_instruction(
                CodeInstruction::StopUnmatched {
                    subject_operand: subject_compiled.value_operand,
                },
                create_place(stop_line, [0, 0]),
            );
        }
        let mut end_jumps = Vec::new();
        for (arm_index, (match_arm, jump_items)) in arm_items.iter().zip(arm_jumps).enumerate() {
            for jump_index in jump_items {
                self.patch_jump_here(jump_index);
            }
            match target_slot {
                Some(target_slot) => self.compile_into(&match_arm.arm_value, target_slot),
                // A variable alone is read, where one that is a statement
                // isn't.
                None if is_variable_alone(&match_arm.arm_value) => {
                    let unused_slot = self.allocate_temporary();
                    self.compile_into(&match_arm.arm_value, unused_slot);
                }
                None => self.compile_effect(&match_arm.arm_value),
            }
            self.leave_branch(&mut branch_start);
            if arm_index + 1 < arm_items.len() {
                end_jumps.push(self.emit_jump());
            }
        }
        for jump_index in end_jumps {
            self.patch_jump_here(jump_index);
        }
    }

    /// `print <value>`: prints it.
    fn compile_print(&mut self, printed_value: &ScriptExpression, line_number: u32) {
        let compiled_value = self.compile_value(printed_value);
        self.emit_instruction(
            CodeInstruction::EchoValue {
                echo_operand: compiled_value.value_operand,
            },
            create_place(line_number, [compiled_value.read_line, 0]),
        );
    }

    /// `unset(<variable>)`.
    fn compile_unset(&mut self, assign_target: &AssignTarget, line_number: u32) {
        match assign_target {
            AssignTarget::VariableSlot(variable_slot) => {
                self.emit_instruction(
                    CodeInstruction::UnsetSlot {
                        variable_slot: *variable_slot as u32,
                        keeps_room: false,
                    },
                    InstructionPlace::default(),
                );
            }
            AssignTarget::NamedVariable { name_value, .. } => {
                let name_compiled = self.compile_value(name_value);
                self.emit_instruction(
                    CodeInstruction::UnsetByName {
                        name_operand: name_compiled.value_operand,
                        frame_index: self.current_frame_index,
                    },
                    create_place(line_number, [name_compiled.read_line, 0]),
                );
            }
            AssignTarget::TextOffset {
                base_target,
                key_items,
                line_number,
            } => self.compile_unset_offset(base_target, key_items, *line_number),
            AssignTarget::ElementList { .. } | AssignTarget::SharedTarget(_) => {
                unreachable!("only `=` and `foreach` take an array apart")
            }
        }
    }

    /// `$name = &$other`, `$list[<key>] = &$other`; the slot of the
    /// value, when `gives_value`.
    fn compile_reference(
        &mut self,
        assign_target: &AssignTarget,
        source_target: &AssignTarget,
        gives_value: bool,
    ) -> u32 {
        if let Some(target_slot) = find_shared_slot(assign_target) {
            self.compile_share(source_target, target_slot);
            return if gives_value {
                self.read_reference(target_slot)
            } else {
                NO_RESULT_SLOT
            };
        }
        if let AssignTarget::NamedVariable {
            name_value,
            line_number,
        } = assign_target
        {
            let name_compiled = self.compile_waiting_value(name_value);
            // A variable is made a reference, with `null` when it has no
            // value, only by the last step; another target's come first.
            if find_shared_slot(source_target).is_some() {
                self.settle_late_reads(&[Some(name_compiled)]);
            }
            let reference_slot = self.allocate_temporary();
            self.compile_share(source_target, reference_slot);
            self.settle_late_reads(&[Some(name_compiled)]);
            let value_slot = match gives_value {
                true => self.read_reference(reference_slot),
                false => NO_RESULT_SLOT,
            };
            self.emit_name_link(name_compiled, (reference_slot, true), *line_number);
            return value_slot;
        }
        let AssignTarget::TextOffset {
            base_target,
            key_items,
            line_number,
        } = assign_target
        else {
            unreachable!("the reader refuses `&` of anything else")
        };
        // The keys come first, as they are written.
        let (name_operand, compiled_items) = self.compile_key_list(base_target, key_items);
        let reference_slot = self.allocate_temporary();
        self.compile_share(source_target, reference_slot);
        let value_slot = if gives_value {
            self.read_reference(reference_slot)
        } else {
            NO_RESULT_SLOT
        };
        self.emit_reference_store(
            (base_target, name_operand),
            &compiled_items,
            (reference_slot, *line_number),
        );
        value_slot
    }

    /// `unset($name[<key>])`: the element goes, if it is there.
    fn compile_unset_offset(
        &mut self,
        base_target: &AssignTarget,
        key_items: &[Option<ScriptExpression>],
        line_number: u32,
    ) {
        let (name_operand, compiled_items) = self.compile_key_list(base_target, key_items);
        self.emit_path_change(
            (base_target, name_operand),
            &compiled_items,
            (PathAction::RemoveItem, None, line_number),
            NO_RESULT_SLOT,
        );
    }

    /// An expression whose value isn't used.
    fn compile_effect(&mut self, script_expression: &ScriptExpression) {
        match script_expression {
            ScriptExpression::AssignVariable {
                variable_slot,
                assigned_value,
                line_number,
            } => {
                let is_own_statement = self.root_assign_slot.take() == Some(*variable_slot as u32);
                let known_value = self.find_known_value(assigned_value);
                let assigned_value = known_value.as_ref().unwrap_or(assigned_value);
                if let ScriptExpression::ArrayLiteral { .. } = *assigned_value {
                    self.kept_array_slot = Some(*variable_slot as u32);
                }
                self.compile_assigned(assigned_value, *variable_slot as u32, *line_number);
                self.kept_array_slot = None;
                self.mark_slot_set(*variable_slot as u32);
                if let ScriptExpression::ArrayLiteral { element_items, .. } = assigned_value
                    && is_own_statement
                {
                    self.keep_known_array(*variable_slot as u32, element_items);
                }
            }
            ScriptExpression::AssignByName {
                name_value,
                assigned_value,
                line_number,
            } => {
                let written_operand =
                    self.compile_write_by_name(name_value, assigned_value, *line_number);
                // The variable alone holds it from here on.
                if may_hold_block(assigned_value)
                    && let Some(read_slots) = &mut self.named_read_slots
                    && let ValueOperand::SlotValue(written_slot) = written_operand
                    && written_slot >= self.variable_count
                    && !read_slots.contains(&written_slot)
                {
                    read_slots.push(written_slot);
                }
            }
            ScriptExpression::StepVariable {
                assign_target,
                step_direction,
                line_number,
                ..
            } => {
                if let AssignTarget::TextOffset { .. } = assign_target {
                    self.compile_path_change(
                        assign_target,
                        PathAction::StepValue {
                            step_direction: *step_direction,
                            gives_old: false,
                        },
                        None,
                        NO_RESULT_SLOT,
                    );
                    return;
                }
                self.compile_step(assign_target, *step_direction, *line_number);
                self.mark_surely_set(assign_target);
            }
            ScriptExpression::CombineAssign {
                assign_target,
                combine_operator,
                right_value,
                line_number,
            } => {
                if let AssignTarget::TextOffset { .. } = assign_target {
                    self.compile_path_change(
                        assign_target,
                        PathAction::from(*combine_operator),
                        Some(right_value),
                        NO_RESULT_SLOT,
                    );
                    return;
                }
                self.compile_combine(assign_target, *combine_operator, right_value, *line_number);
                self.mark_surely_set(assign_target);
            }
            ScriptExpression::FillAssign {
                assign_target,
                filling_value,
                line_number,
            } => {
                self.compile_fill(assign_target, filling_value, *line_number, None);
                self.mark_surely_set(assign_target);
            }
            ScriptExpression::AssignOffset {
                assign_target,
                assigned_value,
            } => self.compile_offset_write(assign_target, assigned_value, NO_RESULT_SLOT),
            ScriptExpression::PrintValue {
                printed_value,
                line_number,
            } => self.compile_print(printed_value, *line_number),
            ScriptExpression::MatchValue {
                subject_value,
                arm_items,
                line_number,
            } => self.compile_match((subject_value, *line_number), arm_items, None),
            ScriptExpression::TakeApart {
                pattern_items,
                source_value,
                ..
            } => self.compile_take_apart(pattern_items, source_value, None),
            ScriptExpression::AssignReference {
                assign_target,
                source_target,
                ..
            } => {
                self.compile_reference(assign_target, source_target, false);
            }
            ScriptExpression::AssignShared(assign_shared) => {
                self.compile_shared_result(assign_shared, false);
            }
            ScriptExpression::LinkNames {
                name_value,
                line_number,
            } => self.compile_name_link(name_value, *line_number),
            // `$name;` alone reads nothing in PHP: no warning.
            ScriptExpression::VariableRead { .. } => {}
            ScriptExpression::VariableByName { name_value, .. }
                if matches!(
                    **name_value,
                    ScriptExpression::SharedName { .. } | ScriptExpression::LinkedName { .. }
                ) => {}
            ScriptExpression::CallByName { .. }
                if let Some(function_number) = find_array_change(script_expression) =>
            {
                self.compile_array_change(function_number, script_expression, NO_RESULT_SLOT);
            }
            // `settype($name, 'int');`: that it gives `true` isn't used.
            ScriptExpression::CastValue {
                cast_kind: CastKind::AnyTest,
                inner_value,
                ..
            } => self.compile_effect(inner_value),
            // What the call gives isn't used.
            ScriptExpression::CallFunction { .. } | ScriptExpression::CallByName { .. } => {
                let unused_slot = self.allocate_temporary();
                let outer_slot = self.unused_slot.replace(unused_slot);
                self.compile_into(script_expression, unused_slot);
                self.unused_slot = outer_slot;
            }
            _ => {
                // A value alone still runs: its reads can warn or fail, and
                // an include or rand() has effects.
                self.compile_value(script_expression);
            }
        }
    }

    /// The number of one of nphp's own functions, for the call that takes
    /// it from `callee_slot`.
    fn emit_own_number(&mut self, own_number: i64, callee_slot: u32) {
        self.compile_into(
            &ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(own_number)),
            callee_slot,
        );
    }

    /// An expression whose value goes into `target_slot`.
    fn compile_into(&mut self, script_expression: &ScriptExpression, target_slot: u32) {
        if let Some(known_value) = self.find_known_value(script_expression) {
            return self.compile_into(&known_value, target_slot);
        }
        match script_expression {
            ScriptExpression::SilencedValue(silenced_value) => {
                let saved_slot = self.allocate_temporary();
                self.emit_instruction(
                    CodeInstruction::SilenceStart { saved_slot },
                    InstructionPlace::default(),
                );
                // A variable is read inside, so its warning is silenced.
                self.compile_into(silenced_value, target_slot);
                self.emit_instruction(
                    CodeInstruction::SilenceEnd { saved_slot },
                    InstructionPlace::default(),
                );
            }
            ScriptExpression::NotValue(negated_value) => {
                let compiled_value = self.compile_condition(negated_value);
                let source_operand = compiled_value.value_operand;
                if let Some(script_constant) = self.find_constant(source_operand)
                    && let Some(is_true) = test_constant(&script_constant)
                {
                    let folded_operand = self.add_constant(ScriptConstant::BooleanValue(!is_true));
                    self.emit_instruction(
                        CodeInstruction::CopyValue {
                            target_slot,
                            source_operand: folded_operand,
                        },
                        InstructionPlace::default(),
                    );
                    return;
                }
                self.emit_instruction(
                    CodeInstruction::NotValue {
                        target_slot,
                        source_operand,
                    },
                    create_place(
                        find_expression_line(negated_value),
                        [compiled_value.read_line, 0],
                    ),
                );
            }
            ScriptExpression::PrintValue {
                printed_value,
                line_number,
            } => {
                self.compile_print(printed_value, *line_number);
                self.emit_instruction(
                    CodeInstruction::CopyValue {
                        target_slot,
                        source_operand: ValueOperand::ConstantValue(1),
                    },
                    InstructionPlace::default(),
                );
            }
            ScriptExpression::MatchValue {
                subject_value,
                arm_items,
                line_number,
            } => self.compile_match((subject_value, *line_number), arm_items, Some(target_slot)),
            ScriptExpression::ChooseValue {
                condition_value,
                chosen_value,
                other_value,
                line_number,
            } => self.compile_choice(
                (condition_value, *line_number),
                chosen_value.as_deref(),
                other_value,
                target_slot,
            ),
            ScriptExpression::FallbackValue {
                checked_value,
                other_value,
            } => self.compile_fallback(checked_value, other_value, target_slot),
            ScriptExpression::JoinParts { part_items } => {
                self.compile_join_parts(part_items, target_slot);
            }
            ScriptExpression::ReadOffset { .. } => {
                self.compile_offset_read(script_expression, OffsetReadKind::PlainRead, target_slot);
            }
            ScriptExpression::ArrayLiteral {
                element_items,
                line_number,
            } => self.compile_array(script_expression, element_items, *line_number, target_slot),
            ScriptExpression::AssignOffset {
                assign_target,
                assigned_value,
            } => self.compile_offset_write(assign_target, assigned_value, target_slot),
            ScriptExpression::StepVariable {
                assign_target: assign_target @ AssignTarget::TextOffset { .. },
                step_direction,
                gives_new_value,
                ..
            } => self.compile_path_change(
                assign_target,
                PathAction::StepValue {
                    step_direction: *step_direction,
                    gives_old: !*gives_new_value,
                },
                None,
                target_slot,
            ),
            ScriptExpression::CombineAssign {
                assign_target: assign_target @ AssignTarget::TextOffset { .. },
                combine_operator,
                right_value,
                ..
            } => self.compile_path_change(
                assign_target,
                PathAction::from(*combine_operator),
                Some(right_value),
                target_slot,
            ),
            ScriptExpression::CastValue {
                cast_kind,
                inner_value,
                line_number,
            } => self.compile_cast((*cast_kind, *line_number), inner_value, target_slot),
            ScriptExpression::LogicValue { .. }
            | ScriptExpression::CheckPresent { .. }
            | ScriptExpression::CheckEmpty(_) => {
                // false_jumps go to `target = false`; the rest falls
                // through to `target = true`.
                let false_jumps = self.compile_branch(script_expression, false);
                self.emit_boolean_value(false_jumps, target_slot);
            }
            ScriptExpression::JoinValues { line_number, .. }
                if !is_constant_expression(script_expression)
                    && (count_join_parts(script_expression) >= 3
                        || has_written_array(script_expression)) =>
            {
                self.compile_join_chain(script_expression, *line_number, target_slot);
            }
            ScriptExpression::ArithmeticValue { .. }
            | ScriptExpression::JoinValues { .. }
            | ScriptExpression::CompareValues { .. } => {
                let (pair_operation, left_value, right_value, line_number) =
                    find_pair_parts(script_expression).expect("a pair");
                let (left_compiled, right_compiled) =
                    self.compile_sides(left_value, right_value, line_number);
                if let Some(folded_operand) = self.fold_pair(
                    pair_operation,
                    left_compiled.value_operand,
                    right_compiled.value_operand,
                ) {
                    self.emit_instruction(
                        CodeInstruction::CopyValue {
                            target_slot,
                            source_operand: folded_operand,
                        },
                        InstructionPlace::default(),
                    );
                    return;
                }
                self.emit_written_pair(
                    pair_operation,
                    (left_value, right_value),
                    (left_compiled, right_compiled),
                    (line_number, target_slot),
                );
            }
            ScriptExpression::StepVariable {
                assign_target: AssignTarget::VariableSlot(variable_slot),
                step_direction,
                gives_new_value: false,
                line_number,
            } => {
                self.emit_instruction(
                    CodeInstruction::StepInto {
                        target_slot,
                        variable_slot: *variable_slot as u32,
                        step_direction: *step_direction,
                    },
                    create_place(*line_number, [*line_number, 0]),
                );
            }
            ScriptExpression::StepVariable {
                assign_target: AssignTarget::NamedVariable { name_value, .. },
                step_direction,
                gives_new_value: false,
                line_number,
            } => {
                let name_operand = self.compile_steady_name(name_value, None);
                let value_slot = self.emit_read_by_name(name_operand, false, *line_number);
                self.emit_instruction(
                    CodeInstruction::StepInto {
                        target_slot,
                        variable_slot: value_slot,
                        step_direction: *step_direction,
                    },
                    create_place(*line_number, [0, 0]),
                );
                self.emit_write_by_name(name_operand, value_slot, *line_number);
            }
            ScriptExpression::StepVariable {
                assign_target,
                step_direction,
                gives_new_value: true,
                line_number,
            } => {
                let value_slot = self.compile_step(assign_target, *step_direction, *line_number);
                self.emit_copy(target_slot, value_slot);
            }
            ScriptExpression::CombineAssign {
                assign_target,
                combine_operator,
                right_value,
                line_number,
            } => {
                let value_slot = self.compile_combine(
                    assign_target,
                    *combine_operator,
                    right_value,
                    *line_number,
                );
                self.emit_copy(target_slot, value_slot);
            }
            ScriptExpression::FillAssign {
                assign_target,
                filling_value,
                line_number,
            } => {
                self.compile_fill(
                    assign_target,
                    filling_value,
                    *line_number,
                    Some(target_slot),
                );
            }
            ScriptExpression::CallFunction {
                function_index,
                written_name,
                argument_items,
                line_number,
                ..
            } if has_spread(argument_items) => {
                // Found by its name when it runs, before its values are
                // worked out, unless it exists from the script's start.
                let callee_name = self
                    .spread_name_items
                    .get(*function_index)
                    .and_then(Option::clone)
                    .map(|first_name| written_name.as_deref().map_or(first_name, String::from));
                match callee_name {
                    Some(function_name) => {
                        let name_value = ScriptExpression::ConstantValue(
                            ScriptConstant::TextBytes(function_name.into_bytes()),
                        );
                        self.refuses_outside = self.uses_eval || self.is_arriving_code;
                        self.compile_spread_call(
                            Some((&name_value, FindKind::VariableCall)),
                            0,
                            argument_items,
                            (*line_number, target_slot),
                        );
                    }
                    None => {
                        let known_index = self.call_target_items[*function_index].function_index;
                        self.compile_spread_call(
                            None,
                            i64::from(known_index),
                            argument_items,
                            (*line_number, target_slot),
                        );
                    }
                }
            }
            ScriptExpression::CallByName { .. }
                if let Some(function_number) = find_array_change(script_expression) =>
            {
                self.compile_array_change(function_number, script_expression, target_slot);
            }
            ScriptExpression::CallByName {
                name_value,
                argument_items,
                find_kind,
                line_number,
                ..
            } if has_spread(argument_items) || *find_kind == FindKind::ArrayCall => {
                self.may_limit_time = true;
                match find_own_number(name_value).filter(|_| *find_kind == FindKind::VariableCall) {
                    Some(own_number) => {
                        self.note_own_call(Some(own_number), argument_items, false);
                        self.compile_spread_call(
                            None,
                            own_number,
                            argument_items,
                            (*line_number, target_slot),
                        );
                    }
                    None => self.compile_spread_call(
                        Some((name_value, *find_kind)),
                        0,
                        argument_items,
                        (*line_number, target_slot),
                    ),
                }
            }
            ScriptExpression::SpreadValue { .. } => {
                unreachable!("only a call has it among its values")
            }
            ScriptExpression::TakeApart {
                pattern_items,
                source_value,
                ..
            } => self.compile_take_apart(pattern_items, source_value, Some(target_slot)),
            ScriptExpression::AssignReference { .. } | ScriptExpression::AssignShared(_) => {
                let compiled_value = self.compile_value(script_expression);
                self.emit_instruction(
                    CodeInstruction::CopyValue {
                        target_slot,
                        source_operand: compiled_value.value_operand,
                    },
                    InstructionPlace::default(),
                );
            }
            &ScriptExpression::ShareVariable { variable_slot }
            | &ScriptExpression::WalkVariable { variable_slot } => {
                self.emit_instruction(
                    CodeInstruction::ShareSlot {
                        target_slot,
                        source_slot: variable_slot as u32,
                    },
                    InstructionPlace::default(),
                );
            }
            ScriptExpression::ShareElement { element_target, .. } => {
                self.compile_share(element_target, target_slot);
            }
            ScriptExpression::ShareResult {
                shared_value,
                function_index,
                parameter_index,
                line_number,
            } => {
                self.compile_into(shared_value, target_slot);
                if !shared_value.is_call_result() {
                    self.emit_instruction(
                        CodeInstruction::RefuseArgument {
                            function_index: *function_index as u32,
                            parameter_index: *parameter_index as u32,
                        },
                        create_place(*line_number, [0, 0]),
                    );
                    return;
                }
                // The parameter is the only variable with the value: it has
                // no need of a reference.
                self.bind_result(
                    NO_RESULT_SLOT,
                    target_slot,
                    (Some(PASSED_NOTICE), *line_number),
                );
            }
            ScriptExpression::ShareFound(_) => {
                unreachable!("only a call by name has such a value")
            }
            ScriptExpression::GlobalName { .. }
            | ScriptExpression::SharedName { .. }
            | ScriptExpression::LinkedName { .. } => {
                unreachable!("only a variable found by its name has it as its name")
            }
            ScriptExpression::ListGlobals { line_number } => {
                self.emit_instruction(
                    CodeInstruction::ListGlobals { target_slot },
                    create_place(*line_number, [0, 0]),
                );
            }
            ScriptExpression::UseScope {
                scope_use: ScopeUse::CollectNames,
                argument_items,
                line_number,
            } if let Some(name_items) = self.find_compact_names(argument_items) => {
                self.compile_compact(&name_items, (*line_number, target_slot));
            }
            ScriptExpression::UseScope {
                scope_use: ScopeUse::ListVariables,
                argument_items,
                line_number,
            } if argument_items.is_empty()
                && let Some(name_template) = self.find_name_template() =>
            {
                // The array of the names goes with the step, which fills
                // it when every variable has a value.
                let template_slot = self.allocate_temporary();
                self.emit_instruction(
                    CodeInstruction::CopyValue {
                        target_slot: template_slot,
                        source_operand: name_template,
                    },
                    InstructionPlace::default(),
                );
                self.emit_instruction(
                    CodeInstruction::UseScope {
                        target_slot,
                        scope_use: ScopeUse::ListVariables,
                        argument_slot: template_slot,
                        argument_count: 1,
                        frame_index: self.current_frame_index,
                    },
                    create_place(*line_number, [0, 0]),
                );
                self.release_temporary(template_slot);
            }
            ScriptExpression::UseScope {
                scope_use,
                argument_items,
                line_number,
            } => self.compile_scope_use(*scope_use, argument_items, (*line_number, target_slot)),
            ScriptExpression::CompactNames {
                name_items,
                line_number,
            } => self.compile_compact(name_items, (*line_number, target_slot)),
            ScriptExpression::ListArguments { line_number } => {
                self.emit_instruction(
                    CodeInstruction::ListArguments {
                        keeps_references: false,
                        target_slot,
                        frame_index: self.current_frame_index,
                        first_position: 0,
                    },
                    create_place(*line_number, [0, 0]),
                );
            }
            ScriptExpression::CallFunction {
                function_index,
                written_name,
                argument_items,
                line_number,
                ..
            } => self.compile_program_call(
                (*function_index, written_name.as_deref()),
                (argument_items, &[]),
                *line_number,
                target_slot,
            ),
            ScriptExpression::NamedCall(named_call) => {
                self.compile_named_call(named_call, target_slot);
            }
            ScriptExpression::SharedCall(shared_call) => {
                self.compile_shared_call(shared_call, target_slot);
            }
            ScriptExpression::SpreadCall(spread_call) => {
                self.spread_sharing = Some(SpreadSources {
                    sharing_items: spread_call.sharing_items.clone(),
                    is_found: spread_call.is_found,
                    asked_way: spread_call.asked_way,
                });
                self.compile_into(&spread_call.call_expression, target_slot);
            }
            // `count(get_defined_vars())`: the variables are counted
            // where they are, with no array made of them. The step is
            // `get_defined_vars`'s own, given a number.
            ScriptExpression::CallByName {
                name_value,
                argument_items,
                line_number,
                find_kind,
                ..
            } if let [
                ScriptExpression::UseScope {
                    scope_use: ScopeUse::ListVariables,
                    argument_items: listed_items,
                    ..
                },
            ] = &argument_items[..]
                && listed_items.is_empty()
                && *find_kind == FindKind::VariableCall
                && !self.has_unlisted_names()
                && let Some(COUNT_FUNCTION | SIZE_FUNCTION) = find_own_number(name_value) =>
            {
                let mark_slot = self.allocate_temporary();
                self.emit_instruction(
                    CodeInstruction::CopyValue {
                        target_slot: mark_slot,
                        source_operand: ValueOperand::ConstantValue(0),
                    },
                    InstructionPlace::default(),
                );
                self.emit_instruction(
                    CodeInstruction::UseScope {
                        target_slot,
                        scope_use: ScopeUse::ListVariables,
                        argument_slot: mark_slot,
                        argument_count: 1,
                        frame_index: self.current_frame_index,
                    },
                    create_place(*line_number, [0, 0]),
                );
                self.release_temporary(mark_slot);
            }
            ScriptExpression::CallByName {
                name_value,
                argument_items,
                line_number,
                find_kind,
                ..
            } if let [counted_value] = &argument_items[..]
                // `call_user_func` really calls it: a trace shows it.
                && *find_kind == FindKind::VariableCall
                && let Some(own_number @ (COUNT_FUNCTION | SIZE_FUNCTION)) =
                    find_own_number(name_value) =>
            {
                let counted_compiled = self.compile_value(counted_value);
                self.emit_instruction(
                    CodeInstruction::CountItems {
                        target_slot,
                        source_operand: counted_compiled.value_operand,
                        is_size_name: own_number == SIZE_FUNCTION,
                        is_moved: counted_compiled.is_moved(),
                    },
                    create_place(*line_number, [counted_compiled.read_line, 0]),
                );
            }
            ScriptExpression::CallByName {
                name_value,
                argument_items,
                line_number,
                find_kind,
                ..
            } if let [named_value] = &argument_items[..]
                && *find_kind == FindKind::VariableCall
                && !matches!(named_value, ScriptExpression::ShareElement { .. })
                && let Some(type_names) = find_own_number(name_value).and_then(find_type_names) =>
            {
                let named_compiled = self.compile_value(named_value);
                let name_read = self.emit_type_name(type_names, named_compiled, *line_number);
                self.emit_instruction(
                    name_read.create_instruction(target_slot),
                    create_place(*line_number, [0, 0]),
                );
            }
            ScriptExpression::CallByName {
                name_value,
                argument_items,
                line_number,
                find_kind,
                ..
            } if let [pointed_value] = &argument_items[..]
                && *find_kind == FindKind::VariableCall
                && let Some(pointer_use) =
                    find_own_number(name_value).and_then(PointerUse::find_use) =>
            {
                self.compile_pointer_use(pointer_use, pointed_value, target_slot, *line_number);
            }
            #[cfg(not(nphp_runtime))]
            ScriptExpression::CallByName {
                name_value,
                argument_items,
                line_number,
                ..
            } if let Some(function_index) = find_extension_function(name_value) => {
                self.compile_extension_call(
                    function_index,
                    argument_items,
                    *line_number,
                    target_slot,
                );
            }
            ScriptExpression::CallByName {
                name_value,
                argument_items,
                find_kind: FindKind::VariableCall,
                is_named: true,
                line_number,
                ..
            } if let Some(function_number) =
                find_own_number(name_value).or_else(|| find_scan_number(name_value))
                && takes_placed_count(function_number, argument_items.len() as u32) =>
            {
                self.compile_array_function(
                    find_named_number(function_number, argument_items.len() as u32),
                    argument_items,
                    *line_number,
                    target_slot,
                );
            }
            ScriptExpression::CallByName {
                name_value,
                argument_items,
                find_kind,
                is_named,
                line_number,
                ..
            } => {
                let own_number = find_own_number(name_value);
                if *is_named
                    && own_number == Some(MERSENNE_RAND_FUNCTION)
                    && let Some([minimum_operand, maximum_operand]) =
                        find_written_range(argument_items)
                {
                    self.emit_instruction(
                        CodeInstruction::RandomInto {
                            target_slot,
                            minimum_operand,
                            maximum_operand,
                        },
                        create_place(*line_number, [0, 0]),
                    );
                    return;
                }
                // The function is found first, then the values are worked
                // out, one after the other, as PHP does.
                self.note_own_call(own_number, argument_items, false);
                if own_number == Some(SET_TYPE_FUNCTION)
                    && let [changed_value, type_value] = &argument_items[..]
                {
                    self.compile_type_change(changed_value, type_value, *line_number, target_slot);
                    return;
                }
                // A function on numbers is written right before the call,
                // after its values: one step can then do all of it.
                let argument_count = argument_items.len() as u32;
                let late_number = own_number
                    .map(|own_number| {
                        if *is_named {
                            find_named_number(own_number, argument_count)
                        } else {
                            own_number
                        }
                    })
                    .filter(|&own_number| is_number_function(own_number, argument_count));
                #[cfg(not(nphp_runtime))]
                if own_number.is_none()
                    && *find_kind == FindKind::VariableCall
                    && let Some(value_call) = self.compile_value_calls(
                        name_value,
                        argument_items,
                        *line_number,
                        target_slot,
                    )
                {
                    self.compile_general_call(
                        value_call,
                        argument_items,
                        *line_number,
                        target_slot,
                    );
                    return;
                }
                let callee_slot = if late_number.is_some() {
                    self.allocate_temporary()
                } else {
                    self.compile_callee(
                        name_value,
                        *find_kind,
                        *line_number,
                        Some(argument_count),
                        argument_items,
                    )
                };
                let argument_slot = self.slot_count;
                for _ in argument_items {
                    self.allocate_temporary();
                }
                let reads_first_late = late_number.is_some_and(reads_values_late)
                    && matches!(
                        &argument_items[..],
                        [first_value, second_value]
                            if is_variable_alone(first_value)
                                && !is_variable_alone(second_value)
                                && !matches!(second_value, ScriptExpression::ConstantValue(_))
                    );
                if reads_first_late {
                    self.compile_into(&argument_items[1], argument_slot + 1);
                    self.compile_into(&argument_items[0], argument_slot);
                } else {
                    for (argument_index, argument_value) in argument_items.iter().enumerate() {
                        self.compile_found_value(
                            argument_value,
                            (argument_slot + argument_index as u32, callee_slot),
                        );
                    }
                }
                if let Some(own_number) = late_number {
                    self.emit_own_number(own_number, callee_slot);
                }
                self.emit_instruction(
                    CodeInstruction::CallFound {
                        target_slot,
                        callee_slot,
                        argument_slot,
                        argument_count: argument_items.len() as u32,
                    },
                    create_place(*line_number, [0, 0]),
                );
                self.release_shared_values(argument_items, argument_slot);
            }
            ScriptExpression::CreateClosure(closure_creation) => {
                self.compile_closure(closure_creation, target_slot);
            }
            ScriptExpression::FunctionValue {
                name_value,
                line_number,
            } => {
                #[cfg(not(nphp_runtime))]
                if let Some(function_index) = self
                    .closure_sources
                    .as_ref()
                    .and_then(|closure_sources| closure_sources.find_started(name_value))
                {
                    self.emit_closure_step(
                        target_slot,
                        ClosureStep::NameFunction { function_index },
                        *line_number,
                    );
                    return;
                }
                let callee_slot = self.compile_callee(
                    name_value,
                    FindKind::VariableCall,
                    *line_number,
                    None,
                    &[],
                );
                self.emit_closure_step(
                    target_slot,
                    ClosureStep::GiveFunction { callee_slot },
                    *line_number,
                );
            }
            ScriptExpression::PipeValue {
                left_value,
                piped_call,
            } => {
                let piped_slot = self.allocate_temporary();
                self.compile_into(left_value, piped_slot);
                self.piped_slots.push(piped_slot);
                self.compile_into(piped_call, target_slot);
                self.piped_slots.pop();
            }
            ScriptExpression::PipedValue => {
                let piped_compiled = self.compile_value(script_expression);
                self.emit_instruction(
                    CodeInstruction::CopyValue {
                        target_slot,
                        source_operand: piped_compiled.value_operand,
                    },
                    InstructionPlace::default(),
                );
            }
            ScriptExpression::CheckFunction {
                checked_value,
                find_kind,
                line_number,
            } => {
                let checked_compiled = self.compile_value(checked_value);
                self.emit_instruction(
                    CodeInstruction::CheckFunction {
                        target_slot,
                        checked_operand: checked_compiled.value_operand,
                        find_kind: *find_kind,
                    },
                    create_place(*line_number, [checked_compiled.read_line, 0]),
                );
            }
            ScriptExpression::PlacePath {
                place_text,
                added_bytes,
            } => {
                let place_index = self.find_place_index(place_text, added_bytes);
                self.emit_instruction(
                    CodeInstruction::LoadPlacePath {
                        target_slot,
                        place_index,
                    },
                    InstructionPlace::default(),
                );
            }
            ScriptExpression::ReadConstant {
                constant_name,
                line_number,
            } => {
                let name_operand =
                    self.add_constant(ScriptConstant::TextBytes(constant_name.as_bytes().to_vec()));
                let cache_index = self.constant_site_count;
                self.constant_site_count += 1;
                self.emit_instruction(
                    CodeInstruction::ReadConstant {
                        target_slot,
                        name_operand,
                        cache_index,
                    },
                    create_place(*line_number, [0, 0]),
                );
            }
            ScriptExpression::IncludeFile {
                file_index,
                include_kind,
                checked_name,
                line_number,
            } => {
                let checked_place = checked_name.as_ref().map(|include_name| CheckedPlace {
                    name_index: self.find_constant_index(ScriptConstant::TextBytes(
                        include_name.as_bytes().to_vec(),
                    )),
                    frame_index: match self.keeps_files {
                        true => NO_CHANGED_FRAME,
                        false => self.current_frame_index,
                    },
                    file_index: self.current_file_index as u32,
                    line_number: *line_number,
                });
                self.may_limit_time |= checked_place.is_some();
                self.emit_instruction(
                    CodeInstruction::IncludeFile {
                        file_index: *file_index as u32,
                        target_slot,
                        include_kind: *include_kind,
                        checked_place,
                    },
                    create_place(*line_number, [0, 0]),
                );
            }
            ScriptExpression::IncludePath {
                path_value,
                include_kind,
                line_number,
            } => {
                self.may_limit_time = true;
                let path_compiled = self.compile_value(path_value);
                self.emit_instruction(
                    CodeInstruction::IncludePath {
                        target_slot,
                        path_operand: path_compiled.value_operand,
                        frame_index: self.current_frame_index,
                        file_index: self.current_file_index as u32,
                        line_number: *line_number,
                        include_kind: *include_kind,
                    },
                    create_place(*line_number, [path_compiled.read_line, 0]),
                );
            }
            ScriptExpression::EvalCode {
                code_value,
                line_number,
            } => {
                let code_compiled = self.compile_value(code_value);
                self.emit_instruction(
                    CodeInstruction::EvalCode {
                        target_slot,
                        code_operand: code_compiled.value_operand,
                        frame_index: self.current_frame_index,
                        file_index: self.current_file_index as u32,
                        line_number: *line_number,
                    },
                    create_place(*line_number, [code_compiled.read_line, 0]),
                );
            }
            ScriptExpression::CountArguments { line_number } => {
                self.emit_instruction(
                    CodeInstruction::CountArguments {
                        target_slot,
                        frame_index: self.current_frame_index,
                    },
                    create_place(*line_number, [0, 0]),
                );
            }
            ScriptExpression::ReadArgument {
                position_value,
                line_number,
            } => {
                let position_compiled = self.compile_value(position_value);
                self.emit_instruction(
                    CodeInstruction::ReadArgument {
                        target_slot,
                        position_operand: position_compiled.value_operand,
                        frame_index: self.current_frame_index,
                    },
                    create_place(*line_number, [position_compiled.read_line, 0]),
                );
            }
            ScriptExpression::VariableByName {
                name_value,
                line_number,
            } => {
                let name_compiled = self.compile_value(name_value);
                self.emit_instruction(
                    CodeInstruction::ReadByName {
                        target_slot,
                        name_operand: name_compiled.value_operand,
                        frame_index: self.current_frame_index,
                        is_quiet: false,
                        is_taken: false,
                    },
                    create_place(*line_number, [name_compiled.read_line, 0]),
                );
            }
            ScriptExpression::RandomNumber {
                minimum_value,
                maximum_value,
                line_number,
            } => {
                let minimum_compiled = self.compile_argument(minimum_value, maximum_value);
                let maximum_compiled = self.compile_value(maximum_value);
                self.emit_instruction(
                    CodeInstruction::RandomInto {
                        target_slot,
                        minimum_operand: minimum_compiled.value_operand,
                        maximum_operand: maximum_compiled.value_operand,
                    },
                    create_place(
                        *line_number,
                        [minimum_compiled.read_line, maximum_compiled.read_line],
                    ),
                );
            }
            _ => {
                let compiled_value = self.compile_value(script_expression);
                self.emit_instruction(
                    CodeInstruction::CopyValue {
                        target_slot,
                        source_operand: compiled_value.value_operand,
                    },
                    create_place(0, [compiled_value.read_line, 0]),
                );
            }
        }
    }

    /// `true` into `target_slot`, or `false` where `false_jumps` go.
    fn emit_boolean_value(
        &mut self,
        false_jumps: impl IntoIterator<Item = usize>,
        target_slot: u32,
    ) {
        let true_operand = self.add_constant(ScriptConstant::BooleanValue(true));
        let false_operand = self.add_constant(ScriptConstant::BooleanValue(false));
        self.emit_instruction(
            CodeInstruction::CopyValue {
                target_slot,
                source_operand: true_operand,
            },
            InstructionPlace::default(),
        );
        let end_jump = self.emit_instruction(
            CodeInstruction::JumpTo { target_index: 0 },
            InstructionPlace::default(),
        );
        let false_index = self.instruction_items.len() as u32;
        for jump_index in false_jumps {
            self.patch_jump(jump_index, false_index);
        }
        self.emit_instruction(
            CodeInstruction::CopyValue {
                target_slot,
                source_operand: false_operand,
            },
            InstructionPlace::default(),
        );
        let end_index = self.instruction_items.len() as u32;
        self.patch_jump(end_jump, end_index);
    }

    /// An expression whose value is used: gives where it is.
    fn compile_value(&mut self, script_expression: &ScriptExpression) -> CompiledValue {
        if let Some(known_value) = self.find_known_value(script_expression) {
            let known_compiled = self.compile_value(&known_value);
            // PHP read the element where the script reads it: a variable
            // that what comes next may change is copied here.
            return match known_compiled.read_line {
                0 => known_compiled,
                _ if self.is_statement_steady => known_compiled,
                read_line => self.copy_read_value(known_compiled, read_line),
            };
        }
        match script_expression {
            ScriptExpression::PipedValue => CompiledValue {
                value_operand: ValueOperand::SlotValue(
                    *self
                        .piped_slots
                        .last()
                        .expect("it is only in the call of its `|>`"),
                ),
                read_line: 0,
            },
            ScriptExpression::GlobalName {
                name_value,
                global_index,
            } => self.add_global_name(name_value, *global_index),
            ScriptExpression::LinkedName { linked_place } => self.push_known_name(
                CompiledValue {
                    value_operand: ValueOperand::ConstantValue(0),
                    read_line: 0,
                },
                Some(KnownPlace::LinkedVariable(
                    self.find_linked_slot(*linked_place),
                )),
            ),
            ScriptExpression::SharedName {
                variable_slot,
                is_global,
            } => self.push_known_name(
                CompiledValue {
                    value_operand: ValueOperand::ConstantValue(0),
                    read_line: 0,
                },
                Some(KnownPlace::OwnShared(*variable_slot as u32, *is_global)),
            ),
            ScriptExpression::AssignReference {
                assign_target,
                source_target,
                ..
            } => CompiledValue {
                value_operand: ValueOperand::SlotValue(self.compile_reference(
                    assign_target,
                    source_target,
                    true,
                )),
                read_line: 0,
            },
            ScriptExpression::AssignShared(assign_shared) => CompiledValue {
                value_operand: ValueOperand::SlotValue(
                    self.compile_shared_result(assign_shared, true),
                ),
                read_line: 0,
            },
            ScriptExpression::LinkNames { .. } => {
                unreachable!("`global` is a statement")
            }
            #[cfg(not(nphp_runtime))]
            ScriptExpression::ArePlain { .. } => {
                unreachable!("it is only the condition of an `if`")
            }
            #[cfg(nphp_runtime)]
            ScriptExpression::LinkPlainName { .. } => {
                unreachable!("code that arrives links no names")
            }
            #[cfg(not(nphp_runtime))]
            ScriptExpression::LinkPlainName {
                name_value,
                linked_slot,
                line_number,
            } => {
                let checked_slot = self.allocate_temporary();
                let name_compiled = self.compile_link_name(name_value);
                let global_name = self.push_known_name(name_compiled, None);
                self.emit_instruction(
                    CodeInstruction::LinkByName {
                        linked_slot: *linked_slot as u32,
                        name_operand: global_name.value_operand,
                        frame_index: self.current_frame_index,
                        is_stored: false,
                        checked_slot,
                        own_frame: self.current_frame_index,
                    },
                    create_place(*line_number, [global_name.read_line, 0]),
                );
                CompiledValue {
                    value_operand: ValueOperand::SlotValue(checked_slot),
                    read_line: 0,
                }
            }
            ScriptExpression::ListGlobals { .. }
            | ScriptExpression::UseScope { .. }
            | ScriptExpression::CompactNames { .. } => {
                let target_slot = self.allocate_temporary();
                self.compile_into(script_expression, target_slot);
                CompiledValue {
                    value_operand: ValueOperand::SlotValue(target_slot),
                    read_line: 0,
                }
            }
            ScriptExpression::ArrayLiteral { .. }
                if let Some(array_constant) = self.fold_array(script_expression) =>
            {
                CompiledValue {
                    value_operand: self.add_constant(array_constant),
                    read_line: 0,
                }
            }
            ScriptExpression::ConstantValue(script_constant) => CompiledValue {
                value_operand: self.add_constant(script_constant.clone()),
                read_line: 0,
            },
            ScriptExpression::ArithmeticValue { .. }
            | ScriptExpression::JoinValues { .. }
            | ScriptExpression::CompareValues { .. }
                if is_constant_expression(script_expression) =>
            {
                // Two values written in the script: worked out now, unless
                // it fails (1 / 0 stops the script only if it runs).
                let (pair_operation, left_value, right_value, line_number) =
                    find_pair_parts(script_expression).expect("a pair");
                let left_compiled = self.compile_value(left_value);
                let right_compiled = self.compile_value(right_value);
                match self.fold_pair(
                    pair_operation,
                    left_compiled.value_operand,
                    right_compiled.value_operand,
                ) {
                    Some(folded_operand) => CompiledValue {
                        value_operand: folded_operand,
                        read_line: 0,
                    },
                    None => {
                        // The two sides are compiled: never again, as each
                        // level of a long chain would double the work.
                        let target_slot = self.allocate_temporary();
                        self.emit_written_pair(
                            pair_operation,
                            (left_value, right_value),
                            (left_compiled, right_compiled),
                            (line_number, target_slot),
                        );
                        CompiledValue {
                            value_operand: ValueOperand::SlotValue(target_slot),
                            read_line: 0,
                        }
                    }
                }
            }
            ScriptExpression::PrintValue {
                printed_value,
                line_number,
            } => {
                self.compile_print(printed_value, *line_number);
                CompiledValue {
                    value_operand: ValueOperand::ConstantValue(1),
                    read_line: 0,
                }
            }
            // Read when the instruction that uses it runs, as PHP does.
            ScriptExpression::VariableRead {
                variable_slot,
                line_number,
            } => CompiledValue {
                value_operand: ValueOperand::SlotValue(*variable_slot as u32),
                read_line: *line_number,
            },
            ScriptExpression::AssignVariable {
                variable_slot,
                assigned_value,
                line_number,
            } => {
                // PHP's assignment gives a copy of the value: in
                // `($a = 1) + ($a = 2)`, the left side is 1.
                let compiled_value = self.compile_value(assigned_value);
                let copy_slot = match compiled_value.value_operand {
                    ValueOperand::SlotValue(_) if compiled_value.read_line > 0 => {
                        let copied_value = self.copy_read_value(compiled_value, *line_number);
                        let ValueOperand::SlotValue(copy_slot) = copied_value.value_operand else {
                            unreachable!("a copy is in a slot");
                        };
                        Some(copy_slot)
                    }
                    _ => None,
                };
                let result_operand =
                    copy_slot.map_or(compiled_value.value_operand, ValueOperand::SlotValue);
                self.emit_instruction(
                    CodeInstruction::CopyValue {
                        target_slot: *variable_slot as u32,
                        source_operand: result_operand,
                    },
                    InstructionPlace::default(),
                );
                CompiledValue {
                    value_operand: result_operand,
                    read_line: 0,
                }
            }
            ScriptExpression::AssignByName {
                name_value,
                assigned_value,
                line_number,
            } => {
                let value_operand =
                    self.compile_write_by_name(name_value, assigned_value, *line_number);
                CompiledValue {
                    value_operand,
                    read_line: 0,
                }
            }
            ScriptExpression::ArithmeticValue { .. }
            | ScriptExpression::JoinValues { .. }
            | ScriptExpression::CompareValues { .. }
            | ScriptExpression::NotValue(_)
            | ScriptExpression::CastValue { .. }
            | ScriptExpression::CheckPresent { .. }
            | ScriptExpression::CheckEmpty(_)
            | ScriptExpression::SilencedValue(_)
            | ScriptExpression::LogicValue { .. }
            | ScriptExpression::ChooseValue { .. }
            | ScriptExpression::FallbackValue { .. }
            | ScriptExpression::JoinParts { .. }
            | ScriptExpression::ReadOffset { .. }
            | ScriptExpression::ArrayLiteral { .. }
            | ScriptExpression::AssignOffset { .. }
            | ScriptExpression::StepVariable { .. }
            | ScriptExpression::CombineAssign { .. }
            | ScriptExpression::FillAssign { .. }
            | ScriptExpression::MatchValue { .. }
            | ScriptExpression::RandomNumber { .. }
            | ScriptExpression::VariableByName { .. }
            | ScriptExpression::CallByName { .. }
            | ScriptExpression::CheckFunction { .. }
            | ScriptExpression::CountArguments { .. }
            | ScriptExpression::ListArguments { .. }
            | ScriptExpression::SpreadValue { .. }
            | ScriptExpression::TakeApart { .. }
            | ScriptExpression::ReadConstant { .. }
            | ScriptExpression::PlacePath { .. }
            | ScriptExpression::ReadArgument { .. }
            | ScriptExpression::EvalCode { .. }
            | ScriptExpression::IncludeFile { .. }
            | ScriptExpression::IncludePath { .. }
            | ScriptExpression::ShareVariable { .. }
            | ScriptExpression::WalkVariable { .. }
            | ScriptExpression::ShareElement { .. }
            | ScriptExpression::ShareResult { .. }
            | ScriptExpression::ShareFound(_)
            | ScriptExpression::CreateClosure(_)
            | ScriptExpression::FunctionValue { .. }
            | ScriptExpression::PipeValue { .. }
            | ScriptExpression::CallFunction { .. }
            | ScriptExpression::NamedCall(_)
            | ScriptExpression::SpreadCall(_)
            | ScriptExpression::SharedCall(_) => {
                let target_slot = self.allocate_temporary();
                self.compile_into(script_expression, target_slot);
                CompiledValue {
                    value_operand: ValueOperand::SlotValue(
                        self.find_given_slot(script_expression, target_slot),
                    ),
                    read_line: 0,
                }
            }
        }
    }

    /// Where the value of the expression just compiled into `target_slot`
    /// is read: for a call copied there that ends with the copy of one of
    /// the body's own variables (`return $label;`), that variable, which
    /// nothing writes before the call runs again, and the copy goes.
    fn find_given_slot(&mut self, script_expression: &ScriptExpression, target_slot: u32) -> u32 {
        let last_index = self.instruction_items.len().wrapping_sub(1);
        match (self.given_variable.take(), script_expression) {
            (
                Some((copy_index, given_slot)),
                ScriptExpression::CallFunction { .. } | ScriptExpression::NamedCall(_),
            ) if copy_index == last_index
                && self.instruction_items[last_index]
                    == (CodeInstruction::CopyValue {
                        target_slot,
                        source_operand: ValueOperand::SlotValue(given_slot),
                    }) =>
            {
                self.instruction_items.pop();
                self.place_items.pop();
                given_slot
            }
            _ => target_slot,
        }
    }

    /// `$$name = <value>`: the name is worked out first, then the value
    /// (a variable that is the name is read when the value is written, as
    /// PHP does). Gives the value: a copy, when it is a variable's, as
    /// [`ScriptExpression::AssignVariable`] does.
    fn compile_write_by_name(
        &mut self,
        name_value: &ScriptExpression,
        assigned_value: &ScriptExpression,
        line_number: u32,
    ) -> ValueOperand {
        let name_compiled = self.compile_waiting_value(name_value);
        let value_compiled = self.compile_waiting_value(assigned_value);
        self.settle_late_reads(&[Some(name_compiled), Some(value_compiled)]);
        self.emit_named_value(name_compiled, value_compiled, line_number)
    }

    /// [`Self::compile_write_by_name`], once the name and the value are
    /// worked out.
    fn emit_named_value(
        &mut self,
        mut name_compiled: CompiledValue,
        value_compiled: CompiledValue,
        line_number: u32,
    ) -> ValueOperand {
        if value_compiled.read_line > 0 {
            name_compiled = self.settle_name(name_compiled);
        }
        let mut value_operand = value_compiled.value_operand;
        if let ValueOperand::SlotValue(_) = value_operand
            && value_compiled.read_line > 0
        {
            value_operand = self
                .copy_read_value(value_compiled, line_number)
                .value_operand;
        }
        self.emit_instruction(
            CodeInstruction::WriteByName {
                name_operand: name_compiled.value_operand,
                source_operand: value_operand,
                frame_index: self.current_frame_index,
            },
            create_place(line_number, [name_compiled.read_line, 0]),
        );
        value_operand
    }

    /// `<condition> ? <chosen> : <other>` into `target_slot`; with no
    /// chosen value (`?:`), the condition's own value, worked out once.
    fn compile_choice(
        &mut self,
        (condition_value, condition_line): (&ScriptExpression, u32),
        chosen_value: Option<&ScriptExpression>,
        other_value: &ScriptExpression,
        target_slot: u32,
    ) {
        let other_jumps = match chosen_value {
            Some(chosen_value) => {
                let other_jumps = self.compile_branch(condition_value, false);
                // A condition written in the script (NAN) names this line.
                for &jump_index in &other_jumps {
                    let instruction_line = &mut self.place_items[jump_index].instruction_line;
                    if *instruction_line == 0 {
                        *instruction_line = condition_line;
                    }
                }
                self.compile_into(chosen_value, target_slot);
                other_jumps
            }
            None => {
                let condition_compiled = self.compile_value(condition_value);
                let condition_operand = condition_compiled.value_operand;
                let other_jump = self.emit_instruction(
                    CodeInstruction::JumpIfValue {
                        condition_operand,
                        jump_when: false,
                        target_index: 0,
                    },
                    create_place(condition_line, [condition_compiled.read_line, 0]),
                );
                // A value that is true is there: no warning to come.
                self.emit_instruction(
                    CodeInstruction::CopyValue {
                        target_slot,
                        source_operand: condition_operand,
                    },
                    InstructionPlace::default(),
                );
                vec![other_jump]
            }
        };
        let end_jump = self.emit_instruction(
            CodeInstruction::JumpTo { target_index: 0 },
            InstructionPlace::default(),
        );
        let other_index = self.instruction_items.len() as u32;
        for jump_index in other_jumps {
            self.patch_jump(jump_index, other_index);
        }
        self.compile_into(other_value, target_slot);
        let end_index = self.instruction_items.len() as u32;
        self.patch_jump(end_jump, end_index);
    }

    /// `(int)<inner>` and the other casts into `target_slot`.
    fn compile_cast(
        &mut self,
        (cast_kind, line_number): (CastKind, u32),
        inner_value: &ScriptExpression,
        target_slot: u32,
    ) {
        let compiled_value = self.compile_value(self.skip_null_check(inner_value));
        let mut source_operand = compiled_value.value_operand;
        if let Some(script_constant) = self.find_constant(source_operand)
            && let Some(cast_constant) = cast_constant(cast_kind, &script_constant)
        {
            source_operand = self.add_constant(cast_constant);
            self.emit_instruction(
                CodeInstruction::CopyValue {
                    target_slot,
                    source_operand,
                },
                InstructionPlace::default(),
            );
            return;
        }
        self.emit_instruction(
            CodeInstruction::CastValue {
                cast_kind,
                target_slot,
                source_operand,
            },
            create_place(line_number, [compiled_value.read_line, 0]),
        );
    }

    /// `$name` for `$name ?? null` where the variable surely has a value.
    fn skip_null_check<'value>(
        &self,
        script_expression: &'value ScriptExpression,
    ) -> &'value ScriptExpression {
        if let ScriptExpression::FallbackValue {
            checked_value,
            other_value,
        } = script_expression
            && let ScriptExpression::VariableRead { variable_slot, .. } = **checked_value
            && let ScriptExpression::ConstantValue(ScriptConstant::NullValue) = **other_value
            && self.surely_set_slots.contains(&(variable_slot as u32))
        {
            return checked_value;
        }
        script_expression
    }

    /// What `isset` and `empty` check: as [`Self::compile_quiet`], with
    /// their own rules for the last key of an offset.
    fn compile_checked(&mut self, checked_value: &ScriptExpression) -> ValueOperand {
        match checked_value {
            ScriptExpression::ReadOffset { .. } => {
                let target_slot = self.allocate_temporary();
                self.compile_offset_read(checked_value, OffsetReadKind::PresentTest, target_slot);
                ValueOperand::SlotValue(target_slot)
            }
            ScriptExpression::VariableByName {
                name_value,
                line_number,
            } if matches!(**name_value, ScriptExpression::VariableRead { .. }) => {
                // A name in a variable with no value is the empty name,
                // with no warning either.
                let name_slot = self.allocate_temporary();
                self.compile_fallback(
                    name_value,
                    &ScriptExpression::ConstantValue(ScriptConstant::NullValue),
                    name_slot,
                );
                self.emit_quiet_name(
                    CompiledValue {
                        value_operand: ValueOperand::SlotValue(name_slot),
                        read_line: 0,
                    },
                    *line_number,
                )
            }
            _ => self.compile_quiet(checked_value),
        }
    }

    /// `<checked> ?? <other>` into `target_slot`: a variable is looked at
    /// with no warning.
    fn compile_fallback(
        &mut self,
        checked_value: &ScriptExpression,
        other_value: &ScriptExpression,
        target_slot: u32,
    ) {
        #[cfg(not(nphp_runtime))]
        let writes_target = (target_slot >= self.variable_count || gives_looked(other_value))
            && is_look_call(checked_value);
        // Such code is left as it is.
        #[cfg(nphp_runtime)]
        let writes_target = false;
        let checked_operand = if writes_target {
            self.compile_into(checked_value, target_slot);
            ValueOperand::SlotValue(target_slot)
        } else {
            self.compile_quiet(checked_value)
        };
        let ValueOperand::SlotValue(checked_slot) = checked_operand else {
            // A value written in the script: what it gives is known.
            match self.find_constant(checked_operand) {
                Some(ScriptConstant::NullValue) => self.compile_into(other_value, target_slot),
                _ => {
                    self.emit_instruction(
                        CodeInstruction::CopyValue {
                            target_slot,
                            source_operand: checked_operand,
                        },
                        InstructionPlace::default(),
                    );
                }
            }
            return;
        };
        let present_jump = self.emit_instruction(
            CodeInstruction::JumpIfPresent {
                checked_slot,
                jump_when: true,
                target_index: 0,
            },
            InstructionPlace::default(),
        );
        self.compile_into(other_value, target_slot);
        // `$a = $a ?? 1`: the variable has its value already.
        let end_jump = (checked_slot != target_slot).then(|| {
            self.emit_instruction(
                CodeInstruction::JumpTo { target_index: 0 },
                InstructionPlace::default(),
            )
        });
        let present_index = self.instruction_items.len() as u32;
        self.patch_jump(present_jump, present_index);
        if let Some(end_jump) = end_jump {
            self.emit_copy(target_slot, checked_slot);
            let end_index = self.instruction_items.len() as u32;
            self.patch_jump(end_jump, end_index);
        }
    }

    /// What `??` checks: a variable with no value, or an offset a string
    /// doesn't have, gives no warning. A variable's slot may have no value.
    fn compile_quiet(&mut self, checked_value: &ScriptExpression) -> ValueOperand {
        match checked_value {
            ScriptExpression::VariableByName {
                name_value,
                line_number,
            } => {
                let name_compiled = self.compile_value(name_value);
                self.emit_quiet_name(name_compiled, *line_number)
            }
            ScriptExpression::ReadOffset { .. } => {
                let target_slot = self.allocate_temporary();
                self.compile_offset_read(checked_value, OffsetReadKind::FallbackCheck, target_slot);
                ValueOperand::SlotValue(target_slot)
            }
            _ => self.compile_value(checked_value).value_operand,
        }
    }

    /// The variable of a name with no warning, in a new temporary value.
    fn emit_quiet_name(&mut self, name_compiled: CompiledValue, line_number: u32) -> ValueOperand {
        let target_slot = self.allocate_temporary();
        self.emit_instruction(
            CodeInstruction::ReadByName {
                target_slot,
                name_operand: name_compiled.value_operand,
                frame_index: self.current_frame_index,
                is_quiet: true,
                is_taken: false,
            },
            create_place(line_number, [name_compiled.read_line, 0]),
        );
        ValueOperand::SlotValue(target_slot)
    }

    /// A value that is only looked at as a condition: an array in another
    /// isn't shared for it.
    fn compile_condition(&mut self, condition_value: &ScriptExpression) -> CompiledValue {
        let ScriptExpression::ReadOffset { .. } = condition_value else {
            return self.compile_value(condition_value);
        };
        let target_slot = self.allocate_temporary();
        self.compile_offset_read(condition_value, OffsetReadKind::ConditionTest, target_slot);
        CompiledValue {
            value_operand: ValueOperand::SlotValue(target_slot),
            read_line: 0,
        }
    }

    /// `<container>[<key>]...` into `target_slot`: the keys are worked out
    /// first, then the container is looked in, as PHP does.
    fn compile_offset_read(
        &mut self,
        read_expression: &ScriptExpression,
        read_kind: OffsetReadKind,
        target_slot: u32,
    ) {
        let mut key_values = Vec::new();
        let mut container_value = read_expression;
        let mut read_line = 0;
        while let ScriptExpression::ReadOffset {
            container_value: inner_container,
            key_value,
            line_number,
        } = container_value
        {
            key_values.push(&**key_value);
            read_line = read_line.max(*line_number);
            container_value = inner_container;
        }
        key_values.reverse();
        let is_steady = !key_values
            .iter()
            .any(|key_value| is_changing_variables(key_value));
        let late_compiled = match is_steady {
            true => None,
            false => self.compile_late(container_value, read_kind.is_quiet()),
        };
        let container_compiled = match late_compiled {
            Some(late_compiled) => late_compiled,
            None if read_kind.is_quiet() => CompiledValue {
                value_operand: self.compile_quiet(container_value),
                read_line: 0,
            },
            None => self.compile_value(container_value),
        };
        let has_shared_key = key_values.iter().any(|key_value| is_shared_read(key_value));
        let container_compiled = self.settle_warning(container_compiled, has_shared_key, read_line);
        let compiled_items: Vec<Option<CompiledValue>> = key_values
            .into_iter()
            .map(|key_value| {
                Some(match is_steady {
                    true => self.compile_value(key_value),
                    false => self.compile_key(key_value),
                })
            })
            .collect();
        self.emit_offset_read(
            container_compiled,
            &compiled_items,
            (read_kind, read_line),
            target_slot,
        );
        // The array is the variable's alone again, or the next write to it
        // would copy all of it.
        if let ValueOperand::SlotValue(container_slot) = container_compiled.value_operand
            && container_slot >= self.variable_count
            && container_slot != target_slot
            && matches!(
                container_value,
                ScriptExpression::VariableByName { .. }
                    | ScriptExpression::CallFunction { .. }
                    | ScriptExpression::CallByName { .. }
            )
        {
            self.release_reference(container_slot);
        }
    }

    /// [`Self::compile_offset_read`], once the keys are worked out.
    fn emit_offset_read(
        &mut self,
        container_compiled: CompiledValue,
        compiled_items: &[Option<CompiledValue>],
        (read_kind, line_number): (OffsetReadKind, u32),
        target_slot: u32,
    ) {
        self.settle_late_reads(&[Some(container_compiled)]);
        self.settle_late_reads(compiled_items);
        if let [Some(key_compiled)] = compiled_items {
            self.emit_instruction(
                CodeInstruction::ReadOffset {
                    target_slot,
                    container_operand: container_compiled.value_operand,
                    key_operand: key_compiled.value_operand,
                    read_kind,
                    is_compared: false,
                },
                create_pair_place(line_number, container_compiled, *key_compiled),
            );
            return;
        }
        self.emit_instruction(
            CodeInstruction::ReadPath {
                target_slot,
                container_operand: container_compiled.value_operand,
                read_kind,
                key_count: compiled_items.len() as u32,
            },
            create_pair_place(line_number, container_compiled, container_compiled),
        );
        self.emit_path_keys(compiled_items, line_number);
    }

    /// The keys of the path the last instruction walks along.
    fn emit_path_keys(&mut self, compiled_items: &[Option<CompiledValue>], line_number: u32) {
        for key_compiled in compiled_items {
            self.emit_instruction(
                CodeInstruction::PathKey {
                    key_operand: key_compiled.map(|key_compiled| key_compiled.value_operand),
                },
                create_place(line_number, [line_number, 0]),
            );
        }
    }

    /// `[<key> => <value>, ...]` into `target_slot`.
    fn compile_array(
        &mut self,
        array_expression: &ScriptExpression,
        element_items: &[ArrayElement],
        line_number: u32,
        target_slot: u32,
    ) {
        if let Some(array_constant) = self.fold_array(array_expression) {
            let source_operand = self.add_constant(array_constant);
            self.emit_instruction(
                CodeInstruction::CopyValue {
                    target_slot,
                    source_operand,
                },
                InstructionPlace::default(),
            );
            return;
        }
        // Made aside: its values may read what the target holds.
        let array_slot = self.allocate_temporary();
        if let Some((array_template, written_places)) = self.create_array_template(element_items) {
            let is_kept = self.kept_array_slot.take() == Some(target_slot);
            #[cfg(not(nphp_runtime))]
            if is_kept && let Some(filled_array) = self.compile_nested(element_items, target_slot) {
                self.emit_nested(filled_array, target_slot, array_slot);
                return;
            }
            self.compile_template(
                element_items,
                (array_template, &written_places),
                (array_slot, is_kept),
            );
            self.emit_instruction(
                CodeInstruction::MoveValue {
                    target_slot,
                    source_slot: array_slot,
                },
                InstructionPlace::default(),
            );
            return;
        }
        let has_keys = self.has_text_key(element_items);
        // `[key => value]`: its key says what its block is.
        let room_count = match element_items {
            [
                ArrayElement {
                    key_value: Some(_), ..
                },
            ] => 0,
            _ => element_items.len(),
        };
        self.emit_array_start(
            array_slot,
            element_items[0].is_spread,
            (room_count, has_keys),
            line_number,
        );
        for (element_index, array_element) in element_items.iter().enumerate() {
            let key_compiled = array_element
                .key_value
                .as_ref()
                .map(|key_value| self.compile_key(key_value));
            let element_line = array_element.line_number;
            if array_element.element_value.is_shared_element() {
                let reference_slot = self.allocate_temporary();
                self.compile_into(&array_element.element_value, reference_slot);
                self.emit_reference_store(
                    (&AssignTarget::VariableSlot(array_slot as usize), None),
                    &[key_compiled],
                    (reference_slot, element_line),
                );
                continue;
            }
            let source_compiled = self.compile_value(&array_element.element_value);
            if array_element.is_spread {
                self.emit_spread(
                    array_slot,
                    source_compiled,
                    (element_items.len() - 1 - element_index, false),
                    element_line,
                );
                continue;
            }
            self.settle_late_reads(&[key_compiled]);
            self.emit_instruction(
                CodeInstruction::AddElement {
                    target_slot: array_slot,
                    source_operand: source_compiled.value_operand,
                    key_operand: key_compiled.map(|key_compiled| key_compiled.value_operand),
                    is_moved: source_compiled.is_moved(),
                },
                create_place(element_line, [element_line, element_line]),
            );
        }
        self.emit_instruction(
            CodeInstruction::MoveValue {
                target_slot,
                source_slot: array_slot,
            },
            InstructionPlace::default(),
        );
    }

    /// `compact(...)`, `extract(...)` or `get_defined_vars()`.
    fn compile_scope_use(
        &mut self,
        scope_use: ScopeUse,
        argument_items: &[ScriptExpression],
        (line_number, target_slot): (u32, u32),
    ) {
        // `extract` is given its array's variable itself: one with no
        // value is made, as `null`, and nothing is said of it.
        if let (ScopeUse::ExtractArray, Some(ScriptExpression::VariableRead { variable_slot, .. })) =
            (scope_use, argument_items.first())
            && !self.surely_set_slots.contains(&(*variable_slot as u32))
        {
            let present_jump = self.emit_instruction(
                CodeInstruction::JumpIfPresent {
                    checked_slot: *variable_slot as u32,
                    jump_when: true,
                    target_index: 0,
                },
                InstructionPlace::default(),
            );
            self.compile_into(
                &ScriptExpression::ConstantValue(ScriptConstant::NullValue),
                *variable_slot as u32,
            );
            self.patch_jump_here(present_jump);
            self.mark_slot_set(*variable_slot as u32);
        }
        if scope_use == ScopeUse::ExtractArray
            && let Some(ScriptExpression::VariableByName { name_value, .. }) =
                argument_items.first()
            && let ScriptExpression::SharedName {
                variable_slot,
                is_global: false,
            } = **name_value
        {
            let assign_target = AssignTarget::NamedVariable {
                name_value: Box::new(ScriptExpression::SharedName {
                    variable_slot,
                    is_global: false,
                }),
                line_number,
            };
            let null_value = ScriptExpression::ConstantValue(ScriptConstant::NullValue);
            self.compile_fill(&assign_target, &null_value, line_number, None);
        }
        let argument_slot = self.slot_count;
        for _ in argument_items {
            self.allocate_temporary();
        }
        for (argument_index, argument_value) in argument_items.iter().enumerate() {
            self.compile_into(argument_value, argument_slot + argument_index as u32);
        }
        self.emit_instruction(
            CodeInstruction::UseScope {
                target_slot,
                scope_use,
                argument_slot,
                argument_count: argument_items.len() as u32,
                frame_index: self.current_frame_index,
            },
            create_place(line_number, [0, 0]),
        );
        for argument_index in 0..argument_items.len() as u32 {
            self.release_temporary(argument_slot + argument_index);
        }
    }

    /// Whether the function has variables no list of them shows.
    fn has_unlisted_names(&self) -> bool {
        self.written_names.as_ref().is_some_and(|written_names| {
            written_names
                .list_names()
                .any(|variable_name| !is_listed_name(variable_name.as_bytes()))
        })
    }

    /// For `get_defined_vars()` in a function: an array with each of the
    /// function's variables as a key, in the order of their slots, and
    /// `null` at each. What runs the call fills a copy of it when every
    /// variable has a value and none was made by name, and adds the
    /// variables one by one otherwise. `None` for the script's own scope,
    /// which has more than its variables, and for names no such array has.
    fn find_name_template(&mut self) -> Option<ValueOperand> {
        let written_names = self.written_names.clone()?;
        let variable_count = written_names.count_names();
        if self.current_frame_index == 0
            || variable_count == 0
            || variable_count > MOST_LISTED_NAMES
            || variable_count != self.variable_count as usize
        {
            return None;
        }
        let mut element_items = Vec::with_capacity(variable_count);
        // Every slot has its name when as many names are listed.
        for variable_name in written_names.list_names() {
            if variable_name == "this"
                || !is_listed_name(variable_name.as_bytes())
                || !matches!(
                    crate::value_rules::find_text_key(variable_name.as_bytes()),
                    ArrayKey::TextKey(_)
                )
            {
                return None;
            }
            element_items.push(ArrayElement {
                key_value: Some(ScriptExpression::ConstantValue(ScriptConstant::TextBytes(
                    variable_name.as_bytes().to_vec(),
                ))),
                element_value: ScriptExpression::ConstantValue(ScriptConstant::NullValue),
                is_spread: false,
                line_number: 0,
            });
        }
        if element_items.len() != variable_count {
            return None;
        }
        let (array_template, _) = self.create_array_template(&element_items)?;
        Some(self.add_constant(array_template))
    }

    /// The variables `compact` is given, each with its slot, when every
    /// name is known here: one written in the call, or an element of an
    /// array written there or of a [`KnownArray`]
    /// (`$name_list = ['first', 'second']; compact('third', $name_list)`).
    /// `None` when a name is known only when the code runs, or is none of
    /// the scope's variables.
    fn find_compact_names(
        &self,
        argument_items: &[ScriptExpression],
    ) -> Option<Vec<(String, usize)>> {
        let written_names = self.written_names.as_deref()?;
        let mut name_items = Vec::new();
        for argument_value in argument_items {
            self.add_compact_names(
                argument_value,
                written_names,
                &mut name_items,
                MAX_KNOWN_DEPTH,
            )?;
        }
        Some(name_items)
    }

    /// Adds the names one value of `compact` gives
    /// ([`Self::find_compact_names`]).
    fn add_compact_names(
        &self,
        name_value: &ScriptExpression,
        written_names: &ScopeNames,
        name_items: &mut Vec<(String, usize)>,
        depth_left: usize,
    ) -> Option<()> {
        let element_items = match name_value {
            ScriptExpression::ConstantValue(ScriptConstant::TextBytes(name_bytes)) => {
                let variable_name = core::str::from_utf8(name_bytes).ok()?;
                // `$this` and `$GLOBALS` are none of the scope's own, and a
                // name that is a whole number is a key of another kind.
                if variable_name == "this"
                    || variable_name == "GLOBALS"
                    || !matches!(
                        crate::value_rules::find_text_key(name_bytes),
                        ArrayKey::TextKey(_)
                    )
                    || name_items.len() >= MAX_KNOWN_ELEMENTS
                {
                    return None;
                }
                let variable_slot = written_names.find_slot(variable_name)?;
                name_items.push((String::from(variable_name), variable_slot));
                return Some(());
            }
            ScriptExpression::VariableRead { variable_slot, .. } => {
                &self.find_known_array(*variable_slot as u32)?.element_items[..]
            }
            ScriptExpression::ArrayLiteral { element_items, .. } => &element_items[..],
            _ => return None,
        };
        let depth_left = depth_left.checked_sub(1)?;
        for array_element in element_items {
            if array_element.is_spread
                || array_element
                    .key_value
                    .as_ref()
                    .is_some_and(|key_value| !is_constant_expression(key_value))
            {
                return None;
            }
            self.add_compact_names(
                &array_element.element_value,
                written_names,
                name_items,
                depth_left,
            )?;
        }
        Some(())
    }

    /// Whether the variable of the scope being compiled is used with `&`.
    fn is_shared_slot(&self, variable_slot: usize) -> bool {
        self.shared_slot_map
            .find_scope(self.current_function)
            .is_some_and(|shared_scope| shared_scope.is_shared(variable_slot))
    }

    /// `compact('first', 'second')`, its names written in the script: an
    /// array made as a literal is, with nothing looked for by its name.
    fn compile_compact(
        &mut self,
        name_items: &[(String, usize)],
        (line_number, target_slot): (u32, u32),
    ) {
        // Each variable surely has a value, and no name is there twice:
        // the array is the one `['first' => $first, ...]` makes.
        let is_literal =
            name_items
                .iter()
                .enumerate()
                .all(|(name_index, (variable_name, variable_slot))| {
                    self.surely_set_slots.contains(&(*variable_slot as u32))
                        && !self.is_shared_slot(*variable_slot)
                        && name_items[..name_index]
                            .iter()
                            .all(|(earlier_name, _)| earlier_name != variable_name)
                });
        if is_literal && !name_items.is_empty() {
            let element_items = name_items
                .iter()
                .map(|(variable_name, variable_slot)| ArrayElement {
                    key_value: Some(ScriptExpression::ConstantValue(ScriptConstant::TextBytes(
                        variable_name.as_bytes().to_vec(),
                    ))),
                    element_value: ScriptExpression::VariableRead {
                        variable_slot: *variable_slot,
                        line_number,
                    },
                    is_spread: false,
                    line_number,
                })
                .collect();
            self.compile_into(
                &ScriptExpression::ArrayLiteral {
                    element_items,
                    line_number,
                },
                target_slot,
            );
            return;
        }
        // Made aside: the target may be one of the variables.
        let array_slot = self.allocate_temporary();
        self.emit_array_start(array_slot, false, (name_items.len(), true), line_number);
        for (variable_name, variable_slot) in name_items {
            let variable_slot = *variable_slot as u32;
            let name_operand = self.add_text(variable_name.as_bytes());
            let mut end_jump = None;
            if !self.surely_set_slots.contains(&variable_slot) {
                let present_jump = self.emit_instruction(
                    CodeInstruction::JumpIfPresent {
                        checked_slot: variable_slot,
                        jump_when: true,
                        target_index: 0,
                    },
                    InstructionPlace::default(),
                );
                self.emit_instruction(
                    CodeInstruction::CompactSlot {
                        target_slot: array_slot,
                        variable_slot,
                        name_operand,
                    },
                    create_place(line_number, [0, 0]),
                );
                end_jump = Some(self.emit_jump());
                self.patch_jump_here(present_jump);
            }
            // The element is the value, never the reference.
            let value_slot = if self.is_shared_slot(variable_slot as usize) {
                let value_slot = self.allocate_temporary();
                self.emit_instruction(
                    CodeInstruction::ReadShared {
                        target_slot: value_slot,
                        variable_slot,
                        frame_index: self.current_frame_index,
                        is_quiet: true,
                        is_taken: false,
                    },
                    create_place(line_number, [0, 0]),
                );
                value_slot
            } else {
                variable_slot
            };
            self.emit_instruction(
                CodeInstruction::AddElement {
                    target_slot: array_slot,
                    source_operand: ValueOperand::SlotValue(value_slot),
                    key_operand: Some(name_operand),
                    is_moved: false,
                },
                create_place(line_number, [line_number, line_number]),
            );
            if value_slot != variable_slot {
                self.release_temporary(value_slot);
            }
            if let Some(end_jump) = end_jump {
                self.patch_jump_here(end_jump);
            }
        }
        self.emit_instruction(
            CodeInstruction::MoveValue {
                target_slot,
                source_slot: array_slot,
            },
            InstructionPlace::default(),
        );
    }

    /// The array a literal makes when its keys are all written in the
    /// script and differ, with `null` in the place of each value that isn't
    /// written; and whether each one is. `None` for any other literal.
    fn create_array_template(
        &mut self,
        element_items: &[ArrayElement],
    ) -> Option<(ScriptConstant, Vec<bool>)> {
        if element_items.len() > MOST_TEMPLATE_ELEMENTS
            || element_items.iter().any(|array_element| {
                array_element.is_spread
                    || array_element.element_value.is_shared_element()
                    || array_element
                        .key_value
                        .as_ref()
                        .is_some_and(|key_value| !is_constant_expression(key_value))
            })
        {
            return None;
        }
        let has_keys = self.has_text_key(element_items);
        let mut array_value = ArrayValue::create_with_room(has_keys, element_items.len())?;
        let mut written_places = Vec::with_capacity(element_items.len());
        for (element_index, array_element) in element_items.iter().enumerate() {
            let key_constant = match &array_element.key_value {
                Some(key_value) => Some(self.fold_array(key_value)?),
                None => None,
            };
            let written_constant = self.fold_array(&array_element.element_value);
            written_places.push(written_constant.is_some());
            let element_item =
                create_constant_item(&written_constant.unwrap_or(ScriptConstant::NullValue))?;
            add_constant_element(&mut array_value, key_constant, element_item)?;
            // A key written twice has one place.
            if array_value.find_view().count_elements() != element_index + 1 {
                return None;
            }
        }
        // The values go to the places in the order they are written in:
        // not so in a list with a key past its next place.
        if !array_value.find_view().is_filled_whole() {
            return None;
        }
        array_value.note_key_types();
        Some((ScriptConstant::ArrayItems(array_value), written_places))
    }

    /// Makes an array from its template ([`Self::create_array_template`]):
    /// a copy, then each value that isn't written, in its place. For an
    /// array a variable keeps (`is_kept`), the values are worked out
    /// first, so that nothing comes between the copy and the step that
    /// moves it: the interpreter and a compiled program then write over
    /// the array the variable holds, when they can. A variable read
    /// before a value that is worked out is copied where PHP reads it:
    /// what comes after may change it, or warn.
    fn compile_template(
        &mut self,
        element_items: &[ArrayElement],
        (array_template, written_places): (ScriptConstant, &[bool]),
        (array_slot, is_kept): (u32, bool),
    ) {
        let source_operand = self.add_constant(array_template);
        let filled_elements = element_items
            .iter()
            .enumerate()
            .filter(|(place_index, _)| !written_places[*place_index]);
        let mut compiled_elements = Vec::new();
        if is_kept {
            let last_worked = filled_elements
                .clone()
                .filter(|(_, array_element)| !is_late_read(&array_element.element_value))
                .map(|(place_index, _)| place_index)
                .next_back();
            for (place_index, array_element) in filled_elements.clone() {
                let element_value = &array_element.element_value;
                let source_compiled = match element_value {
                    ScriptExpression::VariableRead { .. }
                        if last_worked.is_some_and(|worked_place| place_index < worked_place) =>
                    {
                        let read_compiled = self.compile_value(element_value);
                        self.copy_read_value(read_compiled, read_compiled.read_line)
                    }
                    _ => self.compile_value(element_value),
                };
                compiled_elements.push(source_compiled);
            }
        }
        self.emit_instruction(
            CodeInstruction::CopyValue {
                target_slot: array_slot,
                source_operand,
            },
            InstructionPlace::default(),
        );
        for (element_index, (place_index, array_element)) in filled_elements.enumerate() {
            let source_compiled = match compiled_elements.get(element_index) {
                Some(&source_compiled) => source_compiled,
                None => self.compile_value(&array_element.element_value),
            };
            let element_line = array_element.line_number;
            self.emit_instruction(
                CodeInstruction::SetPlace {
                    target_slot: array_slot,
                    source_operand: source_compiled.value_operand,
                    place_index: place_index as u32,
                    is_moved: source_compiled.is_moved(),
                },
                create_place(element_line, [element_line, 0]),
            );
        }
    }

    /// The values of an array written in the script that has others inside,
    /// for a variable that keeps it: `None`, with nothing emitted, when it
    /// has none that is made from a template too. Every value of all of
    /// them is worked out here, in the order PHP does it, so that nothing
    /// that may warn comes once the variable's array is taken apart.
    #[cfg(not(nphp_runtime))]
    fn compile_nested(
        &mut self,
        element_items: &[ArrayElement],
        kept_slot: u32,
    ) -> Option<FilledArray> {
        let has_inner = element_items
            .iter()
            .take(INNER_PLACE_COUNT)
            .any(|array_element| self.find_inner_template(array_element).is_some());
        has_inner.then(|| {
            let mut worked_count = self.count_worked(element_items);
            self.compile_filled(element_items, kept_slot, &mut worked_count)
        })
    }

    /// How many values of an array written in the script, and of those
    /// inside it, are neither written nor a variable's.
    #[cfg(not(nphp_runtime))]
    fn count_worked(&mut self, element_items: &[ArrayElement]) -> usize {
        element_items
            .iter()
            .map(
                |array_element| match self.find_inner_template(array_element) {
                    Some(inner_items) => self.count_worked(inner_items),
                    None => usize::from(!is_late_read(&array_element.element_value)),
                },
            )
            .sum()
    }

    /// The elements of an element's array, and its template, when it has
    /// one and is not written whole.
    #[cfg(not(nphp_runtime))]
    fn find_inner_template<'element>(
        &mut self,
        array_element: &'element ArrayElement,
    ) -> Option<&'element [ArrayElement]> {
        let ScriptExpression::ArrayLiteral { element_items, .. } = &array_element.element_value
        else {
            return None;
        };
        if self.fold_array(&array_element.element_value).is_some() {
            return None;
        }
        self.create_array_template(element_items)
            .map(|_| &element_items[..])
    }

    #[cfg(not(nphp_runtime))]
    fn compile_filled(
        &mut self,
        element_items: &[ArrayElement],
        kept_slot: u32,
        worked_count: &mut usize,
    ) -> FilledArray {
        let (array_template, written_places) = self
            .create_array_template(element_items)
            .expect("the caller asked for a template");
        let mut place_values = Vec::new();
        for (place_index, array_element) in element_items.iter().enumerate() {
            if written_places[place_index] {
                continue;
            }
            let place_value = match self.find_inner_template(array_element) {
                Some(inner_items) if place_index < INNER_PLACE_COUNT => PlaceValue::InnerArray(
                    self.compile_filled(inner_items, kept_slot, worked_count),
                ),
                _ => {
                    let element_value = &array_element.element_value;
                    if !is_late_read(element_value) {
                        *worked_count -= 1;
                    }
                    let read_compiled = self.compile_value(element_value);
                    // What comes after may change a variable, the one that
                    // keeps the array is taken apart, and one with no value
                    // has PHP's warning, whose handler may look at that one.
                    PlaceValue::WorkedValue(
                        if read_compiled.is_moved()
                            || *worked_count == 0
                                && self.is_set_variable(element_value)
                                && read_compiled.value_operand != ValueOperand::SlotValue(kept_slot)
                        {
                            read_compiled
                        } else {
                            self.copy_read_value(read_compiled, read_compiled.read_line)
                        },
                    )
                }
            };
            place_values.push((place_index as u32, array_element.line_number, place_value));
        }
        FilledArray {
            array_template,
            place_values,
        }
    }

    /// Makes the array of [`Self::compile_nested`] in `array_slot`, and
    /// moves it to `kept_slot`: the arrays inside first, each over the one
    /// at its place of the array there, which is taken out for it.
    #[cfg(not(nphp_runtime))]
    fn emit_nested(&mut self, filled_array: FilledArray, kept_slot: u32, array_slot: u32) {
        let mut set_steps = Vec::new();
        for (place_index, element_line, place_value) in filled_array.place_values {
            let worked_value = match place_value {
                PlaceValue::WorkedValue(worked_value) => worked_value,
                PlaceValue::InnerArray(inner_array) => {
                    let [inner_slot, made_slot] =
                        core::array::from_fn(|_| self.allocate_temporary());
                    self.emit_instruction(
                        CodeInstruction::ChangeArray {
                            target_slot: NO_RESULT_SLOT,
                            changed_slot: inner_slot,
                            argument_slot: kept_slot,
                            argument_count: 1,
                            function_place: (FIRST_ARRAY_FUNCTION - TAKE_INNER_FUNCTION) as u8,
                            call_bits: (place_index as u8) << INNER_PLACE_SHIFT,
                        },
                        InstructionPlace::default(),
                    );
                    self.emit_nested(inner_array, inner_slot, made_slot);
                    CompiledValue {
                        value_operand: ValueOperand::SlotValue(inner_slot),
                        read_line: 0,
                    }
                }
            };
            set_steps.push((
                CodeInstruction::SetPlace {
                    target_slot: array_slot,
                    source_operand: worked_value.value_operand,
                    place_index,
                    is_moved: worked_value.is_moved(),
                },
                create_place(element_line, [element_line, 0]),
            ));
        }
        let source_operand = self.add_constant(filled_array.array_template);
        self.emit_instruction(
            CodeInstruction::CopyValue {
                target_slot: array_slot,
                source_operand,
            },
            InstructionPlace::default(),
        );
        for (set_step, set_place) in set_steps {
            self.emit_instruction(set_step, set_place);
        }
        self.emit_instruction(
            CodeInstruction::MoveValue {
                target_slot: kept_slot,
                source_slot: array_slot,
            },
            InstructionPlace::default(),
        );
    }

    /// Whether a key written in an array literal is a string that is no
    /// whole number: the array is then a table from its first element,
    /// as PHP's is. With no such key it starts as a list, and stays one
    /// while its keys keep it one (`[0 => 'a', 1 => 'b']`, `[5 => 'a']`),
    /// which is what PHP's array is too: what `$list[] = ...` takes as its
    /// key after elements were taken out depends on it.
    fn has_text_key(&mut self, element_items: &[ArrayElement]) -> bool {
        element_items.iter().any(|array_element| {
            let Some(key_value) = &array_element.key_value else {
                return false;
            };
            let Some(key_constant) = self.fold_array(key_value) else {
                return false;
            };
            matches!(
                find_array_key(
                    view_constant(&key_constant),
                    KeyUse::PlainKey,
                    &NoticeList::default()
                ),
                Ok(ArrayKey::TextKey(_))
            )
        })
    }

    /// An array whose keys and values are all written in the script, made
    /// now; `None` when one isn't, or gives a warning or an error where it
    /// runs.
    fn fold_array(&mut self, array_expression: &ScriptExpression) -> Option<ScriptConstant> {
        let ScriptExpression::ArrayLiteral { element_items, .. } = array_expression else {
            return match array_expression {
                ScriptExpression::ConstantValue(script_constant) => Some(script_constant.clone()),
                _ if is_constant_expression(array_expression) => {
                    let (pair_operation, left_value, right_value, _) =
                        find_pair_parts(array_expression)?;
                    let (left_constant, right_constant) =
                        (self.fold_array(left_value)?, self.fold_array(right_value)?);
                    let (left_operand, right_operand) = (
                        self.add_constant(left_constant),
                        self.add_constant(right_constant),
                    );
                    let folded_operand =
                        self.fold_pair(pair_operation, left_operand, right_operand)?;
                    self.find_constant(folded_operand)
                }
                _ => None,
            };
        };
        if element_items.is_empty() {
            return Some(ScriptConstant::ArrayItems(ArrayValue::create_empty()));
        }
        if element_items
            .iter()
            .any(|array_element| array_element.is_spread)
        {
            return None;
        }
        // Looked at before anything is made: most arrays that aren't
        // written out say so soon.
        if element_items.iter().any(|array_element| {
            array_element
                .key_value
                .iter()
                .chain([&array_element.element_value])
                .any(|part_value| {
                    !matches!(part_value, ScriptExpression::ArrayLiteral { .. })
                        && !is_constant_expression(part_value)
                })
        }) {
            return None;
        }
        let has_keys = self.has_text_key(element_items);
        let mut array_value = ArrayValue::create_with_room(has_keys, element_items.len())?;
        for array_element in element_items {
            let key_constant = match &array_element.key_value {
                Some(key_value) => Some(self.fold_array(key_value)?),
                None => None,
            };
            let element_item =
                create_constant_item(&self.fold_array(&array_element.element_value)?)?;
            add_constant_element(&mut array_value, key_constant, element_item)?;
        }
        array_value.note_key_types();
        Some(ScriptConstant::ArrayItems(array_value))
    }

    /// A string with variables in it: the parts that are written out or
    /// are variables wait until there are [`JOINED_PART_COUNT`], and are
    /// joined at once. They are joined before a part that could change one
    /// of them is worked out, or that could warn before one of them does;
    /// one that may be an array is made a string before such a part. PHP
    /// joins only two parts once it has both.
    fn compile_join_parts(&mut self, part_items: &[TemplatePart], target_slot: u32) {
        let mut joined_slot = None;
        let mut waiting_items: Vec<CompiledValue> = Vec::new();
        // The waiting parts that may be arrays, with their lines.
        let mut unsettled_items: Vec<(usize, u32)> = Vec::new();
        // The line of the waiting variables: each warns at its own.
        let mut waiting_line = None;
        // An array gives a warning too, whatever it came from.
        let mut last_line = None;
        for template_part in part_items {
            let part_value = &template_part.part_value;
            let is_variable = matches!(part_value, ScriptExpression::VariableRead { .. });
            let is_worked_out = !is_variable
                && !matches!(part_value, ScriptExpression::ConstantValue(_))
                && part_items.len() > 2;
            let must_join = if is_variable {
                waiting_line.is_some_and(|line_number| line_number != template_part.line_number)
            } else if !is_worked_out {
                false
            } else {
                is_changing_variables(part_value) && waiting_line.is_some()
                    || waiting_items.iter().any(|part_compiled| {
                        part_compiled.read_line > 0
                            && !matches!(
                                part_compiled.value_operand,
                                ValueOperand::SlotValue(slot_index)
                                    if self.surely_set_slots.contains(&slot_index)
                            )
                    })
            };
            if must_join || waiting_items.len() == JOINED_PART_COUNT {
                self.settle_first_part(part_items, &mut waiting_items, &unsettled_items);
                let next_slot = joined_slot.unwrap_or_else(|| self.allocate_temporary());
                let part_line = waiting_line.or(last_line);
                self.emit_joined_parts(joined_slot, &waiting_items, part_line, next_slot);
                joined_slot = Some(next_slot);
                waiting_items.clear();
                unsettled_items.clear();
                waiting_line = None;
            }
            if is_worked_out {
                for &(waiting_index, part_line) in &unsettled_items {
                    self.settle_joined_part(&mut waiting_items[waiting_index], part_line);
                }
                unsettled_items.clear();
            }
            // A part is read as it is written: what comes after looks at
            // how the script writes it, for the warning of an array.
            let was_keeping = core::mem::replace(&mut self.keeps_known_arrays, false);
            // PHP joins two parts once it has both.
            let late_compiled = match part_items {
                [_, other_part]
                    if waiting_items.is_empty() && has_own_steps(&other_part.part_value) =>
                {
                    self.compile_late(part_value, false)
                }
                _ => None,
            };
            let part_compiled = match late_compiled {
                Some(late_compiled) => late_compiled,
                None => self.compile_value(part_value),
            };
            waiting_items.push(part_compiled);
            self.keeps_known_arrays = was_keeping;
            if is_variable_alone(part_value)
                || matches!(part_value, ScriptExpression::ReadOffset { .. })
            {
                unsettled_items.push((waiting_items.len() - 1, template_part.line_number));
            }
            last_line = Some(template_part.line_number);
            if is_variable {
                waiting_line = last_line;
            }
        }
        if joined_slot.is_none() {
            self.settle_first_part(part_items, &mut waiting_items, &unsettled_items);
        }
        let part_line = waiting_line.or(last_line);
        self.emit_joined_parts(joined_slot, &waiting_items, part_line, target_slot);
    }

    /// Two parts of a longer string joined on their own: the first, when
    /// it is an array, warns before the second, when it has no value.
    fn settle_first_part(
        &mut self,
        part_items: &[TemplatePart],
        waiting_items: &mut [CompiledValue],
        unsettled_items: &[(usize, u32)],
    ) {
        if let ([first_compiled, second_compiled], Some(&(0, part_line))) =
            (waiting_items, unsettled_items.first())
            && part_items.len() > 2
            && second_compiled.read_line > 0
            && !matches!(
                second_compiled.value_operand,
                ValueOperand::SlotValue(slot_index) if self.surely_set_slots.contains(&slot_index)
            )
        {
            self.settle_joined_part(first_compiled, part_line);
        }
    }

    /// Has a waiting part give its warning now, when it is an array.
    fn settle_joined_part(&mut self, part_compiled: &mut CompiledValue, line_number: u32) {
        self.settle_late_reads(&[Some(*part_compiled)]);
        // An element just read into a temporary value of its own is
        // settled where it is.
        let settled_slot = match (part_compiled.value_operand, self.instruction_items.last()) {
            (
                ValueOperand::SlotValue(read_slot),
                Some(
                    &CodeInstruction::ReadOffset { target_slot, .. }
                    | &CodeInstruction::ReadPath { target_slot, .. },
                ),
            ) if read_slot == target_slot
                && read_slot >= self.variable_count
                && part_compiled.read_line == 0 =>
            {
                read_slot
            }
            _ => self.allocate_temporary(),
        };
        self.emit_instruction(
            CodeInstruction::CastValue {
                cast_kind: CastKind::JoinedPart,
                target_slot: settled_slot,
                source_operand: part_compiled.value_operand,
            },
            create_place(line_number, [part_compiled.read_line, 0]),
        );
        *part_compiled = CompiledValue {
            value_operand: ValueOperand::SlotValue(settled_slot),
            read_line: 0,
        };
    }

    /// `a . b . c . ...` (`(a . b) . c`), its parts joined in as few
    /// steps as can be, with written values joined now. PHP works out the
    /// second part, then reads both variables and joins them; from the
    /// third on, it joins each part as soon as it has it. So a part that
    /// runs code, from the third on, first joins the variables waiting;
    /// and a second part that may have no value is joined with the first
    /// at once, as its warning comes before the first is turned into text.
    fn compile_join_chain(
        &mut self,
        script_expression: &ScriptExpression,
        line_number: u32,
        target_slot: u32,
    ) {
        let mut part_values = Vec::new();
        list_join_parts(script_expression, &mut part_values);
        let mut joined_slot = None;
        let mut is_array_first = false;
        let mut waiting_items: Vec<CompiledValue> = Vec::new();
        let is_second_worked_out = part_values
            .get(1)
            .is_some_and(|second_value| has_own_steps(second_value));
        for (part_index, part_value) in part_values.into_iter().enumerate() {
            let is_variable = matches!(part_value, ScriptExpression::VariableRead { .. });
            let is_waiting_variable = waiting_items.iter().any(|waiting_compiled| {
                matches!(waiting_compiled.value_operand, ValueOperand::SlotValue(_))
            });
            let is_third = joined_slot.is_some() || waiting_items.len() >= 2;
            if !is_variable
                && !is_constant_expression(part_value)
                && is_third
                && is_waiting_variable
            {
                self.flush_join_parts(&mut joined_slot, &mut waiting_items, line_number);
            }
            for waiting_compiled in &mut waiting_items {
                *waiting_compiled =
                    self.settle_warning(*waiting_compiled, is_shared_read(part_value), line_number);
            }
            let late_compiled = match part_index == 0 && is_second_worked_out {
                true => self.compile_late(part_value, false),
                false => None,
            };
            let mut part_compiled = match late_compiled {
                Some(late_compiled) => late_compiled,
                None => self.compile_value(part_value),
            };
            // An array written in the script warns before any variable, once
            // PHP has both sides.
            if is_array_first {
                is_array_first = false;
                if let Some(first_compiled) = waiting_items.first_mut() {
                    self.settle_joined_part(first_compiled, line_number);
                }
            }
            if let ValueOperand::ConstantItem(constant_index) = part_compiled.value_operand
                && matches!(
                    self.constant_items[constant_index as usize],
                    ScriptConstant::ArrayItems(_)
                )
            {
                if waiting_items.is_empty() && joined_slot.is_none() {
                    is_array_first = true;
                } else {
                    self.settle_joined_part(&mut part_compiled, line_number);
                }
            }
            if let ValueOperand::SlotValue(slot_index) = part_compiled.value_operand
                && part_compiled.read_line > 0
                && !self.surely_set_slots.contains(&slot_index)
                && !is_third
                && is_waiting_variable
            {
                waiting_items.push(part_compiled);
                self.flush_join_parts(&mut joined_slot, &mut waiting_items, line_number);
                continue;
            }
            if !matches!(part_compiled.value_operand, ValueOperand::SlotValue(_)) {
                // A value written in the script, as text, with the one
                // before it when that is written too.
                let empty_operand = self.add_text(b"");
                let (left_operand, joins_last) = match waiting_items.last() {
                    Some(last_compiled)
                        if !matches!(last_compiled.value_operand, ValueOperand::SlotValue(_)) =>
                    {
                        (last_compiled.value_operand, true)
                    }
                    _ => (empty_operand, false),
                };
                match self.fold_pair(
                    PairOperation::JoinText,
                    left_operand,
                    part_compiled.value_operand,
                ) {
                    Some(folded_operand) if joins_last => {
                        if let Some(last_compiled) = waiting_items.last_mut() {
                            last_compiled.value_operand = folded_operand;
                        }
                        continue;
                    }
                    Some(folded_operand) => part_compiled.value_operand = folded_operand,
                    // A float that is not a number warns where it runs.
                    None => {
                        let part_slot = self.allocate_temporary();
                        self.emit_instruction(
                            CodeInstruction::CopyValue {
                                target_slot: part_slot,
                                source_operand: part_compiled.value_operand,
                            },
                            InstructionPlace::default(),
                        );
                        part_compiled.value_operand = ValueOperand::SlotValue(part_slot);
                    }
                }
            }
            if waiting_items.len() == JOINED_PART_COUNT {
                self.flush_join_parts(&mut joined_slot, &mut waiting_items, line_number);
            }
            waiting_items.push(part_compiled);
        }
        self.emit_joined_parts(joined_slot, &waiting_items, Some(line_number), target_slot);
    }

    /// Joins the parts waiting in a chain of `.` into the string joined
    /// so far, a temporary value.
    fn flush_join_parts(
        &mut self,
        joined_slot: &mut Option<u32>,
        waiting_items: &mut Vec<CompiledValue>,
        line_number: u32,
    ) {
        if waiting_items.is_empty() {
            return;
        }
        let next_slot = joined_slot.unwrap_or_else(|| self.allocate_temporary());
        self.emit_joined_parts(*joined_slot, waiting_items, Some(line_number), next_slot);
        *joined_slot = Some(next_slot);
        waiting_items.clear();
    }

    /// `target = joined . parts`: `joined_slot` holds the parts joined
    /// before, if any. When it is the target too, it grows where it is.
    fn emit_joined_parts(
        &mut self,
        joined_slot: Option<u32>,
        waiting_items: &[CompiledValue],
        waiting_line: Option<u32>,
        target_slot: u32,
    ) {
        let (mut join_instruction, join_place) = self.create_joined_parts(
            joined_slot,
            waiting_items,
            waiting_line,
            joined_slot == Some(target_slot),
        );
        join_instruction.set_target(target_slot);
        self.emit_instruction(join_instruction, join_place);
    }

    /// The instruction of [`Self::emit_joined_parts`], with no target yet
    /// (the joined string itself, when `is_growing`); what must run before
    /// it is emitted.
    fn create_joined_parts(
        &mut self,
        joined_slot: Option<u32>,
        waiting_items: &[CompiledValue],
        waiting_line: Option<u32>,
        is_growing: bool,
    ) -> (CodeInstruction, InstructionPlace) {
        for &waiting_compiled in waiting_items {
            self.settle_late_reads(&[Some(waiting_compiled)]);
        }
        let joined_value = joined_slot.map(|joined_slot| CompiledValue {
            value_operand: ValueOperand::SlotValue(joined_slot),
            read_line: 0,
        });
        let line_number = waiting_line.unwrap_or(0);
        let (left_compiled, right_compiled) = match (joined_value, waiting_items) {
            (Some(joined_value), [part_compiled]) => (joined_value, *part_compiled),
            (None, [first_compiled, second_compiled]) => (*first_compiled, *second_compiled),
            (None, [part_compiled]) => (
                CompiledValue {
                    value_operand: self.add_constant(ScriptConstant::TextBytes(Vec::new())),
                    read_line: 0,
                },
                *part_compiled,
            ),
            _ => {
                let is_growing =
                    is_growing || joined_slot.is_some() && waiting_items.len() == JOINED_PART_COUNT;
                let joined_items: Vec<CompiledValue> = joined_value
                    .filter(|_| !is_growing)
                    .into_iter()
                    .chain(waiting_items.iter().copied())
                    .collect();
                let mut part_operands = [PartOperand::NO_PART; JOINED_PART_COUNT];
                for (part_operand, part_compiled) in part_operands.iter_mut().zip(joined_items) {
                    *part_operand = PartOperand::create_part(part_compiled.value_operand)
                        .expect("a part that is written out is text");
                }
                let mut parts_instruction = CodeInstruction::JoinParts {
                    target_slot: 0,
                    part_items: part_operands,
                };
                let parts_place = create_place(line_number, [0, 0]);
                let (Some(joined_value), true) = (joined_value, is_growing) else {
                    return (parts_instruction, parts_place);
                };
                let parts_slot = self.allocate_temporary();
                parts_instruction.set_target(parts_slot);
                self.emit_instruction(parts_instruction, parts_place);
                (
                    joined_value,
                    CompiledValue {
                        value_operand: ValueOperand::SlotValue(parts_slot),
                        read_line: 0,
                    },
                )
            }
        };
        (
            CodeInstruction::JoinValues {
                target_slot: 0,
                left_operand: left_compiled.value_operand,
                right_operand: right_compiled.value_operand,
            },
            create_place(
                line_number,
                [left_compiled.read_line, right_compiled.read_line],
            ),
        )
    }

    /// The slot that holds the string an offset is written in: the
    /// variable's own, or a temporary value for one found by its name.
    fn find_container_slot(
        &mut self,
        base_target: &AssignTarget,
        name_operand: Option<ValueOperand>,
        (line_number, is_quiet): (u32, bool),
        is_taken: bool,
    ) -> u32 {
        match (base_target, name_operand) {
            (AssignTarget::VariableSlot(variable_slot), _) => *variable_slot as u32,
            (_, Some(name_operand)) => {
                let target_slot = self.allocate_temporary();
                self.emit_instruction(
                    CodeInstruction::ReadByName {
                        target_slot,
                        name_operand,
                        frame_index: self.current_frame_index,
                        is_quiet,
                        is_taken,
                    },
                    create_place(line_number, [0, 0]),
                );
                target_slot
            }
            _ => unreachable!("a variable found by its name has one"),
        }
    }

    /// The variable used with `&` that `name_operand` names, if it is one.
    /// A path changes its value where it is
    /// ([`crate::array_paths::change_path`]).
    fn find_shared_container(&self, name_operand: Option<ValueOperand>) -> Option<u32> {
        let name_index = find_global_name(name_operand?)?;
        match self.global_name_items[name_index].1 {
            Some(KnownPlace::OwnShared(variable_slot, _)) => Some(variable_slot),
            _ => None,
        }
    }

    /// The value a write puts in the array `name_operand` names, and
    /// whether the array may be taken out of its variable meanwhile
    /// ([`CodeInstruction::ReadByName`]'s `is_taken`). A value that is a
    /// variable is read before, as it may be that one; when it may have no
    /// value, which warns only when the write runs, the array stays where
    /// it is, and is copied.
    fn settle_named_source(
        &mut self,
        name_operand: Option<ValueOperand>,
        source_compiled: Option<CompiledValue>,
    ) -> (Option<CompiledValue>, bool) {
        if name_operand.is_none() {
            return (source_compiled, false);
        }
        match source_compiled {
            Some(CompiledValue {
                value_operand: ValueOperand::SlotValue(source_slot),
                read_line,
            }) if read_line > 0 => {
                if !self.surely_set_slots.contains(&source_slot) {
                    return (source_compiled, false);
                }
                let source_compiled = source_compiled
                    .map(|source_compiled| self.copy_read_value(source_compiled, read_line));
                (source_compiled, true)
            }
            _ => (source_compiled, true),
        }
    }

    /// Gives the changed value back to the variable `name_operand` names,
    /// which has it alone again.
    fn give_named_value(
        &mut self,
        name_operand: ValueOperand,
        container_slot: u32,
        line_number: u32,
    ) {
        self.emit_write_by_name(name_operand, container_slot, line_number);
        self.emit_instruction(
            CodeInstruction::UnsetSlot {
                variable_slot: container_slot,
                keeps_room: false,
            },
            InstructionPlace::default(),
        );
    }

    /// `current(<value>)` and the others of an array's own pointer. Those
    /// that move it take a variable by reference: it is changed in place.
    fn compile_pointer_use(
        &mut self,
        pointer_use: PointerUse,
        pointed_value: &ScriptExpression,
        target_slot: u32,
        line_number: u32,
    ) {
        let emit_use = |block_compiler: &mut Self, source_compiled: CompiledValue| {
            block_compiler.emit_instruction(
                CodeInstruction::UsePointer {
                    target_slot,
                    source_operand: source_compiled.value_operand,
                    pointer_use,
                    is_moved: source_compiled.is_moved(),
                },
                create_place(line_number, [source_compiled.read_line, 0]),
            );
        };
        if !pointer_use.is_moving() {
            let source_compiled = self.compile_value(pointed_value);
            emit_use(self, source_compiled);
            return;
        }
        match &find_changed_target(pointed_value) {
            Some(AssignTarget::ElementList { .. } | AssignTarget::SharedTarget(_)) => {
                unreachable!("only `=` and `foreach` take an array apart")
            }
            Some(AssignTarget::VariableSlot(variable_slot)) => emit_use(
                self,
                CompiledValue {
                    value_operand: ValueOperand::SlotValue(*variable_slot as u32),
                    read_line: line_number,
                },
            ),
            Some(offset_target @ AssignTarget::TextOffset { .. }) => self.compile_path_change(
                offset_target,
                PathAction::MovePointer(pointer_use),
                None,
                target_slot,
            ),
            Some(named_target @ AssignTarget::NamedVariable { name_value, .. }) => {
                let name_operand = self.compile_steady_name(name_value, None);
                let container_slot = self.find_container_slot(
                    named_target,
                    Some(name_operand),
                    (line_number, true),
                    true,
                );
                let result_slot = self.allocate_temporary();
                self.emit_instruction(
                    CodeInstruction::UsePointer {
                        target_slot: result_slot,
                        source_operand: ValueOperand::SlotValue(container_slot),
                        pointer_use,
                        is_moved: false,
                    },
                    create_place(line_number, [0, 0]),
                );
                self.give_named_value(name_operand, container_slot, line_number);
                self.give_result(target_slot, result_slot);
            }
            None => {
                let Some(held_slot) = self.compile_plain_value(
                    pointed_value,
                    pointer_use.find_function(),
                    line_number,
                ) else {
                    return;
                };
                emit_use(
                    self,
                    CompiledValue {
                        value_operand: ValueOperand::SlotValue(held_slot),
                        read_line: 0,
                    },
                );
            }
        }
    }

    /// What is no variable, for a function that takes one by reference: the
    /// slot of what a call gives, with PHP's notice; `None` after PHP's
    /// error for any other value.
    fn compile_plain_value(
        &mut self,
        plain_value: &ScriptExpression,
        function_number: i64,
        line_number: u32,
    ) -> Option<u32> {
        let is_call = matches!(
            plain_value,
            ScriptExpression::CallFunction { .. }
                | ScriptExpression::CallByName { .. }
                | ScriptExpression::EvalCode { .. }
                | ScriptExpression::IncludeFile { .. }
                | ScriptExpression::IncludePath { .. }
        );
        let held_slot = self.allocate_temporary();
        self.compile_into(plain_value, held_slot);
        if !is_call {
            self.emit_instruction(
                CodeInstruction::RefuseReference {
                    function_number: function_number as i32,
                },
                create_place(line_number, [0, 0]),
            );
            return None;
        }
        self.give_notice(E_NOTICE, PASSED_NOTICE, line_number);
        Some(held_slot)
    }

    /// `array_push($array, ...)` and the others that change the array of
    /// their first value, a variable or an element. It is found first, as
    /// PHP does, then the other values are worked out.
    fn compile_array_change(
        &mut self,
        function_number: i64,
        change_call: &ScriptExpression,
        target_slot: u32,
    ) {
        let ScriptExpression::CallByName {
            argument_items,
            line_number,
            ..
        } = change_call
        else {
            unreachable!("a call by its name")
        };
        let (changed_value, later_items) = argument_items
            .split_first()
            .expect("the array's place is a value");
        let Some(changed_place) =
            self.find_changed_place(changed_value, function_number, *line_number)
        else {
            return;
        };
        let mut call_bits = if self.is_strict_file() {
            STRICT_CALL_BIT
        } else {
            0
        };
        let argument_slot = self.slot_count;
        if has_spread(later_items) {
            call_bits |= SPREAD_CHANGE_BIT;
            let list_slot = self.allocate_temporary();
            self.compile_value_list(
                later_items,
                &None,
                (list_slot, NO_RESULT_SLOT),
                *line_number,
            );
        } else {
            for _ in later_items {
                self.allocate_temporary();
            }
            for (value_slot, later_value) in (argument_slot..).zip(later_items) {
                self.compile_into(later_value, value_slot);
            }
        }
        let argument_count = if call_bits & SPREAD_CHANGE_BIT != 0 {
            1
        } else {
            later_items.len() as u32
        };
        self.emit_array_change(
            (function_number, call_bits),
            changed_place,
            (argument_slot, argument_count),
            (*line_number, target_slot),
        );
    }

    /// The call itself, once its values are worked out.
    fn emit_array_change(
        &mut self,
        (function_number, call_bits): (i64, u8),
        changed_place: ChangedPlace,
        (argument_slot, argument_count): (u32, u32),
        (line_number, target_slot): (u32, u32),
    ) {
        let (changed_slot, result_slot) = match changed_place {
            ChangedPlace::OwnSlot(changed_slot) | ChangedPlace::HeldSlot(changed_slot) => {
                (changed_slot, target_slot)
            }
            ChangedPlace::NamedVariable(name_operand) => {
                let changed_slot = self.allocate_temporary();
                self.emit_instruction(
                    CodeInstruction::ReadByName {
                        target_slot: changed_slot,
                        name_operand,
                        frame_index: self.current_frame_index,
                        is_quiet: true,
                        is_taken: true,
                    },
                    create_place(line_number, [0, 0]),
                );
                let result_slot = match target_slot {
                    NO_RESULT_SLOT => NO_RESULT_SLOT,
                    _ => self.allocate_temporary(),
                };
                (changed_slot, result_slot)
            }
        };
        self.emit_instruction(
            CodeInstruction::ChangeArray {
                target_slot: result_slot,
                changed_slot,
                argument_slot,
                argument_count,
                function_place: (FIRST_ARRAY_FUNCTION - function_number) as u8,
                call_bits,
            },
            create_place(line_number, [0, 0]),
        );
        match changed_place {
            ChangedPlace::OwnSlot(_) => {}
            ChangedPlace::HeldSlot(_) => self.release_temporary(changed_slot),
            ChangedPlace::NamedVariable(name_operand) => {
                self.give_named_value(name_operand, changed_slot, line_number);
                if target_slot != NO_RESULT_SLOT {
                    self.give_result(target_slot, result_slot);
                }
            }
        }
    }

    /// Where the array a function changes is; `None` after PHP's error for
    /// what is no variable.
    fn find_changed_place(
        &mut self,
        changed_value: &ScriptExpression,
        function_number: i64,
        line_number: u32,
    ) -> Option<ChangedPlace> {
        let changed_target = match changed_value {
            // The reader made every element one of these.
            ScriptExpression::ShareElement { element_target, .. } => Some(element_target.clone()),
            _ => find_changed_target(changed_value),
        };
        let Some(changed_target) = changed_target else {
            let held_slot =
                self.compile_plain_value(changed_value, function_number, line_number)?;
            return Some(ChangedPlace::HeldSlot(held_slot));
        };
        if let AssignTarget::VariableSlot(variable_slot) = changed_target {
            return Some(ChangedPlace::OwnSlot(variable_slot as u32));
        }
        if let Some(variable_slot) = find_shared_slot(&changed_target) {
            return Some(ChangedPlace::OwnSlot(variable_slot));
        }
        if let AssignTarget::NamedVariable { name_value, .. } = &changed_target {
            return Some(ChangedPlace::NamedVariable(
                self.compile_steady_name(name_value, None),
            ));
        }
        let reference_slot = self.allocate_temporary();
        self.compile_share(&changed_target, reference_slot);
        Some(ChangedPlace::HeldSlot(reference_slot))
    }

    /// `gettype(<value>)`: the number of the value's type, then the read of
    /// its name.
    pub(crate) fn emit_type_name(
        &mut self,
        type_names: &[&str],
        named_compiled: CompiledValue,
        line_number: u32,
    ) -> TypeNameRead {
        let type_slot = self.allocate_temporary();
        self.emit_instruction(
            CodeInstruction::CastValue {
                cast_kind: CastKind::TypeNumber,
                target_slot: type_slot,
                source_operand: named_compiled.value_operand,
            },
            create_place(line_number, [named_compiled.read_line, 0]),
        );
        TypeNameRead {
            container_operand: self.add_text_list(type_names),
            type_slot,
        }
    }

    /// The constant list of these strings.
    fn add_text_list(&mut self, text_items: &[&str]) -> ValueOperand {
        let mut array_value =
            ArrayValue::create_with_room(false, text_items.len()).expect("room for a few names");
        for text_item in text_items {
            let element_item =
                create_constant_item(&ScriptConstant::TextBytes(text_item.as_bytes().to_vec()))
                    .expect("room for a few names");
            array_value.append_item(element_item).expect("a new list");
        }
        self.add_constant(ScriptConstant::ArrayItems(array_value))
    }

    /// `settype(<value>, <type>)`: what the value becomes, written in the
    /// element it is, when it is one's reference.
    #[cold]
    #[inline(never)]
    fn compile_type_change(
        &mut self,
        changed_value: &ScriptExpression,
        type_value: &ScriptExpression,
        line_number: u32,
        target_slot: u32,
    ) {
        let callee_slot = self.allocate_temporary();
        let value_slot = self.allocate_temporary();
        let type_slot = self.allocate_temporary();
        let mut element_slot = None;
        if let ScriptExpression::ShareElement { .. } = changed_value {
            let shared_slot = self.allocate_temporary();
            self.compile_into(changed_value, shared_slot);
            element_slot = Some(shared_slot);
        }
        // PHP gives the function the variable itself: its value is read
        // once the type is worked out.
        self.compile_into(type_value, type_slot);
        match element_slot {
            Some(shared_slot) => {
                self.emit_instruction(
                    CodeInstruction::ReadShared {
                        target_slot: value_slot,
                        variable_slot: shared_slot,
                        frame_index: 0,
                        is_quiet: true,
                        is_taken: false,
                    },
                    InstructionPlace::default(),
                );
            }
            None => self.compile_into(changed_value, value_slot),
        }
        self.emit_own_number(SET_TYPE_FUNCTION, callee_slot);
        let result_slot = self.allocate_temporary();
        self.emit_instruction(
            CodeInstruction::CallFound {
                target_slot: result_slot,
                callee_slot,
                argument_slot: value_slot,
                argument_count: 2,
            },
            create_place(line_number, [0, 0]),
        );
        if let Some(shared_slot) = element_slot {
            self.emit_instruction(
                CodeInstruction::WriteShared {
                    variable_slot: shared_slot,
                    source_operand: ValueOperand::SlotValue(result_slot),
                },
                InstructionPlace::default(),
            );
            self.release_temporary(shared_slot);
        }
        self.give_result(target_slot, result_slot);
    }

    /// A value of a call of the function found in `callee_slot`.
    fn compile_found_value(
        &mut self,
        argument_value: &ScriptExpression,
        (target_slot, callee_slot): (u32, u32),
    ) {
        if let ScriptExpression::ShareFound(found_argument) = argument_value {
            self.compile_found_argument(found_argument, (target_slot, callee_slot));
        } else {
            self.compile_into(argument_value, target_slot);
        }
    }

    /// After a call of a function found by name: the references its values
    /// may be go, or an array one is of would still share the element.
    fn release_shared_values(&mut self, argument_items: &[ScriptExpression], first_slot: u32) {
        for (argument_slot, argument_value) in (first_slot..).zip(argument_items) {
            if matches!(argument_value, ScriptExpression::ShareFound(_)) {
                self.release_temporary(argument_slot);
            }
        }
    }

    /// A value for the function found in `callee_slot`, by reference when
    /// that is one that takes it so.
    #[cold]
    #[inline(never)]
    fn compile_found_argument(
        &mut self,
        found_argument: &FoundArgument,
        (target_slot, callee_slot): (u32, u32),
    ) {
        let FoundArgument {
            argument_value,
            sharing_items,
            asked_parameter,
            is_user_call,
            is_unbuilt,
            line_number,
        } = found_argument;
        let asked_place = asked_parameter
            .as_ref()
            .map(|asked_parameter| self.find_asked_place(asked_parameter));
        // Only one of the two ways runs, each with its own keys.
        let shared_target = match argument_value {
            _ if *is_user_call || *is_unbuilt => None,
            ScriptExpression::ShareElement { element_target, .. } => Some(element_target.clone()),
            _ => find_changed_target(argument_value),
        };
        if let Some(shared_target) = shared_target {
            let mut share_jumps: Vec<usize> = sharing_items
                .iter()
                .map(|sharing_function| {
                    self.emit_function_look(callee_slot, sharing_function.function_index, true)
                })
                .collect();
            if let Some(asked_place) = asked_place {
                share_jumps.push(self.emit_parameter_look(callee_slot, asked_place, true));
            }
            let mut branch_start = self.enter_branch();
            if let ScriptExpression::ShareElement { .. } = argument_value {
                // `name($list[])` of one that takes a value.
                self.emit_instruction(
                    CodeInstruction::RefuseUnbuilt { is_call: false },
                    create_place(*line_number, [0, 0]),
                );
            } else {
                self.compile_into(argument_value, target_slot);
            }
            self.leave_branch(&mut branch_start);
            let end_jump = self.emit_instruction(
                CodeInstruction::JumpTo { target_index: 0 },
                InstructionPlace::default(),
            );
            let share_index = self.instruction_items.len() as u32;
            for share_jump in share_jumps {
                self.patch_jump(share_jump, share_index);
            }
            let mut branch_start = self.enter_branch();
            self.compile_share(&shared_target, target_slot);
            self.leave_branch(&mut branch_start);
            let end_index = self.instruction_items.len() as u32;
            self.patch_jump(end_jump, end_index);
            return;
        }
        // A function that takes it by reference gets the call's reference.
        if let ScriptExpression::SharedCall(shared_call) = argument_value
            && !*is_user_call
        {
            let mut end_jumps = Vec::new();
            let look_items = sharing_items
                .iter()
                .map(|sharing_function| Ok(sharing_function.function_index))
                .chain(asked_place.map(Err));
            for look_item in look_items {
                let next_jump = match look_item {
                    Ok(function_index) => {
                        self.emit_function_look(callee_slot, function_index, false)
                    }
                    Err(asked_place) => self.emit_parameter_look(callee_slot, asked_place, false),
                };
                let mut branch_start = self.enter_branch();
                self.compile_into(&shared_call.call_expression, target_slot);
                self.bind_result(
                    NO_RESULT_SLOT,
                    target_slot,
                    (Some(PASSED_NOTICE), *line_number),
                );
                self.leave_branch(&mut branch_start);
                end_jumps.push(self.emit_jump());
                let next_index = self.find_next_index();
                self.patch_jump(next_jump, next_index);
            }
            self.compile_into(argument_value, target_slot);
            let end_index = self.find_next_index();
            for end_jump in end_jumps {
                self.patch_jump(end_jump, end_index);
            }
            return;
        }
        self.compile_into(argument_value, target_slot);
        for sharing_function in sharing_items {
            let next_jump =
                self.emit_function_look(callee_slot, sharing_function.function_index, false);
            if *is_unbuilt {
                self.emit_instruction(
                    CodeInstruction::RefuseUnbuilt { is_call: false },
                    create_place(*line_number, [0, 0]),
                );
            } else if let Some(user_warning) = &sharing_function.user_warning {
                self.give_notice(E_WARNING, user_warning, *line_number);
            } else if argument_value.is_call_result() {
                self.bind_result(
                    NO_RESULT_SLOT,
                    target_slot,
                    (Some(PASSED_NOTICE), *line_number),
                );
            } else {
                self.emit_instruction(
                    CodeInstruction::RefuseArgument {
                        function_index: sharing_function.function_index as u32,
                        parameter_index: sharing_function.parameter_index as u32,
                    },
                    create_place(*line_number, [0, 0]),
                );
            }
            let next_index = self.instruction_items.len() as u32;
            self.patch_jump(next_jump, next_index);
        }
        let Some(asked_place) = asked_place else {
            return;
        };
        if !*is_unbuilt && !*is_user_call && argument_value.is_call_result() {
            let next_jump = self.emit_parameter_look(callee_slot, asked_place, false);
            self.bind_result(
                NO_RESULT_SLOT,
                target_slot,
                (Some(PASSED_NOTICE), *line_number),
            );
            self.patch_jump_here(next_jump);
            return;
        }
        let asked_use = if *is_unbuilt {
            AskedUse::RefuseUnbuilt
        } else if *is_user_call {
            AskedUse::WarnValue
        } else {
            AskedUse::RefuseValue
        };
        self.ask_parameter(callee_slot, asked_place, asked_use, *line_number);
    }

    #[cold]
    #[inline(never)]
    fn give_notice(&mut self, error_level: i64, notice_text: &str, line_number: u32) {
        let text_index = self.text_items.len() as u32;
        self.text_items.push(notice_text.as_bytes().to_vec());
        self.emit_instruction(
            CodeInstruction::GiveNotice {
                error_level: error_level as u32,
                text_index,
            },
            create_place(line_number, [0, 0]),
        );
    }

    /// The name of the variable an offset is written in, when it is found
    /// by its name, and the values of the offsets' keys; `None` for `[]`.
    fn compile_key_list(
        &mut self,
        base_target: &AssignTarget,
        key_items: &[Option<ScriptExpression>],
    ) -> (Option<ValueOperand>, Vec<Option<CompiledValue>>) {
        let name_operand = match base_target {
            AssignTarget::NamedVariable { name_value, .. } => {
                Some(self.compile_steady_name(name_value, None))
            }
            _ => None,
        };
        let compiled_items = key_items
            .iter()
            .map(|key_value| {
                key_value
                    .as_ref()
                    .map(|key_value| self.compile_key(key_value))
            })
            .collect();
        (name_operand, compiled_items)
    }

    /// `$text[<key>] = <value>`: the key is worked out first, then the
    /// value, then the string is changed. What is written goes into
    /// `result_slot` (or nowhere, [`NO_RESULT_SLOT`]).
    fn compile_offset_write(
        &mut self,
        assign_target: &AssignTarget,
        assigned_value: &ScriptExpression,
        result_slot: u32,
    ) {
        let AssignTarget::TextOffset {
            base_target,
            key_items,
            line_number,
        } = assign_target
        else {
            unreachable!("an offset is written");
        };
        let (name_operand, compiled_items) = self.compile_key_list(base_target, key_items);
        let value_compiled = self.compile_value(assigned_value);
        self.emit_offset_write(
            (base_target, name_operand),
            &compiled_items,
            (value_compiled, *line_number),
            result_slot,
        );
    }

    /// Writes a value at an offset, once the keys are worked out.
    fn emit_offset_write(
        &mut self,
        (base_target, name_operand): (&AssignTarget, Option<ValueOperand>),
        compiled_items: &[Option<CompiledValue>],
        (value_compiled, line_number): (CompiledValue, u32),
        result_slot: u32,
    ) {
        self.settle_late_reads(compiled_items);
        let ([Some(key_compiled)], None) =
            (compiled_items, self.find_shared_container(name_operand))
        else {
            self.emit_path_change(
                (base_target, name_operand),
                compiled_items,
                (PathAction::StoreValue, Some(value_compiled), line_number),
                result_slot,
            );
            return;
        };
        let (source_compiled, is_taken) =
            self.settle_named_source(name_operand, Some(value_compiled));
        let value_compiled = source_compiled.unwrap_or(value_compiled);
        let container_slot =
            self.find_container_slot(base_target, name_operand, (line_number, true), is_taken);
        let key_compiled = self.settle_own_key(*key_compiled, container_slot, line_number);
        let value_compiled = self.settle_container(value_compiled, container_slot, line_number);
        let stored_operand = self.create_stored(value_compiled.value_operand);
        let written_slot = self.find_result_slot(result_slot, container_slot, name_operand);
        self.emit_instruction(
            CodeInstruction::WriteOffset {
                result_slot: written_slot,
                container_slot,
                key_operand: key_compiled.value_operand,
                stored_operand,
                is_moved: value_compiled.is_moved(),
            },
            create_pair_place(line_number, key_compiled, value_compiled),
        );
        if let Some(name_operand) = name_operand {
            self.give_named_value(name_operand, container_slot, line_number);
        }
        self.give_result(result_slot, written_slot);
    }

    /// Where a write leaves its value for `result_slot`: a temporary value
    /// when that is the written variable (`$list = ($list[] = 1)`), or may
    /// be, as one found by its name.
    fn find_result_slot(
        &mut self,
        result_slot: u32,
        container_slot: u32,
        name_operand: Option<ValueOperand>,
    ) -> u32 {
        if result_slot == container_slot || name_operand.is_some() && result_slot != NO_RESULT_SLOT
        {
            self.allocate_temporary()
        } else {
            result_slot
        }
    }

    /// Gives `result_slot` the value left in `written_slot`.
    fn give_result(&mut self, result_slot: u32, written_slot: u32) {
        if written_slot != result_slot {
            self.emit_instruction(
                CodeInstruction::MoveValue {
                    target_slot: result_slot,
                    source_slot: written_slot,
                },
                InstructionPlace::default(),
            );
        }
    }

    /// An operand kept in 8 bytes.
    fn create_stored(&mut self, value_operand: ValueOperand) -> StoredOperand {
        match value_operand {
            ValueOperand::SlotValue(slot_index) => StoredOperand::SlotValue(slot_index),
            ValueOperand::ConstantItem(constant_index) => {
                StoredOperand::ConstantItem(constant_index)
            }
            ValueOperand::ConstantValue(integer_value) => StoredOperand::ConstantItem(
                self.find_constant_index(ScriptConstant::IntegerNumber(integer_value)),
            ),
        }
    }

    /// A key that is the written variable itself (`$list[$list] = 1`): PHP
    /// reads it once the variable is an array, when it had no value.
    fn settle_own_key(
        &mut self,
        key_compiled: CompiledValue,
        container_slot: u32,
        line_number: u32,
    ) -> CompiledValue {
        if key_compiled.value_operand != ValueOperand::SlotValue(container_slot) {
            return key_compiled;
        }
        let target_slot = self.allocate_temporary();
        let present_jump = self.emit_instruction(
            CodeInstruction::JumpIfPresent {
                checked_slot: container_slot,
                jump_when: true,
                target_index: 0,
            },
            InstructionPlace::default(),
        );
        self.emit_instruction(
            CodeInstruction::StartArray {
                target_slot,
                element_count: 0,
                has_keys: false,
            },
            InstructionPlace::default(),
        );
        let end_jump = self.emit_instruction(
            CodeInstruction::JumpTo { target_index: 0 },
            InstructionPlace::default(),
        );
        let present_index = self.instruction_items.len() as u32;
        self.patch_jump(present_jump, present_index);
        self.emit_instruction(
            CodeInstruction::CastValue {
                cast_kind: CastKind::OwnKey,
                target_slot,
                source_operand: key_compiled.value_operand,
            },
            create_place(line_number, [line_number, 0]),
        );
        let end_index = self.instruction_items.len() as u32;
        self.patch_jump(end_jump, end_index);
        CompiledValue {
            value_operand: ValueOperand::SlotValue(target_slot),
            read_line: 0,
        }
    }

    /// A key or a value of a path that is the changed variable itself
    /// (`$list[0] = $list`): read before it is changed.
    fn settle_container(
        &mut self,
        compiled_value: CompiledValue,
        container_slot: u32,
        line_number: u32,
    ) -> CompiledValue {
        if compiled_value.value_operand == ValueOperand::SlotValue(container_slot) {
            self.copy_read_value(compiled_value, line_number)
        } else {
            compiled_value
        }
    }

    /// `$list[<key>]++`, `$list[<key>] += <value>`: the keys and the right
    /// side are worked out first, then what is there is changed. The value
    /// it gives goes into `result_slot` (or nowhere, [`NO_RESULT_SLOT`]).
    fn compile_path_change(
        &mut self,
        assign_target: &AssignTarget,
        path_action: PathAction,
        right_value: Option<&ScriptExpression>,
        result_slot: u32,
    ) {
        let AssignTarget::TextOffset {
            base_target,
            key_items,
            line_number,
        } = assign_target
        else {
            unreachable!("an offset is changed");
        };
        let (name_operand, compiled_items) = self.compile_key_list(base_target, key_items);
        let right_compiled = right_value.map(|right_value| self.compile_value(right_value));
        self.emit_path_change(
            (base_target, name_operand),
            &compiled_items,
            (path_action, right_compiled, *line_number),
            result_slot,
        );
    }

    /// [`CodeInstruction::ChangePath`], once the keys and the value are
    /// worked out.
    fn emit_path_change(
        &mut self,
        (base_target, name_operand): (&AssignTarget, Option<ValueOperand>),
        compiled_items: &[Option<CompiledValue>],
        (path_action, source_compiled, line_number): (PathAction, Option<CompiledValue>, u32),
        result_slot: u32,
    ) {
        self.settle_late_reads(compiled_items);
        let shared_target = self
            .find_shared_container(name_operand)
            .map(|variable_slot| AssignTarget::VariableSlot(variable_slot as usize));
        let (base_target, name_operand) = match &shared_target {
            Some(shared_target) => (shared_target, None),
            None => (base_target, name_operand),
        };
        // One found by its name warns here when it has no value: then it is
        // `null`, of which `ChangePath` says nothing.
        let (source_compiled, is_taken) = self.settle_named_source(name_operand, source_compiled);
        let container_slot = self.find_container_slot(
            base_target,
            name_operand,
            (
                line_number,
                matches!(
                    path_action,
                    PathAction::StoreValue
                        | PathAction::RemoveItem
                        | PathAction::MovePointer(_)
                        | PathAction::TakeReference
                        | PathAction::StoreReference
                ),
            ),
            is_taken,
        );
        let settled_items: Vec<Option<CompiledValue>> = compiled_items
            .iter()
            .map(|key_compiled| {
                key_compiled.map(|key_compiled| {
                    if path_action == PathAction::RemoveItem {
                        self.settle_container(key_compiled, container_slot, line_number)
                    } else {
                        self.settle_own_key(key_compiled, container_slot, line_number)
                    }
                })
            })
            .collect();
        let (stored_operand, is_moved) = match source_compiled {
            Some(source_compiled) => {
                let settled_compiled =
                    self.settle_container(source_compiled, container_slot, line_number);
                (
                    self.create_stored(settled_compiled.value_operand),
                    settled_compiled.is_moved(),
                )
            }
            None => (StoredOperand::NO_VALUE, false),
        };
        let written_slot = self.find_result_slot(result_slot, container_slot, name_operand);
        self.emit_instruction(
            CodeInstruction::ChangePath {
                result_slot: written_slot,
                container_slot,
                stored_operand,
                path_action,
                key_count: settled_items.len() as u32,
                is_moved,
            },
            create_place(line_number, [line_number, line_number]),
        );
        self.emit_path_keys(&settled_items, line_number);
        if let Some(name_operand) = name_operand {
            self.give_named_value(name_operand, container_slot, line_number);
        }
        self.give_result(result_slot, written_slot);
    }

    /// `$text[<key>] ??= <value>`: the value is worked out, and written,
    /// only when the string has no such character.
    fn compile_offset_fill(
        &mut self,
        (base_target, key_items, line_number): (&AssignTarget, &[Option<ScriptExpression>], u32),
        filling_value: &ScriptExpression,
        target_slot: Option<u32>,
    ) {
        let (name_operand, compiled_items) = self.compile_key_list(base_target, key_items);
        let container_slot =
            self.find_container_slot(base_target, name_operand, (line_number, true), false);
        let found_slot = self.allocate_temporary();
        self.emit_offset_read(
            CompiledValue {
                value_operand: ValueOperand::SlotValue(container_slot),
                read_line: 0,
            },
            &compiled_items,
            (OffsetReadKind::FallbackCheck, line_number),
            found_slot,
        );
        if name_operand.is_some() {
            // The variable alone has its value again.
            self.emit_instruction(
                CodeInstruction::UnsetSlot {
                    variable_slot: container_slot,
                    keeps_room: false,
                },
                InstructionPlace::default(),
            );
        }
        let present_jump = self.emit_instruction(
            CodeInstruction::JumpIfPresent {
                checked_slot: found_slot,
                jump_when: true,
                target_index: 0,
            },
            InstructionPlace::default(),
        );
        let value_compiled = self.compile_value(filling_value);
        // PHP reads a key that is a variable again for the write.
        let written_items: Vec<Option<CompiledValue>> = key_items
            .iter()
            .zip(&compiled_items)
            .map(|(key_value, &key_compiled)| {
                key_value
                    .as_ref()
                    .and_then(|key_value| self.compile_late(key_value, false))
                    .or(key_compiled)
            })
            .collect();
        self.emit_offset_write(
            (base_target, name_operand),
            &written_items,
            (value_compiled, line_number),
            target_slot.unwrap_or(NO_RESULT_SLOT),
        );
        let end_jump = target_slot.map(|_| {
            self.emit_instruction(
                CodeInstruction::JumpTo { target_index: 0 },
                InstructionPlace::default(),
            )
        });
        let present_index = self.instruction_items.len() as u32;
        self.patch_jump(present_jump, present_index);
        if let (Some(target_slot), Some(end_jump)) = (target_slot, end_jump) {
            self.emit_copy(target_slot, found_slot);
            let end_index = self.instruction_items.len() as u32;
            self.patch_jump(end_jump, end_index);
        }
    }

    /// The value `=` or `??=` gives a variable, into `target_slot`. A
    /// variable read for it is read where the variable it is given to is
    /// (`variable_line`), as in PHP.
    fn compile_assigned(
        &mut self,
        assigned_value: &ScriptExpression,
        target_slot: u32,
        variable_line: u32,
    ) {
        if let ScriptExpression::VariableRead { variable_slot, .. } = assigned_value {
            self.emit_instruction(
                CodeInstruction::CopyValue {
                    target_slot,
                    source_operand: ValueOperand::SlotValue(*variable_slot as u32),
                },
                create_place(0, [variable_line, 0]),
            );
            return;
        }
        self.compile_into(assigned_value, target_slot);
    }

    /// `++` or `--` on a variable: gives the slot of its new value (the
    /// variable's own, or a temporary value for one found by its name).
    fn compile_step(
        &mut self,
        assign_target: &AssignTarget,
        step_direction: StepDirection,
        line_number: u32,
    ) -> u32 {
        match assign_target {
            AssignTarget::ElementList { .. } | AssignTarget::SharedTarget(_) => {
                unreachable!("only `=` and `foreach` take an array apart")
            }
            AssignTarget::VariableSlot(variable_slot) => {
                let variable_slot = *variable_slot as u32;
                self.emit_instruction(
                    CodeInstruction::StepSlot {
                        variable_slot,
                        step_direction,
                    },
                    create_place(line_number, [line_number, 0]),
                );
                variable_slot
            }
            AssignTarget::NamedVariable { name_value, .. } => {
                let name_operand = self.compile_steady_name(name_value, None);
                let value_slot = self.emit_read_by_name(name_operand, false, line_number);
                self.emit_instruction(
                    CodeInstruction::StepSlot {
                        variable_slot: value_slot,
                        step_direction,
                    },
                    create_place(line_number, [0, 0]),
                );
                self.emit_write_by_name(name_operand, value_slot, line_number);
                value_slot
            }
            AssignTarget::TextOffset { .. } => {
                let value_slot = self.allocate_temporary();
                self.compile_path_change(
                    assign_target,
                    PathAction::StepValue {
                        step_direction,
                        gives_old: false,
                    },
                    None,
                    value_slot,
                );
                value_slot
            }
        }
    }

    /// `$name <operator>= <value>`: the value is worked out first, then
    /// the variable is read, as PHP does. Gives the slot of the variable's
    /// new value, as [`BlockCompiler::compile_step`] does.
    fn compile_combine(
        &mut self,
        assign_target: &AssignTarget,
        combine_operator: CombineOperator,
        right_value: &ScriptExpression,
        line_number: u32,
    ) -> u32 {
        let (value_slot, right_compiled, name_operand) = match assign_target {
            AssignTarget::ElementList { .. } | AssignTarget::SharedTarget(_) => {
                unreachable!("only `=` and `foreach` take an array apart")
            }
            AssignTarget::VariableSlot(variable_slot) => {
                let value_slot = *variable_slot as u32;
                let right_compiled = self.compile_value(right_value);
                self.emit_variable_combine(
                    value_slot,
                    combine_operator,
                    right_compiled,
                    line_number,
                );
                return value_slot;
            }
            AssignTarget::NamedVariable {
                name_value,
                line_number: name_line,
            } => {
                let name_compiled = self.compile_waiting_value(name_value);
                let mut right_compiled = self.compile_waiting_value(right_value);
                self.settle_late_reads(&[Some(name_compiled)]);
                let name_operand = self.compile_steady_name(name_value, Some(name_compiled));
                if let ScriptExpression::SharedName {
                    is_global: false, ..
                } = &**name_value
                {
                    // A variable of the scope: the right side comes first.
                    self.settle_late_reads(&[Some(right_compiled)]);
                    right_compiled = self.copy_unsure_value(right_compiled, line_number);
                }
                // A name the reader made for a variable has no line.
                let read_line = match *name_line {
                    0 => line_number,
                    name_line => name_line,
                };
                // PHP adds to the array the variable holds, and to no copy.
                let is_shared = matches!(&**name_value, ScriptExpression::SharedName { .. });
                let is_taken = is_shared
                    && combine_operator
                        == CombineOperator::ComputeNumber(ArithmeticOperator::AddOperator)
                    && (matches!(
                        right_value,
                        ScriptExpression::ArrayLiteral { .. }
                            | ScriptExpression::ConstantValue(ScriptConstant::ArrayItems(_))
                    ) || may_hold_block(right_value));
                let value_slot = self.emit_read_by_name(name_operand, is_taken, read_line);
                self.settle_late_reads(&[Some(right_compiled)]);
                // Of an array and itself, PHP makes one string.
                if is_shared
                    && combine_operator == CombineOperator::JoinText
                    && find_taken_slot(right_value).is_some()
                    && find_taken_slot(right_value) == find_shared_slot(assign_target)
                {
                    let mut joined_compiled = CompiledValue {
                        value_operand: ValueOperand::SlotValue(value_slot),
                        read_line: 0,
                    };
                    self.settle_joined_part(&mut joined_compiled, line_number);
                    right_compiled = joined_compiled;
                    self.emit_instruction(
                        CodeInstruction::CopyValue {
                            target_slot: value_slot,
                            source_operand: joined_compiled.value_operand,
                        },
                        InstructionPlace::default(),
                    );
                }
                (value_slot, right_compiled, name_operand)
            }
            AssignTarget::TextOffset { .. } => {
                let value_slot = self.allocate_temporary();
                self.compile_path_change(
                    assign_target,
                    PathAction::from(combine_operator),
                    Some(right_value),
                    value_slot,
                );
                return value_slot;
            }
        };
        self.emit_combine(
            value_slot,
            combine_operator,
            (right_compiled, 0),
            line_number,
        );
        self.emit_write_by_name(name_operand, value_slot, line_number);
        value_slot
    }

    /// `$name <operator>= <value>` on a variable of the scope, once the
    /// value is worked out.
    fn emit_variable_combine(
        &mut self,
        variable_slot: u32,
        combine_operator: CombineOperator,
        mut right_compiled: CompiledValue,
        line_number: u32,
    ) {
        // PHP reads the right side before the variable: where both are
        // variables that may have no value, the right one's warning comes
        // first.
        if right_compiled.value_operand != ValueOperand::SlotValue(variable_slot)
            && !self.surely_set_slots.contains(&variable_slot)
        {
            right_compiled = self.copy_unsure_value(right_compiled, line_number);
        }
        self.emit_combine(
            variable_slot,
            combine_operator,
            (right_compiled, line_number),
            line_number,
        );
    }

    /// A copy of a variable that may have no value, for its warning to come
    /// before what is read next; any other value as it is.
    fn copy_unsure_value(
        &mut self,
        compiled_value: CompiledValue,
        line_number: u32,
    ) -> CompiledValue {
        match compiled_value.value_operand {
            ValueOperand::SlotValue(value_slot)
                if compiled_value.read_line > 0 && !self.surely_set_slots.contains(&value_slot) =>
            {
                self.copy_read_value(compiled_value, line_number)
            }
            _ => compiled_value,
        }
    }

    /// The operation of `<operator>=` on `value_slot`, which is read on
    /// `left_line` when it is a variable.
    fn emit_combine(
        &mut self,
        value_slot: u32,
        combine_operator: CombineOperator,
        (right_compiled, left_line): (CompiledValue, u32),
        line_number: u32,
    ) {
        let left_operand = ValueOperand::SlotValue(value_slot);
        let right_operand = right_compiled.value_operand;
        // `$list .= $list`: PHP warns of the array once, as the left side
        // is a string by the time it reads the right one.
        if combine_operator == CombineOperator::JoinText
            && right_operand == left_operand
            && self.surely_set_slots.contains(&value_slot)
        {
            self.emit_instruction(
                CodeInstruction::CastValue {
                    cast_kind: CastKind::JoinedPart,
                    target_slot: value_slot,
                    source_operand: left_operand,
                },
                create_place(line_number, [line_number, 0]),
            );
        }
        self.emit_instruction(
            match combine_operator {
                CombineOperator::ComputeNumber(arithmetic_operator) => {
                    CodeInstruction::ArithmeticValue {
                        arithmetic_operator,
                        target_slot: value_slot,
                        left_operand,
                        right_operand,
                    }
                }
                CombineOperator::JoinText => CodeInstruction::JoinValues {
                    target_slot: value_slot,
                    left_operand,
                    right_operand,
                },
            },
            create_place(line_number, [left_line, right_compiled.read_line]),
        );
    }

    /// `$name ??= <value>`, whose value goes into `target_slot`, when
    /// there is one: the value is worked out only when the variable has
    /// none, or is `null`.
    fn compile_fill(
        &mut self,
        assign_target: &AssignTarget,
        filling_value: &ScriptExpression,
        line_number: u32,
        target_slot: Option<u32>,
    ) {
        let mut branch_start = self.enter_branch();
        match assign_target {
            AssignTarget::ElementList { .. } | AssignTarget::SharedTarget(_) => {
                unreachable!("only `=` and `foreach` take an array apart")
            }
            AssignTarget::VariableSlot(variable_slot) => {
                let variable_slot = *variable_slot as u32;
                let present_jump = self.emit_instruction(
                    CodeInstruction::JumpIfPresent {
                        checked_slot: variable_slot,
                        jump_when: true,
                        target_index: 0,
                    },
                    InstructionPlace::default(),
                );
                self.compile_assigned(filling_value, variable_slot, line_number);
                let end_index = self.instruction_items.len() as u32;
                self.patch_jump(present_jump, end_index);
                if let Some(target_slot) = target_slot {
                    self.emit_copy(target_slot, variable_slot);
                }
            }
            AssignTarget::NamedVariable { name_value, .. } => {
                let name_compiled = self.compile_value(name_value);
                let value_slot = self.allocate_temporary();
                self.emit_instruction(
                    CodeInstruction::ReadByName {
                        target_slot: value_slot,
                        name_operand: name_compiled.value_operand,
                        frame_index: self.current_frame_index,
                        is_quiet: true,
                        is_taken: false,
                    },
                    create_place(line_number, [name_compiled.read_line, 0]),
                );
                let present_jump = self.emit_instruction(
                    CodeInstruction::JumpIfPresent {
                        checked_slot: value_slot,
                        jump_when: true,
                        target_index: 0,
                    },
                    InstructionPlace::default(),
                );
                let mut write_name = name_compiled;
                if matches!(filling_value, ScriptExpression::VariableRead { .. }) {
                    write_name = self.settle_name(name_compiled);
                }
                self.compile_assigned(filling_value, value_slot, line_number);
                self.emit_instruction(
                    CodeInstruction::WriteByName {
                        name_operand: write_name.value_operand,
                        source_operand: ValueOperand::SlotValue(value_slot),
                        frame_index: self.current_frame_index,
                    },
                    create_place(line_number, [write_name.read_line, 0]),
                );
                let end_index = self.instruction_items.len() as u32;
                self.patch_jump(present_jump, end_index);
                if let Some(target_slot) = target_slot {
                    self.emit_copy(target_slot, value_slot);
                }
            }
            AssignTarget::TextOffset {
                base_target,
                key_items,
                line_number,
            } => self.compile_offset_fill(
                (base_target, key_items, *line_number),
                filling_value,
                target_slot,
            ),
        }
        self.leave_branch(&mut branch_start);
    }

    /// The name of a variable that is read and then written: a variable
    /// that may have no value is copied, so that it warns once, as in PHP.
    /// `name_compiled` is the name's value, when it is worked out already.
    fn compile_steady_name(
        &mut self,
        name_value: &ScriptExpression,
        name_compiled: Option<CompiledValue>,
    ) -> ValueOperand {
        let name_compiled = match name_compiled {
            Some(name_compiled) => name_compiled,
            None => self.compile_waiting_value(name_value),
        };
        let name_operand = self.settle_name(name_compiled).value_operand;
        // An array or NAN warns each time it is made a string, and the
        // name is read twice: it is made one once, where it is first
        // read, into a temporary value both reads use.
        let may_warn = match name_operand {
            ValueOperand::SlotValue(_) => true,
            ValueOperand::ConstantValue(_) => false,
            ValueOperand::ConstantItem(constant_index) => {
                match self.constant_items.get(constant_index as usize) {
                    Some(ScriptConstant::ArrayItems(_)) => true,
                    Some(ScriptConstant::FloatNumber(float_value)) => float_value.is_nan(),
                    _ => false,
                }
            }
        };
        if !may_warn {
            return name_operand;
        }
        let settled_slot = self.allocate_temporary();
        self.waiting_name_items.push((settled_slot, name_operand));
        ValueOperand::SlotValue(settled_slot)
    }

    /// A variable's name, read now when it is a variable that may have no
    /// value, so that its warning comes here, once.
    fn settle_name(&mut self, name_compiled: CompiledValue) -> CompiledValue {
        if let Some(name_index) = find_global_name(name_compiled.value_operand) {
            let (inner_name, known_slot) = self.global_name_items[name_index];
            let settled_name = self.settle_name(inner_name);
            self.global_name_items[name_index] = (settled_name, known_slot);
            return name_compiled;
        }
        match name_compiled.value_operand {
            ValueOperand::SlotValue(name_slot)
                if name_compiled.read_line > 0 && !self.surely_set_slots.contains(&name_slot) =>
            {
                self.copy_read_value(name_compiled, name_compiled.read_line)
            }
            _ => name_compiled,
        }
    }

    /// The two sides of an operator. PHP reads a variable alone when it
    /// has both, so the right side may change the left one.
    fn compile_sides(
        &mut self,
        left_value: &ScriptExpression,
        right_value: &ScriptExpression,
        line_number: u32,
    ) -> (CompiledValue, CompiledValue) {
        let late_compiled = match has_own_steps(right_value) {
            true => self.compile_late(left_value, false),
            false => None,
        };
        let mut left_compiled = match late_compiled {
            Some(late_compiled) => late_compiled,
            None => self.compile_value(left_value),
        };
        left_compiled =
            self.settle_warning(left_compiled, is_shared_read(right_value), line_number);
        let right_compiled = self.compile_value(right_value);
        self.settle_late_reads(&[Some(left_compiled)]);
        (left_compiled, right_compiled)
    }

    /// Reads a variable that may have no value now when what comes next
    /// (`is_shared_next`) is one used with `&`, which warns where it is
    /// read: the first of the two warns first.
    fn settle_warning(
        &mut self,
        compiled_value: CompiledValue,
        is_shared_next: bool,
        line_number: u32,
    ) -> CompiledValue {
        let ValueOperand::SlotValue(value_slot) = compiled_value.value_operand else {
            return compiled_value;
        };
        if !is_shared_next
            || compiled_value.read_line == 0
            || self.surely_set_slots.contains(&value_slot)
        {
            return compiled_value;
        }
        let copied_value = self.copy_read_value(compiled_value, line_number);
        if let (Some(read_slots), ValueOperand::SlotValue(copy_slot)) =
            (&mut self.named_read_slots, copied_value.value_operand)
        {
            read_slots.push(copy_slot);
        }
        copied_value
    }

    /// The key of an element: a variable alone is read by the step that
    /// uses the key ([`Self::settle_late_reads`]).
    fn compile_key(&mut self, key_value: &ScriptExpression) -> CompiledValue {
        match self.compile_late(key_value, false) {
            Some(late_compiled) => late_compiled,
            None => self.compile_value(key_value),
        }
    }

    /// A variable used with `&`, or one that `global` or `static` links,
    /// that PHP reads only once it has worked out
    /// what comes after it: a temporary value, which has the variable's once
    /// [`Self::settle_late_reads`] is told of it. `None` for any other
    /// expression.
    fn compile_late(
        &mut self,
        script_expression: &ScriptExpression,
        is_quiet: bool,
    ) -> Option<CompiledValue> {
        self.compile_late_into(script_expression, is_quiet, None)
    }

    /// Has the variable [`Self::compile_late`] gave `target_slot` for read
    /// into it once more, unless its first read waits still. Nothing for
    /// any other expression.
    fn read_late_again(&mut self, script_expression: &ScriptExpression, target_slot: u32) {
        let is_waiting = self
            .late_read_items
            .iter()
            .any(|&(late_slot, ..)| late_slot == target_slot);
        if !is_waiting {
            self.compile_late_into(script_expression, false, Some(target_slot));
        }
    }

    /// Forgets the read of a variable no step uses.
    fn drop_late_read(&mut self, compiled_value: CompiledValue) {
        self.late_read_items.retain(|&(late_slot, ..)| {
            compiled_value.value_operand != ValueOperand::SlotValue(late_slot)
        });
    }

    /// [`Self::compile_late`] into a slot, or a new temporary value.
    fn compile_late_into(
        &mut self,
        script_expression: &ScriptExpression,
        is_quiet: bool,
        target_slot: Option<u32>,
    ) -> Option<CompiledValue> {
        let ScriptExpression::VariableByName {
            name_value,
            line_number,
        } = script_expression
        else {
            return None;
        };
        let known_place = match **name_value {
            // `$GLOBALS['name']` is read where it stands.
            ScriptExpression::SharedName {
                variable_slot,
                is_global: false,
            } => Ok(variable_slot as u32),
            ScriptExpression::LinkedName { linked_place } => {
                Err(self.find_linked_slot(linked_place))
            }
            _ => return None,
        };
        let target_slot = target_slot.unwrap_or_else(|| self.allocate_temporary());
        self.late_read_items.push((
            target_slot,
            match known_place {
                Ok(variable_slot) => CodeInstruction::ReadShared {
                    target_slot,
                    variable_slot,
                    frame_index: self.current_frame_index,
                    is_quiet,
                    is_taken: false,
                },
                Err(global_slot) => CodeInstruction::ReadGlobal {
                    target_slot,
                    global_slot,
                    is_quiet: true,
                    is_taken: false,
                },
            },
            create_place(*line_number, [0, 0]),
        ));
        Some(CompiledValue {
            value_operand: ValueOperand::SlotValue(target_slot),
            read_line: 0,
        })
    }

    /// The name of a variable that is written once its value is worked out,
    /// or that value: PHP reads a variable that is one only then.
    fn compile_waiting_value(&mut self, script_expression: &ScriptExpression) -> CompiledValue {
        match self.compile_late(script_expression, false) {
            Some(late_compiled) => late_compiled,
            None => self.compile_value(script_expression),
        }
    }

    /// Reads the variables among `compiled_items` that wait for the step
    /// that comes now, in their order.
    fn settle_late_reads(&mut self, compiled_items: &[Option<CompiledValue>]) {
        if self.late_read_items.is_empty() {
            return;
        }
        for late_compiled in compiled_items.iter().flatten() {
            let late_place = self.late_read_items.iter().position(|&(late_slot, ..)| {
                late_compiled.value_operand == ValueOperand::SlotValue(late_slot)
            });
            if let Some(late_place) = late_place {
                let (_, read_instruction, read_place) = self.late_read_items.remove(late_place);
                self.emit_instruction(read_instruction, read_place);
            }
        }
    }

    /// A variable's value, read now into a temporary value.
    fn copy_read_value(&mut self, compiled_value: CompiledValue, read_line: u32) -> CompiledValue {
        let copy_slot = self.allocate_temporary();
        self.emit_instruction(
            CodeInstruction::CopyValue {
                target_slot: copy_slot,
                source_operand: compiled_value.value_operand,
            },
            create_place(0, [read_line, 0]),
        );
        CompiledValue {
            value_operand: ValueOperand::SlotValue(copy_slot),
            read_line: 0,
        }
    }

    /// The value of the variable `name_operand` names, in a new temporary
    /// value; `null`, with PHP's warning, when it has none.
    fn emit_read_by_name(
        &mut self,
        name_operand: ValueOperand,
        is_taken: bool,
        line_number: u32,
    ) -> u32 {
        let target_slot = self.allocate_temporary();
        self.emit_instruction(
            CodeInstruction::ReadByName {
                target_slot,
                name_operand,
                frame_index: self.current_frame_index,
                is_quiet: false,
                is_taken,
            },
            create_place(line_number, [0, 0]),
        );
        target_slot
    }

    fn emit_write_by_name(
        &mut self,
        name_operand: ValueOperand,
        source_slot: u32,
        line_number: u32,
    ) {
        self.emit_instruction(
            CodeInstruction::WriteByName {
                name_operand,
                source_operand: ValueOperand::SlotValue(source_slot),
                frame_index: self.current_frame_index,
            },
            create_place(line_number, [0, 0]),
        );
    }

    /// `target = source`, where `source_slot` surely has a value.
    fn emit_copy(&mut self, target_slot: u32, source_slot: u32) {
        self.emit_instruction(
            CodeInstruction::CopyValue {
                target_slot,
                source_operand: ValueOperand::SlotValue(source_slot),
            },
            InstructionPlace::default(),
        );
    }

    /// A statement gave the variable a value.
    fn mark_surely_set(&mut self, assign_target: &AssignTarget) {
        if let AssignTarget::VariableSlot(variable_slot) = assign_target {
            self.mark_slot_set(*variable_slot as u32);
        }
    }

    /// A function's argument: PHP reads a variable passed to a function
    /// when it passes it, so it is copied first if the arguments after it
    /// could change it.
    fn compile_argument(
        &mut self,
        argument_value: &ScriptExpression,
        later_value: &ScriptExpression,
    ) -> CompiledValue {
        let compiled_value = self.compile_value(argument_value);
        let is_variable = compiled_value.read_line > 0;
        let is_later_plain = matches!(
            later_value,
            ScriptExpression::ConstantValue(_) | ScriptExpression::VariableRead { .. }
        );
        if !is_variable || is_later_plain {
            return compiled_value;
        }
        let copy_slot = self.allocate_temporary();
        self.emit_instruction(
            CodeInstruction::CopyValue {
                target_slot: copy_slot,
                source_operand: compiled_value.value_operand,
            },
            create_place(0, [compiled_value.read_line, 0]),
        );
        CompiledValue {
            value_operand: ValueOperand::SlotValue(copy_slot),
            read_line: 0,
        }
    }
}

/// The value of an expression that is written in the script, or worked out
/// from what is, as PHP works it out when it reads the script; `None` for
/// any other, and for one that gives a warning.
pub fn fold_written_value(script_expression: &ScriptExpression) -> Option<ScriptConstant> {
    let test_value = |tested_value| {
        fold_written_value(tested_value)
            .as_ref()
            .and_then(test_constant)
    };
    match script_expression {
        ScriptExpression::ConstantValue(script_constant) => Some(script_constant.clone()),
        ScriptExpression::LogicValue {
            logic_operator,
            left_value,
            right_value,
        } => {
            // `||` is decided by a true left side, `&&` by a false one.
            let decided_when = *logic_operator == LogicOperator::LogicalOr;
            let left_result = test_value(left_value)?;
            Some(ScriptConstant::BooleanValue(
                if left_result == decided_when {
                    decided_when
                } else {
                    test_value(right_value)?
                },
            ))
        }
        ScriptExpression::ChooseValue {
            condition_value,
            chosen_value,
            other_value,
            ..
        } => {
            if test_value(condition_value)? {
                fold_written_value(chosen_value.as_deref().unwrap_or(condition_value))
            } else {
                fold_written_value(other_value)
            }
        }
        ScriptExpression::FallbackValue {
            checked_value,
            other_value,
        } => match fold_written_value(checked_value)? {
            ScriptConstant::NullValue => fold_written_value(other_value),
            checked_constant => Some(checked_constant),
        },
        _ => {
            let mut block_compiler = BlockCompiler::create_compiler(0);
            let compiled_value = block_compiler.compile_value(script_expression);
            if !block_compiler.instruction_items.is_empty() {
                return None;
            }
            block_compiler.find_constant(compiled_value.value_operand)
        }
    }
}

/// A value written in the script, as the rules of [`crate::value_rules`]
/// see it.
pub fn view_constant(script_constant: &ScriptConstant) -> ValueView<'_> {
    match script_constant {
        ScriptConstant::NullValue => ValueView::NullValue,
        ScriptConstant::BooleanValue(boolean_value) => ValueView::BooleanValue(*boolean_value),
        ScriptConstant::IntegerNumber(integer_value) => ValueView::IntegerNumber(*integer_value),
        ScriptConstant::FloatNumber(float_value) => ValueView::FloatNumber(*float_value),
        ScriptConstant::TextBytes(text_bytes) => ValueView::TextBytes(text_bytes),
        ScriptConstant::ArrayItems(array_value) => ValueView::ArrayItems(array_value.find_view()),
    }
}

/// A value written in the script, as an array keeps it; `None` past a
/// memory limit.
/// Adds an element whose key is written in the script, if it has one;
/// `None` when PHP gives a message for it.
fn add_constant_element(
    array_value: &mut ArrayValue,
    key_constant: Option<ScriptConstant>,
    element_item: ItemValue,
) -> Option<()> {
    let Some(key_constant) = key_constant else {
        return array_value.append_item(element_item).ok();
    };
    let notice_list = NoticeList::default();
    let array_key =
        find_array_key(view_constant(&key_constant), KeyUse::PlainKey, &notice_list).ok()?;
    if notice_list.has_notices() {
        return None;
    }
    let create_text = || match array_key {
        ArrayKey::TextKey(key_bytes) => crate::array_items::create_text_key(key_bytes),
        ArrayKey::WholeNumber(_) => None,
    };
    array_value
        .set_item(array_key, create_text, element_item)
        .ok()
}

/// The read of a type's name out of the constant list of them.
pub(crate) struct TypeNameRead {
    container_operand: ValueOperand,
    type_slot: u32,
}

impl TypeNameRead {
    pub(crate) fn create_instruction(&self, target_slot: u32) -> CodeInstruction {
        CodeInstruction::ReadOffset {
            target_slot,
            container_operand: self.container_operand,
            key_operand: ValueOperand::SlotValue(self.type_slot),
            read_kind: OffsetReadKind::PlainRead,
            is_compared: false,
        }
    }
}

/// The most variables of a function `get_defined_vars()` lists from an
/// array of their names made when the script is compiled.
const MOST_LISTED_NAMES: usize = 64;

/// The most elements of a literal made from a template: a longer one has
/// each of its values added in turn, with no second copy of it kept.
const MOST_TEMPLATE_ELEMENTS: usize = 256;

fn create_constant_item(script_constant: &ScriptConstant) -> Option<ItemValue> {
    Some(match script_constant {
        ScriptConstant::NullValue => ItemValue::NULL_VALUE,
        ScriptConstant::BooleanValue(boolean_value) => ItemValue::create_boolean(*boolean_value),
        ScriptConstant::IntegerNumber(integer_value) => {
            ItemValue::create_number(NumberValue::IntegerNumber(*integer_value))
        }
        ScriptConstant::FloatNumber(float_value) => {
            ItemValue::create_number(NumberValue::FloatNumber(*float_value))
        }
        ScriptConstant::TextBytes(text_bytes) => {
            ItemValue::create_filled(text_bytes.len(), |item_bytes| {
                item_bytes.copy_from_slice(text_bytes);
                text_bytes.len()
            })?
        }
        ScriptConstant::ArrayItems(array_value) => ItemValue::create_array(array_value.clone()),
    })
}

/// How many different constants a program has before they are found by a
/// map.
const MAPPED_CONSTANT_COUNT: usize = 48;

/// A number for a constant: two different ones may have the same, and then,
/// in a map, the second is a new item each time.
fn find_constant_key(script_constant: &ScriptConstant) -> u64 {
    match script_constant {
        ScriptConstant::NullValue => 1,
        ScriptConstant::BooleanValue(is_true) => 2 + u64::from(*is_true),
        ScriptConstant::IntegerNumber(integer_value) => *integer_value as u64,
        ScriptConstant::FloatNumber(float_value) => float_value.to_bits(),
        ScriptConstant::TextBytes(text_bytes) => find_text_key(text_bytes),
        ScriptConstant::ArrayItems(array_value) => {
            4 + array_value.find_view().count_elements() as u64
        }
    }
}

/// The same constant, -0.0 and 0.0 apart (they print differently).
fn is_same_constant(left_constant: &ScriptConstant, right_constant: &ScriptConstant) -> bool {
    match (left_constant, right_constant) {
        (ScriptConstant::FloatNumber(left_float), ScriptConstant::FloatNumber(right_float)) => {
            left_float.to_bits() == right_float.to_bits()
        }
        // Two arrays written with a NAN in them are not one array: `===`
        // tells them apart, as NAN is not equal to itself, where it finds
        // one array identical to itself.
        (ScriptConstant::ArrayItems(left_array), ScriptConstant::ArrayItems(right_array)) => {
            left_array == right_array && !has_unequal_float(left_array.find_view())
        }
        _ => left_constant == right_constant,
    }
}

/// Whether an array written in the script has a NAN in it, however deep.
fn has_unequal_float(array_view: crate::array_blocks::ArrayView<'_>) -> bool {
    let mut waiting_views = vec![array_view];
    while let Some(walked_view) = waiting_views.pop() {
        let mut next_place = 0;
        while let Some(place_index) = walked_view.find_next_place(next_place) {
            next_place = place_index + 1;
            match walked_view
                .find_place_value(place_index)
                .map(|item_value| item_value.view_value())
            {
                Some(ValueView::FloatNumber(float_value)) if float_value.is_nan() => return true,
                Some(ValueView::ArrayItems(inner_view)) => waiting_views.push(inner_view),
                _ => {}
            }
        }
    }
    false
}

/// Whether a side of `<left> . <right>` is an array written in the script.
fn has_written_array(script_expression: &ScriptExpression) -> bool {
    let ScriptExpression::JoinValues {
        left_value,
        right_value,
        ..
    } = script_expression
    else {
        return false;
    };
    [left_value, right_value].iter().any(|side_value| {
        matches!(***side_value, ScriptExpression::ArrayLiteral { .. }) && is_written_out(side_value)
    })
}

/// A value written in the script, or an operation on such values.
/// How many parts a chain of `.` has: `a . b . c` is `(a . b) . c`, 3.
fn count_join_parts(script_expression: &ScriptExpression) -> usize {
    match script_expression {
        ScriptExpression::JoinValues { left_value, .. } => count_join_parts(left_value) + 1,
        _ => 1,
    }
}

/// The parts of a chain of `.`, from the first.
fn list_join_parts<'expression>(
    script_expression: &'expression ScriptExpression,
    part_values: &mut Vec<&'expression ScriptExpression>,
) {
    match script_expression {
        ScriptExpression::JoinValues {
            left_value,
            right_value,
            ..
        } => {
            list_join_parts(left_value, part_values);
            part_values.push(right_value);
        }
        _ => part_values.push(script_expression),
    }
}

/// The line of an array's key that PHP refuses when it reads the script: a
/// key that is an array, in an array it makes there and then, as nothing
/// in it is worked out or gives a warning.
pub fn find_refused_key(element_items: &[ArrayElement]) -> Option<u32> {
    let find_array_line = |array_element: &ArrayElement| match &array_element.key_value {
        Some(ScriptExpression::ArrayLiteral { line_number, .. }) => Some(*line_number),
        _ => None,
    };
    let refused_index = element_items
        .iter()
        .position(|array_element| find_array_line(array_element).is_some())?;
    let is_made_first = element_items[..refused_index]
        .iter()
        .all(|array_element| array_element.key_value.iter().all(is_quiet_key))
        && element_items.iter().all(|array_element| {
            array_element.key_value.iter().all(is_written_out)
                && is_written_out(&array_element.element_value)
        });
    find_array_line(&element_items[refused_index]).filter(|_| is_made_first)
}

/// The type and the line of the first `...<value>` of what is no array, in
/// an array PHP makes when it reads the script: it refuses it there.
pub fn find_refused_spread(element_items: &[ArrayElement]) -> Option<(&'static str, u32)> {
    let refused_element = element_items.iter().find(|array_element| {
        array_element.is_spread
            && matches!(
                array_element.element_value,
                ScriptExpression::ConstantValue(_)
            )
    })?;
    let ScriptExpression::ConstantValue(script_constant) = &refused_element.element_value else {
        return None;
    };
    element_items
        .iter()
        .all(|array_element| {
            array_element.key_value.iter().all(is_written_out)
                && is_written_out(&array_element.element_value)
        })
        .then(|| {
            (
                find_given_name(view_constant(script_constant)),
                refused_element.line_number,
            )
        })
}

/// Whether PHP has an expression's value when it reads the script.
fn is_written_out(script_expression: &ScriptExpression) -> bool {
    match script_expression {
        ScriptExpression::ArrayLiteral { element_items, .. } => {
            element_items.iter().all(|array_element| {
                array_element
                    .key_value
                    .iter()
                    .all(|key_value| is_written_out(key_value) && is_quiet_key(key_value))
                    && is_written_out(&array_element.element_value)
            })
        }
        _ => is_constant_expression(script_expression),
    }
}

/// Whether a key written in the script gives no warning as one.
fn is_quiet_key(key_value: &ScriptExpression) -> bool {
    match key_value {
        ScriptExpression::ConstantValue(ScriptConstant::NullValue) => false,
        ScriptExpression::ConstantValue(ScriptConstant::FloatNumber(float_value)) => {
            is_integer_range(*float_value) && *float_value as i64 as f64 == *float_value
        }
        _ => true,
    }
}

fn is_constant_expression(script_expression: &ScriptExpression) -> bool {
    match script_expression {
        ScriptExpression::ConstantValue(_) => true,
        _ => find_pair_parts(script_expression).is_some_and(|(_, left_value, right_value, _)| {
            is_constant_expression(left_value) && is_constant_expression(right_value)
        }),
    }
}

/// The line of the last value a call gives by name, or else the call's:
/// where PHP looks for the parameters the call gave no value.
fn find_last_line(name_items: &[ArgumentName], call_line: u32) -> u32 {
    name_items
        .last()
        .map_or(call_line, |argument_name| argument_name.line_number)
}

/// The last line an expression reads or works on (0 for a value written
/// in the script): where a condition that fails is named.
fn find_expression_line(script_expression: &ScriptExpression) -> u32 {
    match script_expression {
        ScriptExpression::ConstantValue(_) | ScriptExpression::PlacePath { .. } => 0,
        ScriptExpression::IncludeFile { line_number, .. } => *line_number,
        ScriptExpression::NamedCall(named_call) => {
            find_expression_line(&named_call.call_expression)
        }
        ScriptExpression::SpreadCall(spread_call) => {
            find_expression_line(&spread_call.call_expression)
        }
        ScriptExpression::SharedCall(shared_call) => {
            find_expression_line(&shared_call.call_expression)
        }
        ScriptExpression::AssignShared(assign_shared) => assign_shared.line_number,
        ScriptExpression::VariableRead { line_number, .. }
        | ScriptExpression::VariableByName { line_number, .. }
        | ScriptExpression::CallByName { line_number, .. }
        | ScriptExpression::CheckFunction { line_number, .. }
        | ScriptExpression::CountArguments { line_number }
        | ScriptExpression::ListArguments { line_number }
        | ScriptExpression::ListGlobals { line_number }
        | ScriptExpression::UseScope { line_number, .. }
        | ScriptExpression::CompactNames { line_number, .. }
        | ScriptExpression::SpreadValue { line_number, .. }
        | ScriptExpression::TakeApart { line_number, .. }
        | ScriptExpression::ReadConstant { line_number, .. }
        | ScriptExpression::ReadArgument { line_number, .. }
        | ScriptExpression::StepVariable { line_number, .. }
        | ScriptExpression::CombineAssign { line_number, .. }
        | ScriptExpression::FillAssign { line_number, .. }
        | ScriptExpression::RandomNumber { line_number, .. }
        | ScriptExpression::EvalCode { line_number, .. }
        | ScriptExpression::IncludePath { line_number, .. }
        | ScriptExpression::ReadOffset { line_number, .. }
        | ScriptExpression::ArrayLiteral { line_number, .. }
        | ScriptExpression::PrintValue { line_number, .. }
        | ScriptExpression::MatchValue { line_number, .. }
        | ScriptExpression::CallFunction { line_number, .. } => *line_number,
        ScriptExpression::AssignOffset { assign_target, .. } => match assign_target {
            AssignTarget::TextOffset { line_number, .. }
            | AssignTarget::NamedVariable { line_number, .. } => *line_number,
            AssignTarget::VariableSlot(_)
            | AssignTarget::ElementList { .. }
            | AssignTarget::SharedTarget(_) => 0,
        },
        ScriptExpression::JoinParts { part_items } => part_items
            .last()
            .map_or(0, |template_part| template_part.line_number),
        ScriptExpression::AssignVariable { assigned_value, .. }
        | ScriptExpression::AssignByName { assigned_value, .. } => {
            find_expression_line(assigned_value)
        }
        ScriptExpression::NotValue(inner_value)
        | ScriptExpression::SilencedValue(inner_value)
        | ScriptExpression::CheckEmpty(inner_value) => find_expression_line(inner_value),
        ScriptExpression::GlobalName { name_value, .. } => find_expression_line(name_value),
        ScriptExpression::SharedName { .. }
        | ScriptExpression::LinkedName { .. }
        | ScriptExpression::ShareVariable { .. }
        | ScriptExpression::WalkVariable { .. }
        | ScriptExpression::ShareElement { .. } => 0,
        ScriptExpression::ShareFound(found_argument) => found_argument.line_number,
        ScriptExpression::AssignReference { line_number, .. }
        | ScriptExpression::ShareResult { line_number, .. } => *line_number,
        ScriptExpression::CastValue { line_number, .. } => *line_number,
        ScriptExpression::CheckPresent { checked_items } => checked_items
            .iter()
            .map(find_expression_line)
            .max()
            .unwrap_or(0),
        ScriptExpression::ChooseValue {
            condition_value,
            chosen_value,
            other_value,
            ..
        } => find_expression_line(condition_value)
            .max(chosen_value.as_deref().map_or(0, find_expression_line))
            .max(find_expression_line(other_value)),
        ScriptExpression::FallbackValue {
            checked_value,
            other_value,
        } => find_expression_line(checked_value).max(find_expression_line(other_value)),
        ScriptExpression::LogicValue {
            left_value,
            right_value,
            ..
        } => find_expression_line(left_value).max(find_expression_line(right_value)),
        _ => find_pair_parts(script_expression).map_or(
            0,
            |(_, left_value, right_value, line_number)| {
                line_number
                    .max(find_expression_line(left_value))
                    .max(find_expression_line(right_value))
            },
        ),
    }
}

impl From<CombineOperator> for PathAction {
    fn from(combine_operator: CombineOperator) -> PathAction {
        match combine_operator {
            CombineOperator::JoinText => PathAction::JoinText,
            CombineOperator::ComputeNumber(arithmetic_operator) => {
                PathAction::ComputeNumber(arithmetic_operator)
            }
        }
    }
}

/// What says which values a call with `...` gives by reference, as a
/// [`SpreadCall`](crate::script_program::SpreadCall) has it.
struct SpreadSources {
    sharing_items: Vec<(usize, Vec<u8>)>,
    is_found: bool,
    asked_way: Option<u8>,
}

/// PHP's notice for what a call gives where a variable should be.
const PASSED_NOTICE: &str = "Only variables should be passed by reference";

/// An operation on two values.
#[derive(Debug, Clone, Copy)]
enum PairOperation {
    ComputeArithmetic(ArithmeticOperator),
    /// One of a `const` or a default value, whose sides are never turned.
    ComputeConstant(ArithmeticOperator),
    JoinText,
    CompareBoth(ComparisonOperator),
}

/// An operation on two values: what it is, its two sides and its line.
fn find_pair_parts(
    script_expression: &ScriptExpression,
) -> Option<(PairOperation, &ScriptExpression, &ScriptExpression, u32)> {
    match script_expression {
        ScriptExpression::ArithmeticValue {
            arithmetic_operator,
            left_value,
            right_value,
            line_number,
            keeps_sides,
        } => Some((
            if *keeps_sides {
                PairOperation::ComputeConstant(*arithmetic_operator)
            } else {
                PairOperation::ComputeArithmetic(*arithmetic_operator)
            },
            left_value,
            right_value,
            *line_number,
        )),
        ScriptExpression::JoinValues {
            left_value,
            right_value,
            line_number,
        } => Some((
            PairOperation::JoinText,
            left_value,
            right_value,
            *line_number,
        )),
        ScriptExpression::CompareValues {
            comparison_operator,
            left_value,
            right_value,
            line_number,
        } => Some((
            PairOperation::CompareBoth(*comparison_operator),
            left_value,
            right_value,
            *line_number,
        )),
        _ => None,
    }
}

/// The place of an operation on two values: it reads the variables
/// among them where it is itself, as PHP's does.
fn create_pair_place(
    line_number: u32,
    left_compiled: CompiledValue,
    right_compiled: CompiledValue,
) -> InstructionPlace {
    create_place(
        line_number,
        [left_compiled, right_compiled].map(|compiled_value| match compiled_value.read_line {
            0 => 0,
            _ => line_number,
        }),
    )
}

fn create_place(instruction_line: u32, operand_lines: [u32; 2]) -> InstructionPlace {
    InstructionPlace {
        instruction_line,
        operand_lines,
        inline_site: 0,
    }
}

/// Whether nothing but a variable or what is written in the script is read
/// for a value, so that it can be read after others are worked out.
fn is_late_read(element_value: &ScriptExpression) -> bool {
    matches!(
        element_value,
        ScriptExpression::VariableRead { .. } | ScriptExpression::ConstantValue(_)
    )
}

/// An array written in the script with the values that are not written in
/// it worked out ([`ScriptCompiler::compile_nested`]).
#[cfg(not(nphp_runtime))]
struct FilledArray {
    array_template: ScriptConstant,
    /// The place of each value, and its line.
    place_values: Vec<(u32, u32, PlaceValue)>,
}

#[cfg(not(nphp_runtime))]
enum PlaceValue {
    WorkedValue(CompiledValue),
    InnerArray(FilledArray),
}

/// What follows the copy of an array written in the script when a
/// variable keeps the array and each value that is worked out comes from
/// a slot ([`find_array_refill`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArrayRefill {
    /// The variable the array is moved to.
    pub kept_slot: u32,
    /// How many [`CodeInstruction::SetPlace`] follow the copy.
    pub fill_count: usize,
    /// The places they write, a bit each.
    pub filled_places: u64,
}

/// The most places [`ArrayRefill::filled_places`] has a bit for.
pub const MOST_REFILLED_PLACES: u32 = 64;

/// The variable the array made in `target_slot` goes to, and how many of
/// the instructions, from the one after [`CodeInstruction::StartArray`],
/// add its elements before; `None` when one does anything else or reads
/// that variable.
pub fn find_remade_array(
    instruction_items: &[CodeInstruction],
    target_slot: u32,
) -> Option<(u32, usize)> {
    let mut add_count = 0;
    let kept_slot = loop {
        match *instruction_items.get(add_count)? {
            CodeInstruction::AddElement {
                target_slot: element_target,
                ..
            } if element_target == target_slot => add_count += 1,
            CodeInstruction::MoveValue {
                target_slot: kept_slot,
                source_slot,
            } if source_slot == target_slot => break kept_slot,
            _ => return None,
        }
    };
    let kept_operand = ValueOperand::SlotValue(kept_slot);
    let reads_kept = instruction_items[..add_count].iter().any(|add_step| {
        matches!(*add_step, CodeInstruction::AddElement { source_operand, key_operand, .. }
            if source_operand == kept_operand || key_operand == Some(kept_operand))
    });
    (!reads_kept).then_some((kept_slot, add_count))
}

/// The [`ArrayRefill`] of the instructions after the copy at `copy_index`:
/// each a value of a slot in a place of the copy, up to the one that
/// moves the array to a variable none of them reads. A compiled program
/// then writes the values over the array the variable holds, when that
/// is the array an earlier turn made of the same one and nothing else
/// uses it. `None` for any other instructions.
pub fn find_array_refill(
    instruction_items: &[CodeInstruction],
    copy_index: usize,
) -> Option<ArrayRefill> {
    let CodeInstruction::CopyValue {
        target_slot: written_slot,
        source_operand: ValueOperand::ConstantItem(_),
    } = *instruction_items.get(copy_index)?
    else {
        return None;
    };
    let first_index = copy_index + 1;
    let mut filled_places = 0u64;
    let mut move_index = first_index;
    let kept_slot = loop {
        match *instruction_items.get(move_index)? {
            CodeInstruction::SetPlace {
                target_slot,
                source_operand: ValueOperand::SlotValue(source_slot),
                place_index,
                ..
            } if target_slot == written_slot
                && source_slot != written_slot
                && place_index < MOST_REFILLED_PLACES =>
            {
                filled_places |= 1 << place_index;
            }
            CodeInstruction::MoveValue {
                target_slot,
                source_slot,
            } if source_slot == written_slot && target_slot != written_slot => break target_slot,
            _ => return None,
        }
        move_index += 1;
    };
    // A value of the variable itself would be read from the array that
    // is being written.
    let reads_kept = instruction_items[first_index..move_index]
        .iter()
        .any(|fill_instruction| {
            matches!(
                fill_instruction,
                CodeInstruction::SetPlace {
                    source_operand: ValueOperand::SlotValue(source_slot),
                    ..
                } if *source_slot == kept_slot
            )
        });
    (move_index > first_index && !reads_kept).then_some(ArrayRefill {
        kept_slot,
        fill_count: move_index - first_index,
        filled_places,
    })
}

/// Whether a call of one of nphp's own functions is a
/// [`CodeInstruction::CallArray`]: it is one on arrays, or one that prints
/// or formats, and takes as many values.
pub fn takes_placed_count(function_number: i64, argument_count: u32) -> bool {
    takes_count(function_number, argument_count)
        || (argument_count as usize <= SHORT_ARGUMENT_COUNT
            && takes_text_count(function_number, argument_count))
}

/// The types of what a function of `text_parts.rs` gives.
fn find_part_types(function_number: i64) -> TypeSet {
    match function_number {
        TEXT_LENGTH_FUNCTION
        | COUNT_FOUND_FUNCTION..=COMPARE_TEXTS_FUNCTION
        | COUNT_START_IN_FUNCTION
        | COUNT_START_OUT_FUNCTION
        | READ_BYTE_FUNCTION => TypeSet::INTEGER_TYPE,
        CUT_TEXT_FUNCTION | CREATE_BYTE_FUNCTION => TypeSet::TEXT_TYPE,
        HOLDS_TEXT_FUNCTION | STARTS_TEXT_FUNCTION | ENDS_TEXT_FUNCTION => TypeSet::BOOLEAN_TYPE,
        FIND_TEXT_FUNCTION
        | FIND_ANY_CASE_FUNCTION
        | FIND_LAST_FUNCTION
        | FIND_LAST_ANY_CASE_FUNCTION => TypeSet::FALSE_TYPE.join_types(TypeSet::INTEGER_TYPE),
        CUT_FOUND_FUNCTION
        | CUT_FOUND_ALIAS_FUNCTION
        | CUT_ANY_CASE_FUNCTION
        | CUT_LAST_FUNCTION
        | CUT_AT_ANY_FUNCTION
        | READ_TOKEN_FUNCTION => TypeSet::FALSE_TYPE.join_types(TypeSet::TEXT_TYPE),
        REPLACE_PART_FUNCTION | COUNT_BYTES_FUNCTION => {
            TypeSet::ARRAY_TYPE.join_types(TypeSet::TEXT_TYPE)
        }
        COUNT_WORDS_FUNCTION => TypeSet::ARRAY_TYPE.join_types(TypeSet::INTEGER_TYPE),
        REPLACE_TEXTS_FUNCTION | REPLACE_ANY_CASE_FUNCTION => {
            TypeSet::ARRAY_TYPE.join_types(TypeSet::TEXT_TYPE)
        }
        COUNT_ALIKE_FUNCTION | MEASURE_DISTANCE_FUNCTION => TypeSet::INTEGER_TYPE,
        SPLIT_TEXT_FUNCTION
        | LIST_PIECES_FUNCTION
        | READ_FIELDS_FUNCTION
        | COUNT_REPLACED_FUNCTION
        | COUNT_REPLACED_ANY_CASE_FUNCTION
        | MEASURE_ALIKE_FUNCTION => TypeSet::ARRAY_TYPE,
        _ if is_change_function(function_number) => TypeSet::TEXT_TYPE,
        _ => TypeSet::INTEGER_TYPE.join_types(TypeSet::BOOLEAN_TYPE),
    }
}

/// The types of what a function of a [`CodeInstruction::CallArray`] gives.
pub fn find_array_types(function_number: i64) -> TypeSet {
    match function_number {
        DUMP_VALUE_FUNCTION => TypeSet::NULL_TYPE,
        PRINT_VALUE_FUNCTION => TypeSet::BOOLEAN_TYPE.join_types(TypeSet::TEXT_TYPE),
        EXPORT_VALUE_FUNCTION => TypeSet::NULL_TYPE.join_types(TypeSet::TEXT_TYPE),
        PRINT_FORMAT_FUNCTION | PRINT_LIST_FUNCTION => TypeSet::INTEGER_TYPE,
        FORMAT_TEXT_FUNCTION | FORMAT_LIST_FUNCTION | FORMAT_NUMBER_FUNCTION => TypeSet::TEXT_TYPE,
        SCAN_TEXT_FUNCTION => {
            TypeSet::ARRAY_TYPE.join_types(TypeSet::NULL_TYPE.join_types(TypeSet::INTEGER_TYPE))
        }
        _ if is_part_function(function_number) => {
            find_part_types(find_part_number(function_number))
        }
        SEARCH_FUNCTION => {
            TypeSet::FALSE_TYPE.join_types(TypeSet::INTEGER_TYPE.join_types(TypeSet::TEXT_TYPE))
        }
        FIRST_KEY_FUNCTION | LAST_KEY_FUNCTION => {
            TypeSet::NULL_TYPE.join_types(TypeSet::INTEGER_TYPE.join_types(TypeSet::TEXT_TYPE))
        }
        FIRST_VALUE_FUNCTION | LAST_VALUE_FUNCTION => TypeSet::MIXED_TYPE,
        SUM_FUNCTION | PRODUCT_FUNCTION => TypeSet::NUMBER_TYPE,
        PICK_KEYS_FUNCTION => {
            TypeSet::ARRAY_TYPE.join_types(TypeSet::INTEGER_TYPE.join_types(TypeSet::TEXT_TYPE))
        }
        IN_ARRAY_FUNCTION
        | HAS_KEY_FUNCTION
        | KEY_EXISTS_FUNCTION
        | NAMED_KEY_FUNCTION
        | UNSET_KEY_FUNCTION
        | NAMED_SEARCH_FUNCTION
        | UNSET_SEARCH_FUNCTION
        | IS_LIST_FUNCTION => TypeSet::BOOLEAN_TYPE,
        #[cfg(not(nphp_runtime))]
        _ if is_array_look(function_number) => find_look_types(function_number),
        _ => TypeSet::ARRAY_TYPE,
    }
}

/// Whether a string is a key that a table keeps in itself, and no whole
/// number: at most 7 bytes, the first of them a letter or another byte past
/// the digits.
#[cfg(not(nphp_runtime))]
fn is_quick_key(key_bytes: &[u8]) -> bool {
    key_bytes.len() <= 7
        && key_bytes
            .first()
            .is_some_and(|&first_byte| first_byte > b'9')
}

/// Whether an expression is the call of a look (`array_looks.rs`).
#[cfg(not(nphp_runtime))]
fn is_look_call(script_expression: &ScriptExpression) -> bool {
    matches!(
        script_expression,
        ScriptExpression::CallByName { name_value, .. }
            if matches!(
                **name_value,
                ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(look_number))
                    if is_array_look(look_number)
            )
    )
}

/// [`find_array_types`] of one of the looks (`array_looks.rs`).
#[cfg(not(nphp_runtime))]
fn find_look_types(function_number: i64) -> TypeSet {
    let given_types = match function_number {
        COUNT_RESULT_LOOK | COUNT_RANGE_LOOK | SUM_COUNTS_LOOK => return TypeSet::INTEGER_TYPE,
        READ_VALUES_LOOK | READ_COLUMN_LOOK | READ_ROWS_LOOK => return TypeSet::MIXED_TYPE,
        READ_KEYS_LOOK | READ_RANGE_LOOK => TypeSet::INTEGER_TYPE.join_types(TypeSet::TEXT_TYPE),
        READ_FLOATS_LOOK => TypeSet::NUMBER_TYPE,
        JOINED_KEY_LOOK => TypeSet::BOOLEAN_TYPE,
        KEEP_ARRAY_LOOK => TypeSet::ARRAY_TYPE,
        _ => TypeSet::INTEGER_TYPE,
    };
    TypeSet::NULL_TYPE.join_types(given_types)
}

/// An instruction's operands, in order.
pub fn list_operands(
    code_instruction: CodeInstruction,
) -> [Option<ValueOperand>; JOINED_PART_COUNT] {
    let (first_operand, second_operand) = match code_instruction {
        CodeInstruction::JoinParts { part_items, .. } => {
            return part_items.map(PartOperand::find_operand);
        }
        CodeInstruction::CallExtension { argument_items, .. }
        | CodeInstruction::CallArray { argument_items, .. } => {
            let mut operand_items = [None; JOINED_PART_COUNT];
            for (operand_item, argument_operand) in operand_items.iter_mut().zip(argument_items) {
                *operand_item = argument_operand.find_operand();
            }
            return operand_items;
        }
        CodeInstruction::ArithmeticValue {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::JoinValues {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::CompareValues {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::JumpIfCompare {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::JumpIfLess {
            left_operand,
            right_operand,
            ..
        } => (Some(left_operand), Some(right_operand)),
        CodeInstruction::RandomInto {
            minimum_operand,
            maximum_operand,
            ..
        } => (Some(minimum_operand), Some(maximum_operand)),
        // A container with no value is no warning when it is read quietly.
        CodeInstruction::ReadOffset {
            container_operand,
            key_operand,
            read_kind,
            ..
        } => (
            (!read_kind.is_quiet()).then_some(container_operand),
            Some(key_operand),
        ),
        CodeInstruction::ReadPath {
            container_operand,
            read_kind,
            ..
        } => ((!read_kind.is_quiet()).then_some(container_operand), None),
        CodeInstruction::PathKey { key_operand } => (key_operand, None),
        CodeInstruction::ChangePath { stored_operand, .. } => (
            (stored_operand != StoredOperand::NO_VALUE).then(|| stored_operand.find_operand()),
            None,
        ),
        CodeInstruction::AddElement {
            source_operand,
            key_operand,
            ..
        } => (Some(source_operand), key_operand),
        CodeInstruction::MoveValue { source_slot, .. } => {
            (Some(ValueOperand::SlotValue(source_slot)), None)
        }
        CodeInstruction::CountItems { source_operand, .. }
        | CodeInstruction::StartWalk { source_operand, .. }
        | CodeInstruction::UsePointer { source_operand, .. }
        | CodeInstruction::SpreadArray { source_operand, .. }
        | CodeInstruction::SetPlace { source_operand, .. } => (Some(source_operand), None),
        CodeInstruction::WriteOffset {
            key_operand,
            stored_operand,
            ..
        } => (Some(key_operand), Some(stored_operand.find_operand())),
        CodeInstruction::CopyValue { source_operand, .. }
        | CodeInstruction::CheckType { source_operand, .. }
        | CodeInstruction::CastValue { source_operand, .. }
        | CodeInstruction::WriteGlobal { source_operand, .. }
        | CodeInstruction::WriteShared { source_operand, .. }
        | CodeInstruction::NotValue { source_operand, .. } => (Some(source_operand), None),
        CodeInstruction::JumpIfValue {
            condition_operand, ..
        } => (Some(condition_operand), None),
        CodeInstruction::EchoValue { echo_operand } => (Some(echo_operand), None),
        CodeInstruction::StopUnmatched { subject_operand } => (Some(subject_operand), None),
        CodeInstruction::PassArgument {
            argument_operand, ..
        } => (Some(argument_operand), None),
        CodeInstruction::FillParameter {
            default_operand, ..
        } => (Some(default_operand), None),
        CodeInstruction::ReturnValue { return_operand }
        | CodeInstruction::ReturnFromFile { return_operand } => (Some(return_operand), None),
        CodeInstruction::EvalCode { code_operand, .. } => (Some(code_operand), None),
        CodeInstruction::IncludePath { path_operand, .. } => (Some(path_operand), None),
        CodeInstruction::ReadConstant { name_operand, .. } => (Some(name_operand), None),
        CodeInstruction::ReadByName { name_operand, .. }
        | CodeInstruction::LinkByName { name_operand, .. }
        | CodeInstruction::UnsetByName { name_operand, .. } => (Some(name_operand), None),
        CodeInstruction::WriteByName {
            name_operand,
            source_operand,
            ..
        } => (Some(name_operand), Some(source_operand)),
        CodeInstruction::FindFunction { name_operand, .. } => (Some(name_operand), None),
        CodeInstruction::CheckFunction {
            checked_operand, ..
        } => (Some(checked_operand), None),
        CodeInstruction::ReadArgument {
            position_operand, ..
        } => (Some(position_operand), None),
        _ => (None, None),
    };
    let mut operand_items = [None; JOINED_PART_COUNT];
    operand_items[0] = first_operand;
    operand_items[1] = second_operand;
    operand_items
}

/// An instruction with the operand `operand_index` (as
/// [`list_operands`] lists them), a variable with no value, replaced.
pub fn replace_operand(
    code_instruction: CodeInstruction,
    operand_index: usize,
    new_operand: ValueOperand,
) -> CodeInstruction {
    let mut code_instruction = code_instruction;
    if let (
        CodeInstruction::WriteOffset { stored_operand, .. },
        1,
        ValueOperand::ConstantItem(constant_index),
    ) = (&mut code_instruction, operand_index, new_operand)
    {
        *stored_operand = StoredOperand::ConstantItem(constant_index);
        return code_instruction;
    }
    if let CodeInstruction::JoinParts { part_items, .. } = &mut code_instruction {
        if let Some(new_part) = PartOperand::create_part(new_operand) {
            part_items[operand_index] = new_part;
        }
        return code_instruction;
    }
    if let CodeInstruction::CallArray { function_place, .. } = &mut code_instruction {
        let unset_function = match (
            FIRST_ARRAY_FUNCTION - i64::from(*function_place),
            operand_index,
        ) {
            (NAMED_SEARCH_FUNCTION, _) => UNSET_SEARCH_FUNCTION,
            (NAMED_KEY_FUNCTION, 0) => UNSET_KEY_FUNCTION,
            (function_number, _) => find_unset_part(function_number),
        };
        *function_place = (FIRST_ARRAY_FUNCTION - unset_function) as u8;
    }
    if let CodeInstruction::CallExtension { argument_items, .. }
    | CodeInstruction::CallArray { argument_items, .. } = &mut code_instruction
    {
        if let Some(new_part) = PartOperand::create_part(new_operand) {
            argument_items[operand_index] = new_part;
        }
        return code_instruction;
    }
    let operand_place: Option<&mut ValueOperand> = match (&mut code_instruction, operand_index) {
        (
            CodeInstruction::ArithmeticValue { left_operand, .. }
            | CodeInstruction::JoinValues { left_operand, .. }
            | CodeInstruction::CompareValues { left_operand, .. }
            | CodeInstruction::JumpIfCompare { left_operand, .. }
            | CodeInstruction::JumpIfLess { left_operand, .. },
            0,
        ) => Some(left_operand),
        (
            CodeInstruction::ArithmeticValue { right_operand, .. }
            | CodeInstruction::JoinValues { right_operand, .. }
            | CodeInstruction::CompareValues { right_operand, .. }
            | CodeInstruction::JumpIfCompare { right_operand, .. }
            | CodeInstruction::JumpIfLess { right_operand, .. },
            1,
        ) => Some(right_operand),
        (
            CodeInstruction::RandomInto {
                minimum_operand, ..
            },
            0,
        ) => Some(minimum_operand),
        (
            CodeInstruction::RandomInto {
                maximum_operand, ..
            },
            1,
        ) => Some(maximum_operand),
        (
            CodeInstruction::ReadOffset {
                container_operand, ..
            }
            | CodeInstruction::ReadPath {
                container_operand, ..
            },
            0,
        ) => Some(container_operand),
        (CodeInstruction::ReadOffset { key_operand, .. }, 1)
        | (CodeInstruction::WriteOffset { key_operand, .. }, 0)
        | (
            CodeInstruction::AddElement {
                key_operand: Some(key_operand),
                ..
            },
            1,
        ) => Some(key_operand),
        (
            CodeInstruction::AddElement { source_operand, .. }
            | CodeInstruction::SetPlace { source_operand, .. }
            | CodeInstruction::SpreadArray { source_operand, .. }
            | CodeInstruction::StartWalk { source_operand, .. }
            | CodeInstruction::UsePointer { source_operand, .. }
            | CodeInstruction::CountItems { source_operand, .. },
            0,
        ) => Some(source_operand),
        (
            CodeInstruction::CopyValue { source_operand, .. }
            | CodeInstruction::CheckType { source_operand, .. }
            | CodeInstruction::CastValue { source_operand, .. }
            | CodeInstruction::WriteGlobal { source_operand, .. }
            | CodeInstruction::WriteShared { source_operand, .. }
            | CodeInstruction::NotValue { source_operand, .. },
            0,
        ) => Some(source_operand),
        (
            CodeInstruction::JumpIfValue {
                condition_operand, ..
            },
            0,
        ) => Some(condition_operand),
        (CodeInstruction::EchoValue { echo_operand }, 0) => Some(echo_operand),
        (CodeInstruction::StopUnmatched { subject_operand }, 0) => Some(subject_operand),
        (
            CodeInstruction::PassArgument {
                argument_operand, ..
            },
            0,
        ) => Some(argument_operand),
        (
            CodeInstruction::FillParameter {
                default_operand, ..
            },
            0,
        ) => Some(default_operand),
        (
            CodeInstruction::ReturnValue { return_operand }
            | CodeInstruction::ReturnFromFile { return_operand },
            0,
        ) => Some(return_operand),
        (CodeInstruction::EvalCode { code_operand, .. }, 0) => Some(code_operand),
        (CodeInstruction::IncludePath { path_operand, .. }, 0) => Some(path_operand),
        (CodeInstruction::ReadConstant { name_operand, .. }, 0) => Some(name_operand),
        (
            CodeInstruction::ReadByName { name_operand, .. }
            | CodeInstruction::LinkByName { name_operand, .. }
            | CodeInstruction::UnsetByName { name_operand, .. },
            0,
        ) => Some(name_operand),
        (CodeInstruction::WriteByName { name_operand, .. }, 0) => Some(name_operand),
        (CodeInstruction::WriteByName { source_operand, .. }, 1) => Some(source_operand),
        (CodeInstruction::FindFunction { name_operand, .. }, 0) => Some(name_operand),
        (
            CodeInstruction::CheckFunction {
                checked_operand, ..
            },
            0,
        ) => Some(checked_operand),
        (
            CodeInstruction::ReadArgument {
                position_operand, ..
            },
            0,
        ) => Some(position_operand),
        _ => None,
    };
    if let Some(operand_place) = operand_place {
        *operand_place = new_operand;
    }
    code_instruction
}

/// `(int)` of a string made just before from a whole number, into a
/// temporary slot nothing else reads ([`find_once_read_texts`]): the
/// number itself when the slot holds a whole number, with no string made.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WholeCast {
    pub target_slot: u32,
    pub whole_slot: u32,
}

/// A copy of an array that the two instructions after it change at one
/// key and move to another variable, as where a function that gives back
/// its changed parameter is called: `$own = $source; $own[key] = $stored;
/// $kept = <$own, moved>`. The copy can then be written over the array
/// `$kept` holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChangedCopy {
    /// The slot the copy is made in and moved from.
    pub own_slot: u32,
    pub kept_slot: u32,
    pub source_slot: u32,
    /// A slot, or a whole number written in the script.
    pub key_operand: ValueOperand,
    pub stored_slot: u32,
}

/// The [`ChangedCopy`] that starts at `copy_index`, when `$kept` is none
/// of the slots the three instructions read.
pub fn find_changed_copy(
    instruction_items: &[CodeInstruction],
    copy_index: usize,
) -> Option<ChangedCopy> {
    let (
        &CodeInstruction::CopyValue {
            target_slot: own_slot,
            source_operand: ValueOperand::SlotValue(source_slot),
        },
        &CodeInstruction::WriteOffset {
            result_slot: NO_RESULT_SLOT,
            container_slot,
            key_operand,
            stored_operand: StoredOperand::SlotValue(stored_slot),
            is_moved: false,
        },
        &CodeInstruction::MoveValue {
            target_slot: kept_slot,
            source_slot: moved_slot,
        },
    ) = (
        instruction_items.get(copy_index)?,
        instruction_items.get(copy_index + 1)?,
        instruction_items.get(copy_index + 2)?,
    )
    else {
        return None;
    };
    let key_slot = match key_operand {
        ValueOperand::SlotValue(key_slot) => Some(key_slot),
        ValueOperand::ConstantValue(_) => None,
        ValueOperand::ConstantItem(_) => return None,
    };
    let read_slots = [Some(source_slot), key_slot, Some(stored_slot)];
    let is_apart = container_slot == own_slot
        && moved_slot == own_slot
        && kept_slot != own_slot
        && !read_slots.contains(&Some(kept_slot))
        && !read_slots.contains(&Some(own_slot));
    is_apart.then_some(ChangedCopy {
        own_slot,
        kept_slot,
        source_slot,
        key_operand,
        stored_slot,
    })
}

/// The [`WholeCast`] at `text_index`: `(int) (string) $slot`, or `(int)`
/// of `$slot` joined with strings written in the script, the first of
/// which can't go on a number (`(int) ($slot . ' pieces')`).
pub fn find_whole_cast(
    instruction_items: &[CodeInstruction],
    constant_items: &[ScriptConstant],
    text_index: usize,
) -> Option<WholeCast> {
    // Whether the constant is a string that leaves a number before it as
    // it is: a digit, `.`, `e` or `E` would make another number of it.
    let ends_number =
        |constant_index: usize, may_be_empty: bool| match constant_items.get(constant_index) {
            Some(ScriptConstant::TextBytes(text_bytes)) => match text_bytes.first() {
                Some(&first_byte) => {
                    !first_byte.is_ascii_digit() && !matches!(first_byte, b'.' | b'e' | b'E')
                }
                None => may_be_empty,
            },
            _ => false,
        };
    let (text_slot, whole_slot) = match *instruction_items.get(text_index)? {
        CodeInstruction::CastValue {
            cast_kind: CastKind::TextBytes,
            target_slot,
            source_operand: ValueOperand::SlotValue(whole_slot),
        } => (target_slot, whole_slot),
        CodeInstruction::JoinValues {
            target_slot,
            left_operand: ValueOperand::SlotValue(whole_slot),
            right_operand: ValueOperand::ConstantItem(constant_index),
        } if ends_number(constant_index as usize, true) => (target_slot, whole_slot),
        CodeInstruction::JoinParts {
            target_slot,
            part_items,
        } => {
            let whole_slot = part_items[0].find_slot()?;
            // The string right after the number is not empty: the one
            // after an empty one could go on the number.
            let is_ended = part_items[1].find_operand().is_some_and(|part_operand| {
                matches!(part_operand, ValueOperand::ConstantItem(constant_index)
                    if ends_number(constant_index as usize, false))
            });
            let has_other_texts = part_items[2..].iter().all(|part_operand| {
                *part_operand == PartOperand::NO_PART
                    || matches!(
                        part_operand.find_operand(),
                        Some(ValueOperand::ConstantItem(constant_index))
                            if matches!(
                                constant_items.get(constant_index as usize),
                                Some(ScriptConstant::TextBytes(_))
                            )
                    )
            });
            if !is_ended || !has_other_texts {
                return None;
            }
            (target_slot, whole_slot)
        }
        _ => return None,
    };
    let CodeInstruction::CastValue {
        cast_kind: CastKind::IntegerNumber,
        target_slot,
        source_operand: ValueOperand::SlotValue(source_slot),
    } = *instruction_items.get(text_index + 1)?
    else {
        return None;
    };
    (source_slot == text_slot && whole_slot != text_slot).then_some(WholeCast {
        target_slot,
        whole_slot,
    })
}

/// Whether `implode` of a written list of `value_count` values is one join
/// ([`CodeInstruction::JoinParts`]) with `glue_bytes` between them.
pub fn is_joined_count(value_count: usize, glue_bytes: &[u8]) -> bool {
    let glue_count = if glue_bytes.is_empty() {
        0
    } else {
        value_count.saturating_sub(1)
    };
    value_count >= 2 && value_count.saturating_add(glue_count) <= JOINED_PART_COUNT
}

/// The joins, casts to a string, tests of a type and reads of an element
/// into a temporary slot (from
/// `temporary_start`) whose value one instruction reads, by index: one
/// pass from the end, which counts the reads of each slot up to the
/// instruction that writes it next. An instruction whose writes aren't
/// known counts as writing none, which counts more reads, never fewer. A
/// value passed to a call whose body is copied is read by the stack trace
/// too ([`list_shown_slots`]).
pub fn find_once_read_texts(
    code_block: &CodeBlock,
    inline_site_items: &[InlineSite],
    temporary_start: u32,
) -> Vec<bool> {
    let instruction_items = &code_block.instruction_items;
    let mut once_read_items = vec![false; instruction_items.len()];
    // By slot, as long as the highest slot read so far.
    let mut read_counts: Vec<u32> = Vec::new();
    for (instruction_index, &code_instruction) in instruction_items.iter().enumerate().rev() {
        if let Some(written_slot) = find_written_slot(code_instruction) {
            let read_count = read_counts
                .get_mut(written_slot as usize)
                .map_or(0, core::mem::take);
            once_read_items[instruction_index] = written_slot >= temporary_start
                && read_count == 1
                && (matches!(
                    code_instruction,
                    CodeInstruction::JoinParts { .. }
                        | CodeInstruction::JoinValues { .. }
                        | CodeInstruction::ReadOffset { .. }
                        | CodeInstruction::CastValue {
                            cast_kind: CastKind::TextBytes,
                            ..
                        }
                ) || matches!(code_instruction, CodeInstruction::CastValue { cast_kind, .. }
                    if cast_kind.is_type_test())
                    || matches!(code_instruction, CodeInstruction::CallArray { function_place, .. }
                        if is_cut_part(FIRST_ARRAY_FUNCTION - i64::from(function_place))));
        }
        for value_operand in list_operands(code_instruction).into_iter().flatten() {
            if let ValueOperand::SlotValue(slot_index) = value_operand {
                let slot_index = slot_index as usize;
                if slot_index >= read_counts.len() {
                    read_counts.resize(slot_index + 1, 0);
                }
                read_counts[slot_index] += 1;
            }
        }
        for slot_index in list_shown_slots(code_block, inline_site_items, instruction_index) {
            let slot_index = slot_index as usize;
            if slot_index >= read_counts.len() {
                read_counts.resize(slot_index + 1, 0);
            }
            read_counts[slot_index] += 1;
        }
    }
    once_read_items
}

/// The slots a stack trace may read at an instruction of a body that a
/// call copied: the values the call passes ([`InlineSite`]). None for an
/// instruction that can't fail or warn: a copy, a cast to a number or a
/// truth value, a comparison, a jump onwards. `+`, `-` and `*` of a
/// passed value and a whole number written in the script don't show that
/// value: when it is a number they can't fail, and for any other value
/// no step joins them to the one before.
pub fn list_shown_slots<'site>(
    code_block: &CodeBlock,
    inline_site_items: &'site [InlineSite],
    instruction_index: usize,
) -> impl Iterator<Item = u32> + use<'site> {
    let code_instruction = code_block.instruction_items[instruction_index];
    let can_fail = match code_instruction {
        CodeInstruction::CopyValue { .. }
        | CodeInstruction::CompareValues { .. }
        | CodeInstruction::NotValue { .. }
        | CodeInstruction::ReturnValue { .. }
        | CodeInstruction::CastValue {
            cast_kind: CastKind::IntegerNumber | CastKind::FloatNumber | CastKind::BooleanValue,
            ..
        } => false,
        CodeInstruction::JumpTo { target_index }
        | CodeInstruction::JumpIfLess { target_index, .. }
        | CodeInstruction::JumpIfCompare { target_index, .. }
        | CodeInstruction::JumpIfValue { target_index, .. } => {
            target_index as usize <= instruction_index
        }
        _ => true,
    };
    let own_slot = match code_instruction {
        CodeInstruction::ArithmeticValue {
            arithmetic_operator:
                ArithmeticOperator::AddOperator
                | ArithmeticOperator::SubtractOperator
                | ArithmeticOperator::MultiplyOperator,
            left_operand,
            right_operand,
            ..
        } => match (left_operand, right_operand) {
            (ValueOperand::SlotValue(slot_index), ValueOperand::ConstantValue(_))
            | (ValueOperand::ConstantValue(_), ValueOperand::SlotValue(slot_index)) => {
                Some(slot_index)
            }
            _ => None,
        },
        _ => None,
    };
    let inline_site = code_block
        .place_items
        .get(instruction_index)
        .filter(|_| can_fail)
        .and_then(|instruction_place| instruction_place.inline_site.checked_sub(1))
        .and_then(|site_index| inline_site_items.get(site_index as usize));
    core::iter::successors(inline_site, |inline_site| {
        let site_index = inline_site.outer_site.checked_sub(1)?;
        inline_site_items.get(site_index as usize)
    })
    .flat_map(|inline_site| &inline_site.parameter_operands)
    .filter_map(move |&value_operand| match value_operand {
        ValueOperand::SlotValue(slot_index) if Some(slot_index) != own_slot => Some(slot_index),
        _ => None,
    })
}

#[cfg(test)]
mod script_bytecode_tests {
    use super::{CodeInstruction, ValueOperand, compile_bytecode};
    use crate::script_program::ScriptConstant;
    use crate::script_reader::read_script_source;
    use crate::value_rules::{ArithmeticOperator, StepDirection};

    /// `call_user_func` with values by name copies the function the script
    /// names, and a trace still shows both calls; one whose body changes a
    /// value it gets stays a call.
    #[test]
    fn copies_user_calls() {
        let mut script_program = read_script_source(
            b"<?php\nfunction add_step($size, $step = 3) { return $size + $step; }
function change_size($size) { $size = $size * 2; return $size; }
echo call_user_func('ADD_step', step: 1, size: 2);
echo call_user_func('change_size', size: 2);
",
            "user_calls.php",
        )
        .expect("valid");
        let bytecode_program = compile_bytecode(&mut script_program);
        let call_count = bytecode_program.block_items[0]
            .instruction_items
            .iter()
            .filter(|code_instruction| {
                matches!(code_instruction, CodeInstruction::CallNamed { .. })
            })
            .count();
        assert_eq!(call_count, 1);
        let [inline_site] = &bytecode_program.inline_site_items[..] else {
            panic!("one call is copied");
        };
        let user_call = inline_site.user_call.as_ref().expect("by call_user_func");
        assert_eq!(user_call.callback_name, b"ADD_step");
        assert_eq!(
            user_call.value_items,
            [(1, "step".to_string()), (0, "size".to_string())]
        );
    }

    /// A call of a value that surely is one closure runs a copy of its body
    /// after one look at the value, and looks for a function otherwise.
    #[test]
    fn copies_calls_of_closures() {
        let mut script_program = read_script_source(
            b"<?php\n$base = rand(1, 2);
$add = function ($size) use ($base) { return $size + $base; };
echo $add(1);
foreach ([1, 2] as $any) { echo $any(1); }
",
            "closure_calls.php",
        )
        .expect("valid");
        let bytecode_program = compile_bytecode(&mut script_program);
        let instruction_items = &bytecode_program.block_items[0].instruction_items;
        let count_steps = |is_counted: fn(&CodeInstruction) -> bool| {
            instruction_items
                .iter()
                .filter(|code_instruction| is_counted(code_instruction))
                .count()
        };
        assert_eq!(
            [
                count_steps(|code_instruction| {
                    matches!(code_instruction, CodeInstruction::JumpUnlessClosure { .. })
                }),
                count_steps(|code_instruction| {
                    matches!(code_instruction, CodeInstruction::CallFound { .. })
                }),
            ],
            [1, 2]
        );
    }

    /// The small calls of `every_feature.php` are copied into its loop.
    #[test]
    fn inlines_small_calls() {
        // Without code from eval and files found while it runs: those could
        // have a function that links one of the script's variables, so that
        // each loop would be there twice, or that `$label_function(...)`
        // gives a reference.
        let script_text = include_str!("../../../comparison/same_output/every_feature.php")
            .replace("eval(", "defined(")
            .replace("include ", "")
            .replace("require_once ", "");
        let mut script_program =
            read_script_source(script_text.as_bytes(), "every_feature.php").expect("valid");
        let bytecode_program = compile_bytecode(&mut script_program);
        let instruction_items = &bytecode_program.block_items[0].instruction_items;
        let find_slot = |variable_name: &str| {
            script_program
                .variable_names
                .find_slot(variable_name)
                .expect("a variable of the script") as u32
        };
        let find_function = |function_name: &str| {
            script_program
                .function_items
                .iter()
                .position(|script_function| script_function.function_name == function_name)
                .expect("a function of the script") as u32
        };
        // The loop ends with its jump back. In it, only count_down, which
        // calls itself, runs as a call of the script's own (the others
        // are nphp's own, or calls by name).
        let loop_end = instruction_items
            .iter()
            .position(|code_instruction| {
                matches!(code_instruction, CodeInstruction::JumpIfLess { .. })
            })
            .expect("the loop");
        let count_index = find_function("count_down");
        assert!(
            instruction_items[..loop_end]
                .iter()
                .all(|code_instruction| match code_instruction {
                    CodeInstruction::StartCall { function_index } => {
                        *function_index == count_index
                    }
                    _ => true,
                }),
            "{instruction_items:?}"
        );
        // check_even($loop_value): `$loop_value % 2` and one jump on `== 0`.
        // $loop_value surely has a value there (the turn gave it one), so
        // the body reads it where it is, with no copy.
        let check_index = instruction_items
            .iter()
            .position(|code_instruction| {
                matches!(
                    code_instruction,
                    CodeInstruction::ArithmeticValue {
                        arithmetic_operator: ArithmeticOperator::ModuloOperator,
                        right_operand: ValueOperand::ConstantValue(2),
                        ..
                    }
                )
            })
            .expect("check_even's modulo");
        assert!(matches!(
            instruction_items[check_index],
            CodeInstruction::ArithmeticValue {
                left_operand: ValueOperand::SlotValue(source_slot),
                ..
            } if source_slot == find_slot("loop_value")
        ));
        assert!(!matches!(
            instruction_items[check_index - 1],
            CodeInstruction::CopyValue { .. }
        ));
        assert!(matches!(
            instruction_items[check_index + 1],
            CodeInstruction::JumpIfCompare {
                comparison_operator: crate::value_rules::ComparisonOperator::IsEqual,
                jump_when: false,
                right_operand: ValueOperand::ConstantValue(0),
                ..
            }
        ));
        // $float_total = add_scaled($float_total, $loop_value): SCALE_DIVISOR
        // is read where the body is copied (from its cache after the first
        // time), and the sum goes into $float_total itself.
        let float_slot = find_slot("float_total");
        let added_index = instruction_items[check_index..loop_end]
            .iter()
            .position(|code_instruction| {
                matches!(
                    code_instruction,
                    CodeInstruction::ArithmeticValue {
                        arithmetic_operator: ArithmeticOperator::AddOperator,
                        target_slot,
                        ..
                    } if *target_slot == float_slot
                )
            })
            .expect("add_scaled's sum")
            + check_index;
        assert!(instruction_items[check_index..added_index].iter().any(
            |code_instruction| matches!(code_instruction, CodeInstruction::ReadConstant { .. })
        ));
        // $label_function($loop_value): a call by name.
        assert!(
            instruction_items[..loop_end]
                .iter()
                .any(|code_instruction| matches!(
                    code_instruction,
                    CodeInstruction::CallFound { target_slot, .. }
                        if *target_slot == find_slot("loop_value")
                ))
        );
        // __FILE__ and __DIR__ are the program's two place paths.
        // __FILE__, and __DIR__ with each text joined to it, which the
        // path is made with once.
        let place_items: Vec<(&str, &[u8])> = bytecode_program
            .place_path_items
            .iter()
            .map(|place_item| (place_item.place_text.as_str(), &*place_item.added_bytes))
            .collect();
        assert_eq!(
            place_items,
            [
                ("every_feature.php", &b""[..]),
                (".", b"/every_feature.php"),
                (".", b"/included_"),
                (".", b"/required_"),
            ]
        );
        // The functions keep their own blocks, for other calls.
        assert_eq!(
            bytecode_program.block_items.len(),
            1 + script_program.function_items.len()
        );
    }

    /// A call is copied only where that gives what the call gives: a
    /// variable a later value changes is copied when it is passed, and a
    /// function that reads a variable before giving it a value runs as a
    /// call. One that calls another, or loops, is copied.
    #[test]
    fn inline_calls_with_care() {
        let mut script_program = read_script_source(
            b"<?php\nfunction join_pair($first_value, $second_value) { return $first_value . $second_value; }\nfunction read_unset() { return $missing_value; }\nfunction call_other() { return join_pair(1, 2); }\nfunction count_up($limit_value) { while ($limit_value > 0) { $limit_value--; } return 1; }\n$a = 1;\necho join_pair($a, $a = 7), read_unset(), call_other(), count_up(3);\n",
            "inline.php",
        )
        .expect("valid");
        let bytecode_program = compile_bytecode(&mut script_program);
        let instruction_items = &bytecode_program.block_items[0].instruction_items;
        // $a is copied into the parameter before `$a = 7`.
        assert_eq!(
            instruction_items[1],
            CodeInstruction::CopyValue {
                target_slot: 2,
                source_operand: ValueOperand::SlotValue(0),
            }
        );
        // read_unset() reads a variable with no value: it stays a call.
        // call_other() is copied with its own call of join_pair() in it,
        // and count_up() with its loop.
        let call_count = instruction_items
            .iter()
            .filter(|code_instruction| {
                matches!(code_instruction, CodeInstruction::StartCall { .. })
            })
            .count();
        assert_eq!(call_count, 1, "{instruction_items:?}");
        assert!(
            instruction_items.iter().any(|code_instruction| matches!(
                code_instruction,
                CodeInstruction::JoinValues {
                    left_operand: ValueOperand::ConstantValue(1),
                    right_operand: ValueOperand::ConstantValue(2),
                    ..
                }
            )),
            "{instruction_items:?}"
        );
        // Each jump of the copied loop goes to an instruction of the copy,
        // and its `return` jumps past the copy's `null`.
        let copy_start = instruction_items
            .iter()
            .rposition(|code_instruction| {
                matches!(code_instruction, CodeInstruction::FinishCall { .. })
            })
            .expect("a call")
            + 2;
        for (instruction_index, &code_instruction) in
            instruction_items.iter().enumerate().skip(copy_start)
        {
            if let Some(target_index) = super::find_jump_target(code_instruction) {
                assert!(
                    (copy_start as u32..instruction_items.len() as u32).contains(&target_index)
                        && target_index as usize != instruction_index,
                    "{instruction_items:?}"
                );
            }
        }
        assert!(matches!(
            instruction_items.last(),
            Some(CodeInstruction::EchoValue { .. })
        ));
    }

    /// A call with more values than its function has parameters: the
    /// body is copied, the extra values are worked out in order, and a
    /// variable among them is copied into a slot of its own, kept for a
    /// stack trace.
    #[test]
    fn inline_calls_with_extra_values() {
        let mut script_program = read_script_source(
            b"<?php\nfunction keep_first($first_value) { return $first_value; }\n$a = 1;\necho keep_first(2, rand(1, 3), $a);\necho keep_first(2, $b);\n",
            "extra.php",
        )
        .expect("valid");
        let bytecode_program = compile_bytecode(&mut script_program);
        let instruction_items = &bytecode_program.block_items[0].instruction_items;
        assert!(
            !instruction_items.iter().any(|code_instruction| matches!(
                code_instruction,
                CodeInstruction::StartCall { .. }
            )),
            "{instruction_items:?}"
        );
        // `$a` has a value: it is read where it is. `$b` has none: it is
        // copied, with PHP's warning.
        assert!(
            instruction_items.iter().any(|code_instruction| matches!(
                code_instruction,
                CodeInstruction::CopyValue {
                    target_slot: 1..,
                    source_operand: ValueOperand::SlotValue(1),
                }
            )),
            "{instruction_items:?}"
        );
        assert!(
            !instruction_items.iter().any(|code_instruction| matches!(
                code_instruction,
                CodeInstruction::CopyValue {
                    source_operand: ValueOperand::SlotValue(0),
                    ..
                }
            )),
            "{instruction_items:?}"
        );
        assert!(
            instruction_items.iter().any(|code_instruction| matches!(
                code_instruction,
                CodeInstruction::RandomInto { .. }
            )),
            "{instruction_items:?}"
        );
        assert_eq!(
            bytecode_program.inline_site_items[0]
                .parameter_operands
                .len(),
            3
        );
    }

    /// A loop of random numbers is four instructions a turn: rand, add, increment
    /// and the jump back.
    #[test]
    fn compiles_random_sum_tightly() {
        let mut script_program = read_script_source(
            b"<?php\n$sum = 0;\nfor ($i = 0; $i < 10000000; $i++) {\n    $sum = $sum + rand(1, 10);\n}\necho $sum;\n",
            "loop_sum.php",
        )
        .expect("valid");
        let bytecode_program = compile_bytecode(&mut script_program);
        // $sum is slot 0, $i slot 1, the rand() value slot 2.
        assert_eq!(
            bytecode_program.block_items[0].instruction_items,
            vec![
                CodeInstruction::CopyValue {
                    target_slot: 0,
                    source_operand: ValueOperand::ConstantValue(0)
                },
                CodeInstruction::CopyValue {
                    target_slot: 1,
                    source_operand: ValueOperand::ConstantValue(0)
                },
                CodeInstruction::JumpTo { target_index: 6 },
                CodeInstruction::RandomInto {
                    target_slot: 2,
                    minimum_operand: ValueOperand::ConstantValue(1),
                    maximum_operand: ValueOperand::ConstantValue(10),
                },
                CodeInstruction::ArithmeticValue {
                    arithmetic_operator: ArithmeticOperator::AddOperator,
                    target_slot: 0,
                    left_operand: ValueOperand::SlotValue(0),
                    right_operand: ValueOperand::SlotValue(2),
                },
                CodeInstruction::StepSlot {
                    variable_slot: 1,
                    step_direction: StepDirection::StepUp,
                },
                CodeInstruction::JumpIfLess {
                    left_operand: ValueOperand::SlotValue(1),
                    right_operand: ValueOperand::ConstantValue(10_000_000),
                    target_index: 3,
                },
                CodeInstruction::EchoValue {
                    echo_operand: ValueOperand::SlotValue(0)
                },
            ]
        );
        assert_eq!(
            (
                bytecode_program.frame_items[0].variable_count,
                bytecode_program.frame_items[0].slot_count
            ),
            (2, 3)
        );
    }

    /// Arithmetic on values written in the script is worked out before
    /// the script runs, unless it fails: then it stays, to stop the script
    /// only if it runs.
    #[test]
    fn folds_constant_arithmetic() {
        let mut script_program =
            read_script_source(b"<?php $a = -1.5 * 2 + 7 % 4; $b = 1 / 0;", "t.php")
                .expect("valid");
        let bytecode_program = compile_bytecode(&mut script_program);
        let instruction_items = &bytecode_program.block_items[0].instruction_items;
        // -1.5 * 2 + 7 % 4 is the float 0.
        let CodeInstruction::CopyValue {
            target_slot: 0,
            source_operand: ValueOperand::ConstantItem(constant_index),
        } = instruction_items[0]
        else {
            panic!("{:?}", instruction_items[0]);
        };
        assert!(matches!(
            bytecode_program.constant_items[constant_index as usize],
            ScriptConstant::FloatNumber(0.0)
        ));
        assert!(matches!(
            instruction_items[1],
            CodeInstruction::ArithmeticValue {
                arithmetic_operator: ArithmeticOperator::DivideOperator,
                target_slot: 1,
                ..
            }
        ));
    }
}
