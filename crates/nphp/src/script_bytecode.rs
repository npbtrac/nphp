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
use crate::array_items::ItemValue;
use crate::array_paths::{PathAction, cast_to_array};
use crate::php_messages::{E_NOTICE, NoticeList};
use crate::scope_names::{ScopeNames, find_text_key};
use crate::script_program::{
    ArrayElement, AssignTarget, CombineOperator, FixedKind, IncludeKind, LogicOperator, MatchArm,
    NameMap, PatternElement, ScriptConstant, ScriptExpression, ScriptFile, ScriptProgram,
    ScriptStatement, SwitchCase, TemplatePart, UnsetScope,
};
use crate::value_rules::{
    ArithmeticOperator, COUNT_ARGUMENTS_FUNCTION, COUNT_FUNCTION, CastKind, ComparisonOperator,
    FindKind, INI_ALTER_FUNCTION, INI_RESTORE_FUNCTION, INI_SET_FUNCTION, KeyUse,
    LIST_ARGUMENTS_FUNCTION, NumberValue, OWN_FUNCTION_ITEMS, OffsetReadKind, PointerUse,
    READ_ARGUMENT_FUNCTION, SIZE_FUNCTION, SPREAD_ARRAY_CALL, SPREAD_CALL, ScopeUse, StepDirection,
    TIME_LIMIT_FUNCTION, USER_CALL_FUNCTION, ValueBuffer, ValueView, cast_value, check_own_count,
    combine_text_bytes, compare_values, compute_arithmetic, find_array_key, find_given_name,
    find_own_name, format_value, is_integer_range, is_text_operation, measure_text_operation,
    test_condition,
};
pub use crate::value_rules::{CallFailure, FRAME_MEMORY_SIZE, MAX_CALL_DEPTH};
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

/// Whether PHP looks at the right side of `left <operator> right` first:
/// it turns `*`, `&`, `|` and `^` round when the left side is a value
/// written in the script, or worked out, and the right one is more of a
/// variable, which its messages show (`1 * $list` is "array * int").
/// `null_index`: the constant that stands for a variable with no value.
pub fn has_turned_sides(
    arithmetic_operator: ArithmeticOperator,
    (target_slot, left_operand, right_operand): (u32, ValueOperand, ValueOperand),
    variable_count: u32,
    null_index: usize,
) -> bool {
    let find_rank = |value_operand: ValueOperand| match value_operand {
        ValueOperand::SlotValue(slot_index) if slot_index >= variable_count => 1,
        ValueOperand::SlotValue(_) => 2,
        ValueOperand::ConstantItem(constant_index) if constant_index as usize == null_index => 2,
        ValueOperand::ConstantValue(_) | ValueOperand::ConstantItem(_) => 0,
    };
    matches!(
        arithmetic_operator,
        ArithmeticOperator::MultiplyOperator
            | ArithmeticOperator::BitAndOperator
            | ArithmeticOperator::BitOrOperator
            | ArithmeticOperator::BitXorOperator
    ) && find_rank(left_operand) < find_rank(right_operand)
        // `$$name *= $other` changes its left side.
        && left_operand != ValueOperand::SlotValue(target_slot)
}

/// How many parts of a string [`CodeInstruction::JoinParts`] joins.
pub const JOINED_PART_COUNT: usize = 8;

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

/// Where an include whose file may be read again is
/// ([`CodeInstruction::IncludeFile`]): its name as written (a constant of
/// the program), its frame, its file and its line.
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
    /// `target = []`, with room for `element_count` elements, by keys of
    /// their own when `has_keys`: what [`CodeInstruction::AddElement`]
    /// adds to.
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
    /// `unset($name)`: the variable has no value any more.
    UnsetSlot {
        variable_slot: u32,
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
    /// `include` runs; stops the script when it is on already (the file
    /// is included a second time).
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
    /// `next(<value>)` of a value that is no variable: PHP's error.
    RefuseReference {
        pointer_use: PointerUse,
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
    /// `$GLOBALS['name'] = source`.
    WriteGlobal {
        global_slot: u32,
        source_operand: ValueOperand,
    },
    /// `unset($GLOBALS['name'])`.
    UnsetGlobal {
        global_slot: u32,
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
    pub(crate) fn visit_numbers(&mut self, visit_number: &mut dyn FnMut(&mut i64)) {
        let operand_items = match self {
            CodeInstruction::EchoValue { echo_operand } => [Some(echo_operand), None],
            CodeInstruction::CopyValue { source_operand, .. }
            | CodeInstruction::NotValue { source_operand, .. }
            | CodeInstruction::WriteGlobal { source_operand, .. }
            | CodeInstruction::SetPlace { source_operand, .. }
            | CodeInstruction::SpreadArray { source_operand, .. }
            | CodeInstruction::StartWalk { source_operand, .. }
            | CodeInstruction::UsePointer { source_operand, .. }
            | CodeInstruction::CastValue { source_operand, .. } => [Some(source_operand), None],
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
            | CodeInstruction::JoinValues { target_slot, .. }
            | CodeInstruction::CompareValues { target_slot, .. }
            | CodeInstruction::CastValue { target_slot, .. }
            | CodeInstruction::StepInto { target_slot, .. }
            | CodeInstruction::RandomInto { target_slot, .. }
            | CodeInstruction::IncludePath { target_slot, .. }
            | CodeInstruction::ReadByName { target_slot, .. }
            | CodeInstruction::ReadGlobal { target_slot, .. }
            | CodeInstruction::ListGlobals { target_slot }
            | CodeInstruction::UseScope { target_slot, .. }
            | CodeInstruction::CallFound { target_slot, .. }
            | CodeInstruction::CheckFunction { target_slot, .. }
            | CodeInstruction::ReadConstant { target_slot, .. }
            | CodeInstruction::LoadPlacePath { target_slot, .. } => *target_slot = wanted_slot,
            other_instruction => unreachable!("gives no value: {other_instruction:?}"),
        }
    }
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
    /// Whether each function, by index, is on when the script starts: the
    /// script's own file's are; an included file's are switched on by its
    /// `include` ([`CodeInstruction::DeclareFunction`]).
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
    /// Whether the script may set a time limit while it runs (epic 16,
    /// story 6): it calls `set_time_limit`, `ini_set`, `ini_alter` or
    /// `ini_restore`, or code that could (a function by a worked-out
    /// name, `call_user_func`, `eval`, an include of a worked-out path).
    /// A compiled program whose script can't, and that starts with no
    /// limit, has no look for the time.
    pub may_limit_time: bool,
}

impl BytecodeProgram {
    /// Whether it is `other_program` but for the steps of its blocks.
    pub(crate) fn is_same_beside_steps(&self, other_program: &BytecodeProgram) -> bool {
        self.block_items.len() == other_program.block_items.len()
            && self.block_items.iter().zip(&other_program.block_items).all(
                |(left_block, right_block)| {
                    left_block.place_items == right_block.place_items
                        && left_block.file_index == right_block.file_index
                        && left_block.frame_index == right_block.frame_index
                        && left_block.body_function == right_block.body_function
                },
            )
            && self.frame_items == other_program.frame_items
            && self.function_block_items == other_program.function_block_items
            && self.function_start_items == other_program.function_start_items
            && self.text_items == other_program.text_items
            && self.constant_items == other_program.constant_items
            && self.constant_site_count == other_program.constant_site_count
            && self.place_path_items == other_program.place_path_items
            && self.inline_site_items == other_program.inline_site_items
            && self.reaches_globals == other_program.reaches_globals
            && self.outside_slot_items == other_program.outside_slot_items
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
            .map_or(0, |function_body| function_body.parameter_count as u32)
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
    let variable_count = script_program.variable_names.count_names() as u32;
    let mut block_compiler = BlockCompiler::create_compiler(variable_count);
    block_compiler.unset_scope = script_program.unset_scope.clone();
    block_compiler.by_name_function_items = script_program
        .function_items
        .iter()
        .map(|script_function| {
            // Not on from the start: declared by no file, or by an
            // included file, which code that arrives can declare too.
            let is_on_from_start = script_function
                .function_body
                .as_ref()
                .is_some_and(|function_body| function_body.file_index == 0);
            (script_program.uses_eval && !is_on_from_start)
                .then(|| script_function.function_name.clone())
        })
        .collect();
    block_compiler.spread_name_items = script_program
        .function_items
        .iter()
        .map(|script_function| {
            let is_on_from_start = script_function
                .function_body
                .as_ref()
                .is_some_and(|function_body| function_body.file_index == 0);
            (script_function.is_spread_called && !is_on_from_start)
                .then(|| script_function.function_name.clone())
        })
        .collect();
    block_compiler.global_slot_items = script_program.global_slot_items.clone();
    block_compiler.named_read_slots = script_program.changes_named_items.then(Vec::new);
    // The bodies are not the script's frame, though they have its index.
    block_compiler.is_arriving_code = true;
    block_compiler.inline_body_items = find_inline_bodies(script_program, &mut block_compiler);
    block_compiler.is_arriving_code = script_program.is_arriving_code;
    block_compiler.slot_count = variable_count;
    block_compiler.variable_count = variable_count;
    block_compiler.unset_scope = script_program.unset_scope.clone();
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
    let name_store_slot = script_program
        .finds_variables_by_name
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
        block_compiler.current_file_index = function_body.file_index;
        block_compiler.current_frame_index = frame_index as u32;
        block_compiler.is_compiling_body = true;
        block_compiler.mark_parameters(function_body.parameter_count as u32);
        if let Some(rest_line) = function_body.rest_line {
            block_compiler.collect_rest(function_body.parameter_count as u32, rest_line);
        }
        block_compiler.compile_statement_list(&function_body.statement_list);
        block_compiler.is_compiling_body = false;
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
        let argument_list_slot = function_body.keeps_argument_list.then(|| {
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
    let function_start_items = script_program
        .function_items
        .iter()
        .map(|script_function| {
            script_function
                .function_body
                .as_ref()
                .is_some_and(|function_body| function_body.file_index == 0)
        })
        .collect();
    let outside_slot_items = find_outside_slots(script_program, &block_items);
    let is_arriving = |code_instruction: &CodeInstruction| {
        matches!(
            code_instruction,
            CodeInstruction::EvalCode { .. } | CodeInstruction::IncludePath { .. }
        )
    };
    let reaches_globals = script_program.uses_globals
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
        function_start_items,
        text_items: block_compiler.text_items,
        constant_items: block_compiler.constant_items,
        constant_site_count: block_compiler.constant_site_count,
        place_path_items: block_compiler.place_path_items,
        inline_site_items: block_compiler.inline_site_items,
        may_limit_time: block_compiler.may_limit_time || script_program.uses_eval,
    }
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
    if !script_program.uses_globals {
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
            _ => {}
        }
    }
    Some(outside_slots)
}

/// The number of one of nphp's own functions that a name written in the
/// script gives (`define`, `call_user_func`), when it is one that a call
/// by name finds as it is.
fn find_own_number(name_value: &ScriptExpression) -> Option<i64> {
    let ScriptExpression::ConstantValue(ScriptConstant::TextBytes(name_bytes)) = name_value else {
        return None;
    };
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

/// The variable, or the element of one, a value is read from, as what a
/// function that takes it by reference changes; `None` for any other value.
fn find_changed_target(script_expression: &ScriptExpression) -> Option<AssignTarget> {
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

struct BlockCompiler {
    text_items: Vec<Vec<u8>>,
    constant_items: Vec<ScriptConstant>,
    /// The key of each constant item ([`find_constant_key`]), by index.
    constant_key_items: Vec<u64>,
    /// Where each constant item is, by its key, once there are
    /// [`MAPPED_CONSTANT_COUNT`].
    constant_index_map: NameMap<u64, u32>,
    slot_count: u32,
    /// How many of them are the scope's variables.
    variable_count: u32,
    instruction_items: Vec<CodeInstruction>,
    place_items: Vec<InstructionPlace>,
    /// Each function's body as a call copies it into its caller, by the
    /// function's index; `None` for a function a call runs.
    inline_body_items: Vec<Option<InlineBody>>,
    /// The file of the block being compiled.
    current_file_index: usize,
    /// The frame the block being compiled runs in.
    current_frame_index: u32,
    /// How many places read a constant by its name, so far.
    constant_site_count: u32,
    /// The paths `__FILE__` and `__DIR__` give, so far.
    place_path_items: Vec<PlaceItem>,
    /// The calls whose function's body is copied, so far.
    inline_site_items: Vec<InlineSite>,
    /// For each function, by index: its name, when a call to it is a
    /// call by its name (it is not on from the start, and code that
    /// arrives while the script runs can declare it).
    by_name_function_items: Vec<Option<String>>,
    /// The same for a call with `...<value>`, whose function is found
    /// before its values are worked out.
    spread_name_items: Vec<Option<String>>,
    /// Whether the block being compiled is a function's body.
    is_compiling_body: bool,
    /// [`BytecodeProgram::may_limit_time`], so far.
    may_limit_time: bool,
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
    /// Which variables of the scope being compiled can lose their values.
    unset_scope: UnsetScope,
    /// The names of the script's own variables that `$GLOBALS[<name>]`
    /// gives, by the index their operand has ([`GLOBAL_NAME_BASE`]), and
    /// the slot of one written in the script.
    global_name_items: Vec<(CompiledValue, Option<u32>)>,
    /// [`ScriptProgram::global_slot_items`].
    global_slot_items: Vec<u32>,
    /// Whether the frame 0 isn't the script's own scope, for sure: it is
    /// that of whatever runs the code that arrived.
    is_arriving_code: bool,
    /// The temporary slots values were read into by name, in the statement
    /// being compiled; `None` in a program that writes no element of such
    /// a variable ([`ScriptProgram::changes_named_items`]).
    named_read_slots: Option<Vec<u32>>,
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
    instruction_items: Vec<CodeInstruction>,
    place_items: Vec<InstructionPlace>,
    /// The function's slots: its parameters first.
    slot_count: u32,
    /// How many of them are variables.
    variable_count: u32,
    parameter_count: u32,
    /// Whether the body changes each parameter, by index.
    written_parameter_items: Vec<bool>,
    /// Whether the body jumps, or has a `return` before its end: then
    /// each `return` is a copy and a jump to the copy's end.
    has_paths: bool,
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
}

/// A `foreach` whose body is being compiled.
struct ArrayWalk {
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

/// How many instructions a body a call copies may have, at most.
const MAX_INLINE_SIZE: usize = 16;

/// The body a call copies, for each function by index.
fn find_inline_bodies(
    script_program: &ScriptProgram,
    block_compiler: &mut BlockCompiler,
) -> Vec<Option<InlineBody>> {
    script_program
        .function_items
        .iter()
        .enumerate()
        .map(|(function_index, script_function)| {
            let function_body = script_function.function_body.as_ref()?;
            if function_body.file_index != 0
                || !script_function.is_called
                || function_body.rest_line.is_some()
            {
                return None;
            }
            let variable_count = function_body.variable_names.count_names() as u32;
            block_compiler.slot_count = variable_count;
            block_compiler.variable_count = variable_count;
            block_compiler.unset_scope = function_body.unset_scope.clone();
            block_compiler.is_compiling_body = true;
            block_compiler.mark_parameters(function_body.parameter_count as u32);
            block_compiler.compile_statement_list(&function_body.statement_list);
            block_compiler.is_compiling_body = false;
            let code_block = block_compiler.take_block(0, 0);
            let instruction_count = code_block.instruction_items.len();
            if instruction_count > MAX_INLINE_SIZE {
                return None;
            }
            let instruction_items = &code_block.instruction_items;
            let is_simple = |code_instruction: CodeInstruction| match code_instruction {
                CodeInstruction::ReturnValue { .. } => true,
                // An `isset` or `??` of a variable, which a copy could
                // find set from an earlier turn, isn't copied.
                CodeInstruction::JumpIfPresent { .. } | CodeInstruction::WalkNext { .. } => false,
                // They ask for the variables of a frame, or for whether
                // one has a value.
                CodeInstruction::UseScope { .. } | CodeInstruction::CompactSlot { .. } => false,
                _ if let Some(target_index) = find_jump_target(code_instruction) => {
                    target_index as usize <= instruction_count
                }
                _ => {
                    find_written_slot(code_instruction).is_some()
                        || matches!(
                            code_instruction,
                            CodeInstruction::PrintText { .. }
                                | CodeInstruction::EchoValue { .. }
                                | CodeInstruction::PathKey { .. }
                        )
                }
            };
            if !instruction_items
                .iter()
                .all(|&code_instruction| is_simple(code_instruction))
            {
                return None;
            }
            let set_variable_map = find_set_variables(
                instruction_items,
                (variable_count, function_body.parameter_count as u32),
                &function_body.unset_scope,
            );
            // Each variable read has a value whichever way the body went
            // there: a copy finds a variable of an earlier turn set, where
            // PHP warns of one with no value.
            for (instruction_index, &code_instruction) in instruction_items.iter().enumerate() {
                for read_slot in list_read_slots(code_instruction).into_iter().flatten() {
                    if read_slot < variable_count
                        && !set_variable_map.is_set_before(instruction_index, read_slot)
                    {
                        return None;
                    }
                }
            }
            let has_paths = instruction_items.iter().enumerate().any(
                |(instruction_index, &code_instruction)| {
                    find_jump_target(code_instruction).is_some()
                        || (matches!(code_instruction, CodeInstruction::ReturnValue { .. })
                            && instruction_index + 1 != instruction_count)
                },
            );
            let mut written_parameter_items = vec![false; function_body.parameter_count];
            for &code_instruction in &code_block.instruction_items {
                let step_slot = match code_instruction {
                    CodeInstruction::StepInto { variable_slot, .. } => Some(variable_slot),
                    _ => None,
                };
                for written_slot in [find_written_slot(code_instruction), step_slot]
                    .into_iter()
                    .flatten()
                {
                    if let Some(written_item) =
                        written_parameter_items.get_mut(written_slot as usize)
                    {
                        *written_item = true;
                    }
                }
            }
            Some(InlineBody {
                function_index: function_index as u32,
                instruction_items: code_block.instruction_items,
                place_items: code_block.place_items,
                slot_count: block_compiler.slot_count,
                variable_count,
                parameter_count: function_body.parameter_count as u32,
                written_parameter_items,
                has_paths,
            })
        })
        .collect()
}

/// The slots an instruction of a body a call may copy reads, in the
/// order of its operands.
fn list_read_slots(code_instruction: CodeInstruction) -> [Option<u32>; JOINED_PART_COUNT] {
    let read_slot = |value_operand: ValueOperand| match value_operand {
        ValueOperand::SlotValue(slot_index) => Some(slot_index),
        _ => None,
    };
    let (first_slot, second_slot) = match code_instruction {
        CodeInstruction::JoinParts { part_items, .. } => {
            return part_items.map(|part_operand| part_operand.find_operand().and_then(read_slot));
        }
        CodeInstruction::EchoValue {
            echo_operand: source_operand,
        }
        | CodeInstruction::CopyValue { source_operand, .. }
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
        | CodeInstruction::UsePointer { source_operand, .. } => (read_slot(source_operand), None),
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
        | CodeInstruction::ArithmeticValue { target_slot, .. }
        | CodeInstruction::JoinValues { target_slot, .. }
        | CodeInstruction::JoinParts { target_slot, .. }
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
        _ => None,
    }
}

/// The variables of the first `variable_count` slots that surely have a
/// value when each instruction starts: those every way to it has
/// written. A function's block starts with its `parameter_count`
/// parameters set, as a call stops when it gives fewer values; a file's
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
                CodeInstruction::MoveValue { target_slot, .. }
                | CodeInstruction::ListArguments { target_slot, .. } => Some(target_slot),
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
            CodeInstruction::UnsetSlot { variable_slot } => {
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
                for &variable_slot in &unset_scope.slot_items {
                    if let Some(out_word) = out_words.get_mut(variable_slot / 64) {
                        *out_word &= !(1 << (variable_slot % 64));
                    }
                }
            }
            _ => {}
        }
        let goes_on = !matches!(
            code_instruction,
            CodeInstruction::JumpTo { .. }
                | CodeInstruction::StopUnmatched { .. }
                | CodeInstruction::ReturnValue { .. }
                | CodeInstruction::ReturnFromFile { .. }
        );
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
            if let CodeInstruction::JumpIfPresent {
                checked_slot,
                jump_when,
                ..
            } = code_instruction
                && checked_slot < variable_count
                && jump_when == (next_number == 1)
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
    for &variable_slot in &unset_scope.outside_slots {
        for map_words in set_variable_map.word_items.chunks_exact_mut(word_count) {
            if let Some(map_word) = map_words.get_mut(variable_slot / 64) {
                *map_word &= !(1 << (variable_slot % 64));
            }
        }
    }
    set_variable_map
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

/// Where a jump goes; `None` for an instruction that isn't one.
#[inline]
pub fn find_jump_target(code_instruction: CodeInstruction) -> Option<u32> {
    match code_instruction {
        CodeInstruction::JumpTo { target_index }
        | CodeInstruction::JumpIfLess { target_index, .. }
        | CodeInstruction::JumpIfCompare { target_index, .. }
        | CodeInstruction::JumpIfPresent { target_index, .. }
        | CodeInstruction::WalkNext { target_index, .. }
        | CodeInstruction::JumpIfValue { target_index, .. } => Some(target_index),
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
fn change_target(code_instruction: CodeInstruction, target_slot: u32) -> Option<CodeInstruction> {
    let mut changed_instruction = code_instruction;
    match &mut changed_instruction {
        CodeInstruction::CopyValue {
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

/// An instruction of a copied body, with its slots moved: the
/// function's slot `n` is the caller's `slot_offset + n`, and an operand
/// is what `move_operand` gives for it (a parameter may read the value
/// passed where it is).
fn move_slots(
    code_instruction: CodeInstruction,
    slot_offset: u32,
    move_operand: &dyn Fn(ValueOperand) -> ValueOperand,
) -> CodeInstruction {
    match code_instruction {
        CodeInstruction::EchoValue { echo_operand } => CodeInstruction::EchoValue {
            echo_operand: move_operand(echo_operand),
        },
        CodeInstruction::CopyValue {
            target_slot,
            source_operand,
        } => CodeInstruction::CopyValue {
            target_slot: target_slot + slot_offset,
            source_operand: move_operand(source_operand),
        },
        CodeInstruction::NotValue {
            target_slot,
            source_operand,
        } => CodeInstruction::NotValue {
            target_slot: target_slot + slot_offset,
            source_operand: move_operand(source_operand),
        },
        CodeInstruction::CastValue {
            cast_kind,
            target_slot,
            source_operand,
        } => CodeInstruction::CastValue {
            cast_kind,
            target_slot: target_slot + slot_offset,
            source_operand: move_operand(source_operand),
        },
        CodeInstruction::ArithmeticValue {
            arithmetic_operator,
            target_slot,
            left_operand,
            right_operand,
        } => CodeInstruction::ArithmeticValue {
            arithmetic_operator,
            target_slot: target_slot + slot_offset,
            left_operand: move_operand(left_operand),
            right_operand: move_operand(right_operand),
        },
        CodeInstruction::JoinValues {
            target_slot,
            left_operand,
            right_operand,
        } => CodeInstruction::JoinValues {
            target_slot: target_slot + slot_offset,
            left_operand: move_operand(left_operand),
            right_operand: move_operand(right_operand),
        },
        CodeInstruction::JoinParts {
            target_slot,
            part_items,
        } => CodeInstruction::JoinParts {
            target_slot: target_slot + slot_offset,
            part_items: part_items.map(|part_operand| {
                part_operand
                    .find_operand()
                    .and_then(|value_operand| PartOperand::create_part(move_operand(value_operand)))
                    .unwrap_or(part_operand)
            }),
        },
        CodeInstruction::ReadOffset {
            target_slot,
            container_operand,
            key_operand,
            read_kind,
            is_compared,
        } => CodeInstruction::ReadOffset {
            target_slot: target_slot + slot_offset,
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
            target_slot: target_slot + slot_offset,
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
            target_slot: target_slot + slot_offset,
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
            target_slot: target_slot + slot_offset,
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
            target_slot: target_slot + slot_offset,
            left_operand: move_operand(left_operand),
            right_operand: move_operand(right_operand),
        },
        CodeInstruction::RandomInto {
            target_slot,
            minimum_operand,
            maximum_operand,
        } => CodeInstruction::RandomInto {
            target_slot: target_slot + slot_offset,
            minimum_operand: move_operand(minimum_operand),
            maximum_operand: move_operand(maximum_operand),
        },
        CodeInstruction::StepSlot {
            variable_slot,
            step_direction,
        } => CodeInstruction::StepSlot {
            variable_slot: variable_slot + slot_offset,
            step_direction,
        },
        CodeInstruction::StepInto {
            target_slot,
            variable_slot,
            step_direction,
        } => CodeInstruction::StepInto {
            target_slot: target_slot + slot_offset,
            variable_slot: variable_slot + slot_offset,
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
            target_slot: target_slot + slot_offset,
            name_operand,
            cache_index,
        },
        CodeInstruction::LoadPlacePath {
            target_slot,
            place_index,
        } => CodeInstruction::LoadPlacePath {
            target_slot: target_slot + slot_offset,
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
        other_instruction => other_instruction,
    }
}

/// Whether the last of a call's values is `...<value>`, as it is when any
/// is.
fn has_spread(argument_items: &[ScriptExpression]) -> bool {
    argument_items
        .iter()
        .any(|argument_value| matches!(argument_value, ScriptExpression::SpreadValue { .. }))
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
        // It may name any variable.
        AssignTarget::NamedVariable { .. } => true,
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
        argument_items: &[ScriptExpression],
        call_line: u32,
        target_slot: u32,
    ) {
        let slot_offset = self.slot_count;
        self.slot_count += inline_body.slot_count;
        // Whether a value after each one may change a variable: then a
        // variable passed before it is copied when it is passed.
        let mut later_write_items = vec![false; argument_items.len()];
        let mut has_later_write = false;
        for (argument_index, argument_value) in argument_items.iter().enumerate().rev() {
            later_write_items[argument_index] = has_later_write;
            has_later_write = has_later_write || is_changing_variables(argument_value);
        }
        let mut parameter_operands: Vec<ValueOperand> = Vec::with_capacity(argument_items.len());
        let parameter_count = inline_body.parameter_count as usize;
        let mut extra_operands: Vec<ValueOperand> = Vec::new();
        for (argument_index, argument_value) in argument_items.iter().enumerate() {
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
                            && !later_write_items[argument_index]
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
            if is_steady && !inline_body.written_parameter_items[argument_index] {
                parameter_operands.push(compiled_value.value_operand);
                continue;
            }
            self.emit_instruction(
                CodeInstruction::CopyValue {
                    target_slot: parameter_slot,
                    source_operand: compiled_value.value_operand,
                },
                create_place(call_line, [compiled_value.read_line, 0]),
            );
            parameter_operands.push(ValueOperand::SlotValue(parameter_slot));
        }
        // The parts of a string have no room for a whole number.
        if inline_body
            .instruction_items
            .iter()
            .any(|code_instruction| matches!(code_instruction, CodeInstruction::JoinParts { .. }))
        {
            for parameter_operand in &mut parameter_operands {
                if let ValueOperand::ConstantValue(integer_value) = *parameter_operand {
                    *parameter_operand = ValueOperand::ConstantItem(
                        self.find_constant_index(ScriptConstant::IntegerNumber(integer_value)),
                    );
                }
            }
        }
        let move_operand = |value_operand: ValueOperand| match value_operand {
            ValueOperand::SlotValue(slot_index)
                if (slot_index as usize) < parameter_operands.len() =>
            {
                parameter_operands[slot_index as usize]
            }
            ValueOperand::SlotValue(slot_index) => {
                ValueOperand::SlotValue(slot_index + slot_offset)
            }
            other_operand => other_operand,
        };
        let mut return_operand = self.add_constant(ScriptConstant::NullValue);
        let mut last_written_index = None;
        let mut site_operands = parameter_operands.clone();
        site_operands.extend(extra_operands);
        self.inline_site_items.push(InlineSite {
            function_index: inline_body.function_index,
            call_line,
            slot_offset,
            parameter_operands: site_operands,
        });
        let inline_site = self.inline_site_items.len() as u32;
        if inline_body.has_paths {
            self.copy_body_paths(
                inline_body,
                (slot_offset, &move_operand),
                inline_site,
                target_slot,
            );
            return;
        }
        for (&code_instruction, &instruction_place) in inline_body
            .instruction_items
            .iter()
            .zip(&inline_body.place_items)
        {
            match move_slots(code_instruction, slot_offset, &move_operand) {
                CodeInstruction::ReturnValue {
                    return_operand: given_operand,
                } => return_operand = given_operand,
                moved_instruction => {
                    let instruction_index = self.emit_instruction(
                        moved_instruction,
                        InstructionPlace {
                            inline_site,
                            ..instruction_place
                        },
                    );
                    last_written_index = find_written_slot(moved_instruction)
                        .map(|written_slot| (instruction_index, written_slot));
                }
            }
        }
        // The body's last value, given back: written where the call's
        // value goes, when it is one of the body's temporary values.
        if let (ValueOperand::SlotValue(return_slot), Some((last_index, written_slot))) =
            (return_operand, last_written_index)
            && return_slot == written_slot
            && return_slot >= slot_offset + inline_body.variable_count
            && last_index + 1 == self.instruction_items.len()
            && let Some(retargeted_instruction) =
                change_target(self.instruction_items[last_index], target_slot)
        {
            self.instruction_items[last_index] = retargeted_instruction;
            return;
        }
        self.emit_instruction(
            CodeInstruction::CopyValue {
                target_slot,
                source_operand: return_operand,
            },
            InstructionPlace::default(),
        );
    }

    /// The instructions of a body with jumps, or a `return` before its
    /// end ([`InlineBody::has_paths`]), copied where the call is: each
    /// jump goes where its instruction's copy is, each `return` copies its
    /// value where the call's goes and jumps past the copy, and the
    /// body's end gives `null`.
    fn copy_body_paths(
        &mut self,
        inline_body: &InlineBody,
        (slot_offset, move_operand): (u32, &dyn Fn(ValueOperand) -> ValueOperand),
        inline_site: u32,
        target_slot: u32,
    ) {
        // Where each instruction's copy starts: a `return` takes two.
        let mut copy_index = self.instruction_items.len() as u32;
        let mut copy_items = Vec::with_capacity(inline_body.instruction_items.len() + 1);
        for code_instruction in &inline_body.instruction_items {
            copy_items.push(copy_index);
            copy_index += match code_instruction {
                CodeInstruction::ReturnValue { .. } => 2,
                _ => 1,
            };
        }
        // The body's end: `null`, then past the copy.
        copy_items.push(copy_index);
        let past_index = copy_index + 1;
        let null_operand = self.add_constant(ScriptConstant::NullValue);
        let mut end_place = InstructionPlace {
            inline_site,
            ..InstructionPlace::default()
        };
        for (&code_instruction, &instruction_place) in inline_body
            .instruction_items
            .iter()
            .zip(&inline_body.place_items)
        {
            let copy_place = InstructionPlace {
                inline_site,
                ..instruction_place
            };
            end_place = copy_place;
            match move_slots(code_instruction, slot_offset, move_operand) {
                CodeInstruction::ReturnValue { return_operand } => {
                    self.emit_instruction(
                        CodeInstruction::CopyValue {
                            target_slot,
                            source_operand: return_operand,
                        },
                        copy_place,
                    );
                    self.emit_instruction(
                        CodeInstruction::JumpTo {
                            target_index: past_index,
                        },
                        copy_place,
                    );
                }
                moved_instruction => {
                    let jump_index = self.emit_instruction(moved_instruction, copy_place);
                    if let Some(target_index) = find_jump_target(moved_instruction) {
                        self.patch_jump(jump_index, copy_items[target_index as usize]);
                    }
                }
            }
        }
        self.emit_instruction(
            CodeInstruction::CopyValue {
                target_slot,
                source_operand: null_operand,
            },
            end_place,
        );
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
            current_file_index: 0,
            current_frame_index: 0,
            constant_site_count: 0,
            place_path_items: Vec::new(),
            inline_site_items: Vec::new(),
            level_items: Vec::new(),
            label_place_map: NameMap::default(),
            surely_set_slots: Vec::new(),
            unset_scope: UnsetScope::default(),
            by_name_function_items: Vec::new(),
            spread_name_items: Vec::new(),
            is_compiling_body: false,
            may_limit_time: false,
            global_name_items: Vec::new(),
            global_slot_items: Vec::new(),
            is_arriving_code: false,
            named_read_slots: None,
        }
    }

    fn take_block(&mut self, file_index: usize, frame_index: usize) -> CodeBlock {
        self.surely_set_slots.clear();
        self.label_place_map.clear();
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
            CodeInstruction::UnsetSlot { variable_slot } => self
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
    #[inline(always)]
    fn emit_instruction(
        &mut self,
        code_instruction: CodeInstruction,
        instruction_place: InstructionPlace,
    ) -> usize {
        let (code_instruction, instruction_place) = match code_instruction {
            CodeInstruction::ReadByName { .. }
            | CodeInstruction::WriteByName { .. }
            | CodeInstruction::UnsetByName { .. }
                if !self.global_name_items.is_empty() =>
            {
                self.create_global_step(code_instruction, instruction_place)
            }
            _ => (code_instruction, instruction_place),
        };
        if let Some(read_slots) = &mut self.named_read_slots
            && let CodeInstruction::ReadByName { target_slot, .. }
            | CodeInstruction::ReadGlobal { target_slot, .. } = code_instruction
            && target_slot >= self.variable_count
        {
            read_slots.push(target_slot);
        }
        self.forget_unset(code_instruction);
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
        | CodeInstruction::UnsetByName { name_operand, .. }) = code_instruction
        else {
            return (code_instruction, instruction_place);
        };
        let Some(name_index) = find_global_name(name_operand) else {
            return (code_instruction, instruction_place);
        };
        let (inner_name, known_slot) = self.global_name_items[name_index];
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
                is_quiet,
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
                CodeInstruction::UnsetSlot { variable_slot }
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
        let known_slot = global_index.map(|global_index| self.global_slot_items[global_index]);
        let inner_name = match known_slot {
            Some(_) => CompiledValue {
                value_operand: ValueOperand::ConstantValue(0),
                read_line: 0,
            },
            None => self.compile_value(name_value),
        };
        self.global_name_items.push((inner_name, known_slot));
        CompiledValue {
            value_operand: ValueOperand::ConstantItem(
                GLOBAL_NAME_BASE + self.global_name_items.len() as u32 - 1,
            ),
            read_line: 0,
        }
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
            self.constant_index_map = self.constant_key_items.iter().copied().zip(0..).collect();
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

    /// The instruction for `target = left <operation> right`.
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
                PairOperation::ComputeArithmetic(arithmetic_operator) => {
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
            PairOperation::ComputeArithmetic(arithmetic_operator) => {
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
                    let checked_operand = self.compile_checked(checked_value);
                    missing_jumps.extend(self.emit_missing_jump(checked_operand));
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
                let checked_operand = self.compile_checked(checked_value);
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
                let left_compiled = self.compile_value(left_value);
                let right_compiled = self.compile_value(right_value);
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
                let compiled_value = self.compile_condition(condition_value);
                let condition_operand = compiled_value.value_operand;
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
        match &mut self.instruction_items[jump_index] {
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
            | CodeInstruction::JumpIfValue {
                target_index: jump_target,
                ..
            } => *jump_target = target_index,
            other_instruction => unreachable!("not a jump: {other_instruction:?}"),
        }
    }

    fn compile_statement_list(&mut self, statement_list: &[ScriptStatement]) {
        for script_statement in statement_list {
            self.compile_statement(script_statement);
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

    fn compile_statement(&mut self, script_statement: &ScriptStatement) {
        let read_count = self.named_read_slots.as_ref().map_or(0, Vec::len);
        self.compile_plain_statement(script_statement);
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
                let walked_compiled = self.compile_value(walked_value);
                let array_walk = self.start_walk(
                    walked_compiled,
                    value_target,
                    key_target.as_ref(),
                    *line_number,
                );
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
            ScriptStatement::PlaceLabel(label_index) => {
                // A `goto` may come from where no variable has a value.
                self.surely_set_slots.clear();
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
                let label_place = self.label_place_map.entry(*label_index).or_default();
                match label_place.place_index {
                    Some(place_index) => self.patch_jump(jump_index, place_index),
                    None => label_place.waiting_jumps.push(jump_index),
                }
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
                let return_operand = compiled_value.value_operand;
                // A function's frame ends with it, and a file's goes on.
                if !self.is_compiling_body {
                    self.release_walks(self.level_items.len());
                } else {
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
        let list_slot = self.allocate_temporary();
        // The place of the next element.
        self.allocate_temporary();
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
            list_slot,
            value_slot,
            key_slot,
            start_jump,
            body_index,
            branch_start,
            line_number,
        }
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
        }
    }

    /// Lets go of a temporary value.
    fn release_temporary(&mut self, value_slot: u32) {
        self.emit_instruction(
            CodeInstruction::UnsetSlot {
                variable_slot: value_slot,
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
        if target_slot.is_none()
            && let ScriptExpression::ArrayLiteral { element_items, .. } = source_value
            && self.pass_elements(pattern_items, element_items)
        {
            return;
        }
        let mut source_compiled = self.compile_value(source_value);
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

    /// `[$first, $second] = [$second, $first]`, whose array nothing else
    /// sees: each value goes from where it is worked out to its target, with
    /// no array made. `false`, with nothing done, when it can't.
    fn pass_elements(
        &mut self,
        pattern_items: &[Option<PatternElement>],
        element_items: &[ArrayElement],
    ) -> bool {
        if pattern_items.len() > element_items.len()
            || element_items
                .iter()
                .any(|array_element| array_element.is_spread || array_element.key_value.is_some())
            || pattern_items
                .iter()
                .flatten()
                .any(|pattern_element| pattern_element.key_value.is_some())
        {
            return false;
        }
        let mut later_change = false;
        let mut changed_items = vec![false; element_items.len()];
        for (element_index, array_element) in element_items.iter().enumerate().rev() {
            changed_items[element_index] = later_change;
            later_change = later_change || is_changing_variables(&array_element.element_value);
        }
        let mut compiled_items = Vec::with_capacity(element_items.len());
        for (element_index, array_element) in element_items.iter().enumerate() {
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
    fn collect_rest(&mut self, parameter_count: u32, line_number: u32) {
        self.emit_instruction(
            CodeInstruction::ListArguments {
                target_slot: parameter_count,
                frame_index: self.current_frame_index,
                first_position: parameter_count,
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
        let number_slot = self.allocate_temporary();
        // The function's number, then the array.
        let callee_slot = self.allocate_temporary();
        let array_slot = self.allocate_temporary();
        let mut is_array_call = false;
        match found_name {
            Some((name_value, find_kind)) => {
                is_array_call = find_kind == FindKind::ArrayCall;
                let name_compiled = self.compile_value(name_value);
                self.emit_instruction(
                    CodeInstruction::FindFunction {
                        target_slot: callee_slot,
                        name_operand: name_compiled.value_operand,
                        find_kind,
                    },
                    create_place(line_number, [name_compiled.read_line, 0]),
                );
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
                self.compile_into(spread_value, array_slot);
            }
            [values_value] if is_array_call => self.compile_into(values_value, array_slot),
            _ => {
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
                        let source_compiled = self.compile_value(spread_value);
                        self.emit_spread(
                            array_slot,
                            source_compiled,
                            (argument_items.len() - 1 - argument_index, true),
                            *spread_line,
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
        }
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

    /// The end of a `foreach`, after its body.
    fn finish_walk(&mut self, array_walk: ArrayWalk) {
        let ArrayWalk {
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
        let next_jump = self.emit_instruction(
            CodeInstruction::WalkNext {
                list_slot,
                value_slot,
                key_slot,
                target_index: 0,
            },
            InstructionPlace::default(),
        );
        self.aim_back_jumps([next_jump], body_index, line_number);
        self.land_jumps(leave_jumps);
        self.emit_walk_release(list_slot);
    }

    /// Lets go of the array a `foreach` went over: one kept would make the
    /// next write to the variable it came from copy it.
    fn emit_walk_release(&mut self, list_slot: u32) {
        self.emit_instruction(
            CodeInstruction::UnsetSlot {
                variable_slot: list_slot,
            },
            InstructionPlace::default(),
        );
    }

    /// Lets go of the arrays of the `level_count` innermost loops, which a
    /// jump leaves.
    fn release_walks(&mut self, level_count: usize) {
        let walked_slots: Vec<u32> = self
            .level_items
            .iter()
            .rev()
            .take(level_count)
            .filter_map(|level_jumps| level_jumps.walked_slot)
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
        let subject_compiled = self.compile_value(subject_value);
        let mut branch_start = self.enter_branch();
        let mut case_jumps = Vec::with_capacity(case_items.len());
        for switch_case in case_items {
            case_jumps.push(match &switch_case.case_value {
                Some(case_value) => self.compile_case(
                    ComparisonOperator::IsEqual,
                    (subject_compiled, line_number),
                    (case_value, switch_case.line_number),
                ),
                None => Vec::new(),
            });
        }
        self.leave_branch(&mut branch_start);
        let other_jump = self.emit_jump();
        self.level_items.push(LevelJumps::default());
        let mut default_index = None;
        for (switch_case, jump_items) in case_items.iter().zip(case_jumps) {
            if switch_case.case_value.is_none() {
                default_index = Some(self.find_next_index());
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
        let case_compiled = self.compile_value(case_value);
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
        let mut subject_compiled = self.compile_value(subject_value);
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
        let mut arm_jumps = Vec::with_capacity(arm_items.len());
        let mut stop_line = subject_line;
        for match_arm in arm_items {
            let mut jump_items = Vec::new();
            for (condition_value, condition_line) in &match_arm.condition_items {
                jump_items.extend(self.compile_case(
                    ComparisonOperator::IsIdentical,
                    (subject_compiled, subject_line),
                    (condition_value, *condition_line),
                ));
                if !is_read_once {
                    stop_line = *condition_line;
                }
            }
            arm_jumps.push(jump_items);
        }
        self.leave_branch(&mut branch_start);
        let has_default = arm_items
            .iter()
            .any(|match_arm| match_arm.condition_items.is_empty());
        if has_default {
            let default_jump = self.emit_jump();
            for (match_arm, jump_items) in arm_items.iter().zip(&mut arm_jumps) {
                if match_arm.condition_items.is_empty() {
                    jump_items.push(default_jump);
                }
            }
        } else {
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
                None if matches!(match_arm.arm_value, ScriptExpression::VariableRead { .. }) => {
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
            AssignTarget::ElementList { .. } => {
                unreachable!("only `=` and `foreach` take an array apart")
            }
        }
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
                self.compile_assigned(assigned_value, *variable_slot as u32, *line_number);
                self.mark_slot_set(*variable_slot as u32);
            }
            ScriptExpression::AssignByName {
                name_value,
                assigned_value,
                line_number,
            } => {
                self.compile_write_by_name(name_value, assigned_value, *line_number);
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
            // `$name;` alone reads nothing in PHP: no warning.
            ScriptExpression::VariableRead { .. } => {}
            _ => {
                // A value alone still runs: its reads can warn or fail, and
                // an include or rand() has effects.
                self.compile_value(script_expression);
            }
        }
    }

    /// An expression whose value goes into `target_slot`.
    fn compile_into(&mut self, script_expression: &ScriptExpression, target_slot: u32) {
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
                let left_compiled = self.compile_value(left_value);
                let right_compiled = self.compile_value(right_value);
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
                self.emit_pair(
                    pair_operation,
                    (left_compiled, right_compiled),
                    line_number,
                    target_slot,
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
                let value_slot = self.emit_read_by_name(name_operand, *line_number);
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
                argument_items,
                line_number,
            } if let Some(Some(function_name)) =
                self.by_name_function_items.get(*function_index) =>
            {
                // A function only code from `eval` can declare: found by
                // its name when it is called.
                let call_expression = ScriptExpression::CallByName {
                    name_value: Box::new(ScriptExpression::ConstantValue(
                        ScriptConstant::TextBytes(function_name.clone().into_bytes()),
                    )),
                    argument_items: argument_items.clone(),
                    find_kind: FindKind::VariableCall,
                    line_number: *line_number,
                };
                self.compile_into(&call_expression, target_slot);
            }
            ScriptExpression::CallFunction {
                function_index,
                argument_items,
                line_number,
            } if has_spread(argument_items) => {
                let callee_name = self
                    .spread_name_items
                    .get(*function_index)
                    .and_then(Option::clone);
                match callee_name {
                    // Of an included file, or of none: found when it runs.
                    Some(function_name) => {
                        let name_value = ScriptExpression::ConstantValue(
                            ScriptConstant::TextBytes(function_name.into_bytes()),
                        );
                        self.compile_spread_call(
                            Some((&name_value, FindKind::VariableCall)),
                            0,
                            argument_items,
                            (*line_number, target_slot),
                        );
                    }
                    None => self.compile_spread_call(
                        None,
                        *function_index as i64,
                        argument_items,
                        (*line_number, target_slot),
                    ),
                }
            }
            ScriptExpression::CallByName {
                name_value,
                argument_items,
                find_kind,
                line_number,
            } if has_spread(argument_items) || *find_kind == FindKind::ArrayCall => {
                self.may_limit_time = true;
                match find_own_number(name_value).filter(|_| *find_kind == FindKind::VariableCall) {
                    Some(own_number) => self.compile_spread_call(
                        None,
                        own_number,
                        argument_items,
                        (*line_number, target_slot),
                    ),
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
            ScriptExpression::GlobalName { .. } => {
                unreachable!("only a variable found by its name has it as its name")
            }
            ScriptExpression::ListGlobals { line_number } => {
                self.emit_instruction(
                    CodeInstruction::ListGlobals { target_slot },
                    create_place(*line_number, [0, 0]),
                );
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
                        target_slot,
                        frame_index: self.current_frame_index,
                        first_position: 0,
                    },
                    create_place(*line_number, [0, 0]),
                );
            }
            ScriptExpression::CallFunction {
                function_index,
                argument_items,
                line_number,
            } if self.current_file_index == 0
                && let Some(Some(inline_body)) = self.inline_body_items.get(*function_index)
                && inline_body.parameter_count as usize <= argument_items.len() =>
            {
                let inline_body = inline_body.clone();
                self.compile_inline_call(&inline_body, argument_items, *line_number, target_slot);
            }
            ScriptExpression::CallFunction {
                function_index,
                argument_items,
                line_number,
            } => {
                let function_index = *function_index as u32;
                self.emit_instruction(
                    CodeInstruction::StartCall { function_index },
                    create_place(*line_number, [0, 0]),
                );
                for (argument_index, argument_value) in argument_items.iter().enumerate() {
                    // Passed as soon as it is worked out, as PHP does.
                    let compiled_value = self.compile_value(argument_value);
                    self.emit_instruction(
                        CodeInstruction::PassArgument {
                            function_index,
                            argument_index: argument_index as u32,
                            argument_operand: compiled_value.value_operand,
                            is_moved: compiled_value.is_moved(),
                        },
                        create_place(*line_number, [compiled_value.read_line, 0]),
                    );
                }
                self.emit_instruction(
                    CodeInstruction::FinishCall {
                        function_index,
                        argument_count: argument_items.len() as u32,
                        target_slot,
                    },
                    create_place(*line_number, [0, 0]),
                );
            }
            ScriptExpression::CallByName {
                name_value,
                argument_items,
                line_number,
                find_kind,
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
            } if let [pointed_value] = &argument_items[..]
                && *find_kind == FindKind::VariableCall
                && let Some(pointer_use) =
                    find_own_number(name_value).and_then(PointerUse::find_use) =>
            {
                self.compile_pointer_use(pointer_use, pointed_value, target_slot, *line_number);
            }
            ScriptExpression::CallByName {
                name_value,
                argument_items,
                find_kind,
                line_number,
            } => {
                // The function is found first, then the values are worked
                // out, one after the other, as PHP does.
                let callee_slot = self.allocate_temporary();
                let own_number = find_own_number(name_value).or_else(|| {
                    find_miscounted_number(name_value, argument_items.len() as u32)
                        .filter(|_| *find_kind == FindKind::VariableCall)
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
                    // One of nphp's own functions, named in the script:
                    // always there, so not looked for.
                    self.compile_into(
                        &ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(own_number)),
                        callee_slot,
                    );
                } else {
                    let name_compiled = self.compile_value(name_value);
                    self.emit_instruction(
                        CodeInstruction::FindFunction {
                            target_slot: callee_slot,
                            name_operand: name_compiled.value_operand,
                            find_kind: *find_kind,
                        },
                        create_place(*line_number, [name_compiled.read_line, 0]),
                    );
                }
                let argument_slot = self.slot_count;
                for _ in argument_items {
                    self.allocate_temporary();
                }
                for (argument_index, argument_value) in argument_items.iter().enumerate() {
                    self.compile_into(argument_value, argument_slot + argument_index as u32);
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
                    frame_index: self.current_frame_index,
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
        match script_expression {
            ScriptExpression::GlobalName {
                name_value,
                global_index,
            } => self.add_global_name(name_value, *global_index),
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
                        self.emit_pair(
                            pair_operation,
                            (left_compiled, right_compiled),
                            line_number,
                            target_slot,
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
            | ScriptExpression::CallFunction { .. } => {
                let target_slot = self.allocate_temporary();
                self.compile_into(script_expression, target_slot);
                CompiledValue {
                    value_operand: ValueOperand::SlotValue(target_slot),
                    read_line: 0,
                }
            }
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
        let name_compiled = self.compile_value(name_value);
        let value_compiled = self.compile_value(assigned_value);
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
        let compiled_value = self.compile_value(inner_value);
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
        let checked_operand = self.compile_quiet(checked_value);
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
        let container_compiled = if read_kind.is_quiet() {
            CompiledValue {
                value_operand: self.compile_quiet(container_value),
                read_line: 0,
            }
        } else {
            self.compile_value(container_value)
        };
        let compiled_items: Vec<Option<CompiledValue>> = key_values
            .into_iter()
            .map(|key_value| Some(self.compile_value(key_value)))
            .collect();
        self.emit_offset_read(
            container_compiled,
            &compiled_items,
            (read_kind, read_line),
            target_slot,
        );
    }

    /// [`Self::compile_offset_read`], once the keys are worked out.
    fn emit_offset_read(
        &mut self,
        container_compiled: CompiledValue,
        compiled_items: &[Option<CompiledValue>],
        (read_kind, line_number): (OffsetReadKind, u32),
        target_slot: u32,
    ) {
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
            self.compile_template(element_items, (array_template, &written_places), array_slot);
            self.emit_instruction(
                CodeInstruction::MoveValue {
                    target_slot,
                    source_slot: array_slot,
                },
                InstructionPlace::default(),
            );
            return;
        }
        self.emit_array_start(
            array_slot,
            element_items[0].is_spread,
            (
                element_items.len(),
                element_items
                    .iter()
                    .any(|array_element| array_element.key_value.is_some()),
            ),
            line_number,
        );
        for (element_index, array_element) in element_items.iter().enumerate() {
            let key_compiled = array_element
                .key_value
                .as_ref()
                .map(|key_value| self.compile_value(key_value));
            let source_compiled = self.compile_value(&array_element.element_value);
            let element_line = array_element.line_number;
            if array_element.is_spread {
                self.emit_spread(
                    array_slot,
                    source_compiled,
                    (element_items.len() - 1 - element_index, false),
                    element_line,
                );
                continue;
            }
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

    /// `compact('first', 'second')`, its names written in the script: an
    /// array made as a literal is, with nothing looked for by its name.
    fn compile_compact(
        &mut self,
        name_items: &[(String, usize)],
        (line_number, target_slot): (u32, u32),
    ) {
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
            self.emit_instruction(
                CodeInstruction::AddElement {
                    target_slot: array_slot,
                    source_operand: ValueOperand::SlotValue(variable_slot),
                    key_operand: Some(name_operand),
                    is_moved: false,
                },
                create_place(line_number, [line_number, line_number]),
            );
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
                    || array_element
                        .key_value
                        .as_ref()
                        .is_some_and(|key_value| !is_constant_expression(key_value))
            })
        {
            return None;
        }
        let has_keys = element_items
            .iter()
            .any(|array_element| array_element.key_value.is_some());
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
        Some((ScriptConstant::ArrayItems(array_value), written_places))
    }

    /// Makes an array from its template ([`Self::create_array_template`]):
    /// a copy, then each value that isn't written, in its place.
    fn compile_template(
        &mut self,
        element_items: &[ArrayElement],
        (array_template, written_places): (ScriptConstant, &[bool]),
        array_slot: u32,
    ) {
        let source_operand = self.add_constant(array_template);
        self.emit_instruction(
            CodeInstruction::CopyValue {
                target_slot: array_slot,
                source_operand,
            },
            InstructionPlace::default(),
        );
        for (place_index, array_element) in element_items.iter().enumerate() {
            if written_places[place_index] {
                continue;
            }
            let source_compiled = self.compile_value(&array_element.element_value);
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
        let has_keys = element_items
            .iter()
            .any(|array_element| array_element.key_value.is_some());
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
            waiting_items.push(self.compile_value(part_value));
            if is_variable || matches!(part_value, ScriptExpression::ReadOffset { .. }) {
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
        let settled_slot = self.allocate_temporary();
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
        for part_value in part_values {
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
            let mut part_compiled = self.compile_value(part_value);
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
            Some(AssignTarget::ElementList { .. }) => {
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
                let is_call = matches!(
                    pointed_value,
                    ScriptExpression::CallFunction { .. }
                        | ScriptExpression::CallByName { .. }
                        | ScriptExpression::EvalCode { .. }
                        | ScriptExpression::IncludeFile { .. }
                        | ScriptExpression::IncludePath { .. }
                );
                let held_slot = self.allocate_temporary();
                self.compile_into(pointed_value, held_slot);
                if !is_call {
                    self.emit_instruction(
                        CodeInstruction::RefuseReference { pointer_use },
                        create_place(line_number, [0, 0]),
                    );
                    return;
                }
                let text_index = self.text_items.len() as u32;
                self.text_items
                    .push(b"Only variables should be passed by reference".to_vec());
                self.emit_instruction(
                    CodeInstruction::GiveNotice {
                        error_level: E_NOTICE as u32,
                        text_index,
                    },
                    create_place(line_number, [0, 0]),
                );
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
                    .map(|key_value| self.compile_value(key_value))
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
        let [Some(key_compiled)] = compiled_items else {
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
                    PathAction::StoreValue | PathAction::RemoveItem | PathAction::MovePointer(_)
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
        self.emit_offset_write(
            (base_target, name_operand),
            &compiled_items,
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
            AssignTarget::ElementList { .. } => {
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
                let value_slot = self.emit_read_by_name(name_operand, line_number);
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
            AssignTarget::ElementList { .. } => {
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
                let name_compiled = self.compile_value(name_value);
                let right_compiled = self.compile_value(right_value);
                let name_operand = self.compile_steady_name(name_value, Some(name_compiled));
                let value_slot = self.emit_read_by_name(name_operand, *name_line);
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
        if let ValueOperand::SlotValue(right_slot) = right_compiled.value_operand
            && right_compiled.read_line > 0
            && right_slot != variable_slot
            && !self.surely_set_slots.contains(&right_slot)
            && !self.surely_set_slots.contains(&variable_slot)
        {
            right_compiled = self.copy_read_value(right_compiled, line_number);
        }
        self.emit_combine(
            variable_slot,
            combine_operator,
            (right_compiled, line_number),
            line_number,
        );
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
            AssignTarget::ElementList { .. } => {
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
            None => self.compile_value(name_value),
        };
        self.settle_name(name_compiled).value_operand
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
    fn emit_read_by_name(&mut self, name_operand: ValueOperand, line_number: u32) -> u32 {
        let target_slot = self.allocate_temporary();
        self.emit_instruction(
            CodeInstruction::ReadByName {
                target_slot,
                name_operand,
                frame_index: self.current_frame_index,
                is_quiet: false,
                is_taken: false,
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
        _ => left_constant == right_constant,
    }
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

/// The last line an expression reads or works on (0 for a value written
/// in the script): where a condition that fails is named.
fn find_expression_line(script_expression: &ScriptExpression) -> u32 {
    match script_expression {
        ScriptExpression::ConstantValue(_) | ScriptExpression::PlacePath { .. } => 0,
        ScriptExpression::IncludeFile { line_number, .. } => *line_number,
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
            AssignTarget::VariableSlot(_) | AssignTarget::ElementList { .. } => 0,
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

/// An operation on two values.
#[derive(Debug, Clone, Copy)]
enum PairOperation {
    ComputeArithmetic(ArithmeticOperator),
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
        } => Some((
            PairOperation::ComputeArithmetic(*arithmetic_operator),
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

/// An instruction's operands, in order.
pub fn list_operands(
    code_instruction: CodeInstruction,
) -> [Option<ValueOperand>; JOINED_PART_COUNT] {
    let (first_operand, second_operand) = match code_instruction {
        CodeInstruction::JoinParts { part_items, .. } => {
            return part_items.map(PartOperand::find_operand);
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
        | CodeInstruction::CastValue { source_operand, .. }
        | CodeInstruction::WriteGlobal { source_operand, .. }
        | CodeInstruction::NotValue { source_operand, .. } => (Some(source_operand), None),
        CodeInstruction::JumpIfValue {
            condition_operand, ..
        } => (Some(condition_operand), None),
        CodeInstruction::EchoValue { echo_operand } => (Some(echo_operand), None),
        CodeInstruction::StopUnmatched { subject_operand } => (Some(subject_operand), None),
        CodeInstruction::PassArgument {
            argument_operand, ..
        } => (Some(argument_operand), None),
        CodeInstruction::ReturnValue { return_operand }
        | CodeInstruction::ReturnFromFile { return_operand } => (Some(return_operand), None),
        CodeInstruction::EvalCode { code_operand, .. } => (Some(code_operand), None),
        CodeInstruction::IncludePath { path_operand, .. } => (Some(path_operand), None),
        CodeInstruction::ReadConstant { name_operand, .. } => (Some(name_operand), None),
        CodeInstruction::ReadByName { name_operand, .. }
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
/// [`list_operands`] lists them) replaced.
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
            | CodeInstruction::CastValue { source_operand, .. }
            | CodeInstruction::WriteGlobal { source_operand, .. }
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
            CodeInstruction::ReturnValue { return_operand }
            | CodeInstruction::ReturnFromFile { return_operand },
            0,
        ) => Some(return_operand),
        (CodeInstruction::EvalCode { code_operand, .. }, 0) => Some(code_operand),
        (CodeInstruction::IncludePath { path_operand, .. }, 0) => Some(path_operand),
        (CodeInstruction::ReadConstant { name_operand, .. }, 0) => Some(name_operand),
        (
            CodeInstruction::ReadByName { name_operand, .. }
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

#[cfg(test)]
mod script_bytecode_tests {
    use super::{CodeInstruction, ValueOperand, compile_bytecode};
    use crate::script_program::ScriptConstant;
    use crate::script_reader::read_script_source;
    use crate::value_rules::{ArithmeticOperator, StepDirection};

    /// The small calls of `every_feature.php` are copied into its loop.
    #[test]
    fn inlines_small_calls() {
        let mut script_program = read_script_source(
            include_bytes!("../../../comparison/same_output/every_feature.php"),
            "every_feature.php",
        )
        .expect("valid");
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
    /// function that reads a variable before giving it a value, calls
    /// another or loops, runs as a call.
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
        // read_unset() reads a variable with no value, and call_other()
        // makes a call: both stay calls. count_up()'s loop is copied.
        let call_count = instruction_items
            .iter()
            .filter(|code_instruction| {
                matches!(code_instruction, CodeInstruction::StartCall { .. })
            })
            .count();
        assert_eq!(call_count, 2, "{instruction_items:?}");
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
