//! A script after the front end has read and checked it, with every file
//! it includes: what interpreter mode runs and what compiler mode turns
//! into machine code.
//!
//! A value can be of several types ([`ScriptConstant`] lists them), and
//! every variable has a fixed place (a slot) in its scope: the script's
//! own variables, shared by every file (an included file sees the
//! variables of the file that includes it), or a function's.

use alloc::boxed::Box;
use alloc::collections::BTreeSet;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::array_blocks::ArrayValue;
use crate::scope_names::ScopeNames;
use crate::source_files::FileCheck;
use crate::source_lexer::SourceNotice;
use crate::value_rules::{
    ArithmeticOperator, CastKind, ComparisonOperator, FindKind, ScopeUse, StepDirection,
    is_integer_range,
};

/// A map by name: a hash map in nphp, an ordered map in the runtime's
/// piece for code from `eval`, which has no standard library.
#[cfg(not(nphp_runtime))]
pub type NameMap<Key, Value> =
    std::collections::HashMap<Key, Value, crate::name_hasher::NameHashBuilder>;
#[cfg(nphp_runtime)]
pub type NameMap<Key, Value> = alloc::collections::BTreeMap<Key, Value>;

/// The script and every file it includes.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptProgram {
    /// The files; the script itself is the first.
    pub file_items: Vec<ScriptFile>,
    /// The variables' names of the script's own scope, by slot.
    pub variable_names: Rc<ScopeNames>,
    /// Every function a call or a declaration names, by the index a
    /// [`ScriptExpression::CallFunction`] gives.
    pub function_items: Vec<ScriptFunction>,
    /// Whether the script's own scope finds variables by name (`$$name`),
    /// so its variables' names are kept while it runs.
    pub finds_variables_by_name: bool,
    /// Which of its variables can lose their values.
    pub unset_scope: UnsetScope,
    /// Whether code that arrives while the script runs can declare
    /// functions (`eval`), so a call to a function no file declares is
    /// a call by its name, which finds such a function.
    pub uses_eval: bool,
    /// For code that arrives while the script runs: the variables of the
    /// scope that runs it which the code can read or change, by slot;
    /// `None` for all of them (it finds variables by name).
    pub shared_slot_items: Option<Vec<u32>>,
    /// The slot, in the script's own scope, of each variable
    /// `$GLOBALS['name']` names in the script, by the index
    /// [`ScriptExpression::GlobalName`] gives.
    pub global_slot_items: Vec<u32>,
    /// Whether the program has `$GLOBALS`: a call to one of its functions
    /// may then read or change the script's own variables.
    pub uses_globals: bool,
    /// Whether it writes an element of a variable found by name: a value
    /// read by name is then let go of as soon as it is used, or the array
    /// would be copied when it is written.
    pub changes_named_items: bool,
    /// Whether it is code that arrives while the script runs: its own
    /// scope is that of whatever runs it.
    pub is_arriving_code: bool,
}

/// A function a call or a declaration names.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptFunction {
    /// The name as the first declaration, or the first call, writes it.
    pub function_name: String,
    /// What a declaration gives; `None` when no file declares it, so a
    /// call to it stops the script.
    pub function_body: Option<FunctionBody>,
    /// Whether the code calls it by this name: code that arrives while
    /// the script runs often only declares functions.
    pub is_called: bool,
    /// Whether a call of it by this name has `...<value>`, which finds it
    /// when it runs.
    pub is_spread_called: bool,
}

/// A declared function: `function name($first, $second) { ... }`.
#[derive(Debug, Clone, PartialEq)]
pub struct FunctionBody {
    /// The file that declares it, by its index in `file_items` (the
    /// first, when several scopes include that file).
    pub file_index: usize,
    /// Its parameters are its first variables, in order.
    pub parameter_count: usize,
    /// Its variables' names, by slot in its own scope.
    pub variable_names: Rc<ScopeNames>,
    pub statement_list: Vec<ScriptStatement>,
    /// Whether its scope finds variables by name (`$$name`), so its
    /// variables' names are kept while it runs.
    pub finds_variables_by_name: bool,
    /// Which of its variables can lose their values.
    pub unset_scope: UnsetScope,
    /// Whether it asks for the values of its call (`func_num_args`,
    /// `func_get_arg`), so its frame keeps how many it got, and those
    /// past its parameters.
    pub keeps_argument_list: bool,
    /// The line of `...$rest`, when the variable after its parameters is
    /// that: the list of the values past them.
    pub rest_line: Option<u32>,
}

/// One file of the program, as one scope includes it: a file included
/// by the script and inside a function is read once for each, since its
/// variables are the script's in one and the function's in the other.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptFile {
    /// The file as nphp names it in messages.
    pub file_name: String,
    /// Where the file is: the folder of an `include` in it.
    pub file_path: String,
    /// The file's path with every link and `..` followed (its path when
    /// it can't be found): an `include_once` of it by another path finds
    /// it ran.
    pub canonical_path: String,
    pub statement_list: Vec<ScriptStatement>,
    /// The function whose variables the file's are, when an `include`
    /// inside that function includes it; `None` for the script's.
    pub frame_function: Option<usize>,
    /// The functions the file declares, with their lines: they exist from
    /// the moment the file's `include` runs (the script's own file's, from
    /// the start).
    pub declared_function_items: Vec<(usize, u32)>,
    /// What PHP warns about in how the file is written: given each time
    /// the file runs, before its first statement.
    pub notice_items: Vec<SourceNotice>,
    /// In interpreter mode, what says at each `include` whether the file
    /// changed since it was read; `None` for a file that is never read
    /// again (the script's own, and all of them in compiler mode).
    pub file_check: Option<RefCell<FileCheck>>,
}

impl ScriptProgram {
    /// Which variables of a scope can lose their values: a function's, or
    /// the script's own.
    #[cfg_attr(nphp_runtime, allow(dead_code))]
    pub fn find_unset_scope(&self, function_index: Option<usize>) -> &UnsetScope {
        function_index
            .and_then(|function_index| self.function_items[function_index].function_body.as_ref())
            .map_or(&self.unset_scope, |function_body| {
                &function_body.unset_scope
            })
    }
}

/// Which of the four words includes a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncludeKind {
    IncludeEach,
    IncludeOnce,
    RequireEach,
    RequireOnce,
}

impl IncludeKind {
    pub fn find_word(self) -> &'static str {
        match self {
            IncludeKind::IncludeEach => "include",
            IncludeKind::IncludeOnce => "include_once",
            IncludeKind::RequireEach => "require",
            IncludeKind::RequireOnce => "require_once",
        }
    }

    /// `require` and `require_once`: a file that can't be opened is an
    /// error.
    pub fn is_required(self) -> bool {
        matches!(self, IncludeKind::RequireEach | IncludeKind::RequireOnce)
    }

    pub fn is_once(self) -> bool {
        matches!(self, IncludeKind::IncludeOnce | IncludeKind::RequireOnce)
    }

    /// The kind's number, for compiler mode's runtime (1 to 4; 0 is
    /// `eval`).
    pub fn find_number(self) -> u64 {
        match self {
            IncludeKind::IncludeEach => 1,
            IncludeKind::IncludeOnce => 2,
            IncludeKind::RequireEach => 3,
            IncludeKind::RequireOnce => 4,
        }
    }

    #[cfg_attr(not(nphp_runtime), allow(dead_code))]
    pub fn find_kind_of(kind_number: u64) -> Option<IncludeKind> {
        [
            IncludeKind::IncludeEach,
            IncludeKind::IncludeOnce,
            IncludeKind::RequireEach,
            IncludeKind::RequireOnce,
        ]
        .into_iter()
        .find(|include_kind| include_kind.find_number() == kind_number)
    }
}

/// The variables of a scope that code in it can take the value of away
/// (`unset`), by name or not.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnsetScope {
    /// Whether it can be any of them: by its name (`unset($$name)`), or in
    /// code that arrives while the script runs.
    pub reaches_any_variable: bool,
    /// The slots of those `unset` names, in order.
    pub slot_items: BTreeSet<usize>,
    /// Whether the scope has labels, which `goto` reaches from places
    /// where fewer variables have a value.
    pub has_labels: bool,
    /// The variables of the script's own scope `unset($GLOBALS['name'])`
    /// names, in any scope: no place in the code surely has them set.
    pub outside_slots: BTreeSet<usize>,
    /// Whether `unset($GLOBALS[<value>])` can name any of them.
    pub reaches_outside: bool,
}

impl UnsetScope {
    /// Whether the code of a function can take the variable's value away.
    pub fn is_reached_outside(&self, variable_slot: usize) -> bool {
        self.reaches_outside || self.outside_slots.contains(&variable_slot)
    }

    /// Whether any variable can lose its value.
    pub fn may_unset_any(&self) -> bool {
        self.reaches_any_variable || !self.slot_items.is_empty()
    }

    /// Whether a variable that had a value may have none for sure further
    /// on.
    pub fn may_forget_any(&self) -> bool {
        self.has_labels || self.may_unset_any()
    }

    /// Whether the variable in `variable_slot` can lose its value.
    pub fn may_unset(&self, variable_slot: usize) -> bool {
        self.reaches_any_variable || self.slot_items.contains(&variable_slot)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ScriptStatement {
    /// Text outside the tags.
    PrintText(Vec<u8>),
    /// `echo <value>;`
    EchoValue {
        echo_value: ScriptExpression,
        /// The line of the value's last token, where PHP says a value
        /// can't be printed.
        line_number: u32,
    },
    /// `unset($name);`: the variable has no value any more; nothing
    /// happens when it has none.
    UnsetVariable {
        assign_target: AssignTarget,
        line_number: u32,
    },
    /// An expression whose value isn't used: `$a = 1;`, `$i++;`,
    /// `(void)find_item();`.
    EvaluateExpression(ScriptExpression),
    /// `if (...) { ... }`, its `elseif`s in order, and its `else` (empty
    /// when there is none).
    IfBranch {
        branch_items: Vec<ConditionBranch>,
        else_list: Vec<ScriptStatement>,
    },
    /// `while (condition) { ... }`.
    WhileLoop {
        condition_value: ScriptExpression,
        body_list: Vec<ScriptStatement>,
        /// The line of `while`.
        line_number: u32,
    },
    /// `do { ... } while (condition);`.
    DoLoop {
        body_list: Vec<ScriptStatement>,
        condition_value: ScriptExpression,
        /// The line of `do`.
        line_number: u32,
    },
    /// `for (<start>; <condition>; <step>) { <body> }`: each part is any
    /// number of expressions; the last condition decides, and a loop with
    /// none goes on.
    ForLoop {
        start_items: Vec<ScriptExpression>,
        condition_items: Vec<ScriptExpression>,
        step_items: Vec<ScriptExpression>,
        body_list: Vec<ScriptStatement>,
        /// The line of `for`.
        line_number: u32,
    },
    /// `foreach (<value> as <key> => <value>)`, or with no key: over the
    /// array as it was when the loop started.
    WalkArray {
        walked_value: ScriptExpression,
        value_target: AssignTarget,
        key_target: Option<AssignTarget>,
        body_list: Vec<ScriptStatement>,
        /// The line of the `foreach`.
        line_number: u32,
    },
    /// `switch (<subject>) { case <value>: ... default: ... }`: runs from
    /// the first case equal to the subject (`==`), through those after it,
    /// to a `break`.
    SwitchBranch {
        subject_value: ScriptExpression,
        case_items: Vec<SwitchCase>,
        /// The line of `switch`.
        line_number: u32,
    },
    /// `break <levels>;` (`continue` of a `switch` too): goes on after the
    /// loop or `switch` that many levels up.
    LeaveLoop { level_count: u32 },
    /// `continue <levels>;`: goes on with the next turn of the loop that
    /// many levels up.
    ContinueLoop { level_count: u32 },
    /// `<label>:`, by the label's number in its file.
    PlaceLabel(usize),
    /// `goto <label>;`.
    JumpToLabel {
        label_index: usize,
        line_number: u32,
    },
    /// `return <value>;` or `return;`: ends the call, which gives the
    /// value (`null` when there is none); at the top level of code
    /// `eval` runs, ends that code, and `eval` gives the value.
    ReturnValue {
        return_value: Option<ScriptExpression>,
        line_number: u32,
    },
}

/// A value written in the script.
#[derive(Debug, Clone, PartialEq)]
pub enum ScriptConstant {
    NullValue,
    BooleanValue(bool),
    IntegerNumber(i64),
    FloatNumber(f64),
    TextBytes(Vec<u8>),
    /// An array whose keys and values are all written in the script: made
    /// once, when its code is compiled.
    ArrayItems(ArrayValue),
}

/// `<key> => <value>` or `<value>` between `[` and `]`.
#[derive(Debug, Clone, PartialEq)]
pub struct ArrayElement {
    pub key_value: Option<ScriptExpression>,
    pub element_value: ScriptExpression,
    /// `...<value>`: the value's own elements.
    pub is_spread: bool,
    /// Where the value starts: the line PHP names.
    pub line_number: u32,
}

/// A condition and the statements it runs.
#[derive(Debug, Clone, PartialEq)]
pub struct ConditionBranch {
    pub condition_value: ScriptExpression,
    pub body_list: Vec<ScriptStatement>,
}

/// `case <value>:` or `default:`, and the statements up to the next one.
#[derive(Debug, Clone, PartialEq)]
pub struct SwitchCase {
    /// `None` for `default`.
    pub case_value: Option<ScriptExpression>,
    /// Where the value ends: the line PHP names when it compares it.
    pub line_number: u32,
    pub body_list: Vec<ScriptStatement>,
}

/// `<value>, <value> => <result>` in a `match`.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    /// Each value with the line it ends on; none for `default`.
    pub condition_items: Vec<(ScriptExpression, u32)>,
    pub arm_value: ScriptExpression,
}

/// `&&` or `||`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogicOperator {
    LogicalAnd,
    LogicalOr,
}

/// The variable an expression changes.
#[derive(Debug, Clone, PartialEq)]
pub enum AssignTarget {
    /// `$name`, by its slot.
    VariableSlot(usize),
    /// `$$name` or `${<name>}`, by the value of its name.
    NamedVariable {
        name_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `$text[key]` or a longer one (`$text[0][1]`), by the variable and
    /// its keys, in order; `None` for `[]`.
    TextOffset {
        base_target: Box<AssignTarget>,
        key_items: Vec<Option<ScriptExpression>>,
        line_number: u32,
    },
    /// `[$first, , [$second]]` or `list(...)`: what takes the elements of
    /// an array; `None` for one that is passed over.
    ElementList {
        pattern_items: Vec<Option<PatternElement>>,
    },
}

/// `<key> => <target>` or `<target>` in a list that takes an array apart.
#[derive(Debug, Clone, PartialEq)]
pub struct PatternElement {
    /// `None` when the list has no keys: the place in it is the key.
    pub key_value: Option<ScriptExpression>,
    pub element_target: AssignTarget,
    pub line_number: u32,
}

/// A string with variables in it: one of its parts, and its line.
#[derive(Debug, Clone, PartialEq)]
pub struct TemplatePart {
    pub part_value: ScriptExpression,
    pub line_number: u32,
}

/// What `<operator>=` does with the variable's value and the other one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombineOperator {
    /// `+=`, `-=`, `*=`, `/=`, `%=`, `**=`, `&=`, `|=`, `^=`, `<<=`, `>>=`.
    ComputeNumber(ArithmeticOperator),
    /// `.=`.
    JoinText,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ScriptExpression {
    ConstantValue(ScriptConstant),
    /// `[<value>, <key> => <value>]` or `array(...)`.
    ArrayLiteral {
        element_items: Vec<ArrayElement>,
        line_number: u32,
    },
    /// `__FILE__` or `__DIR__`: the full path of a file of the site, or
    /// its folder, then `added_bytes`. Interpreter mode gives
    /// `place_text`; a compiled program gives the root of the place it
    /// runs in and the part of `place_text` below the site's root (epic
    /// 16, story 1). `added_bytes` are texts written after it with `.`
    /// (`__DIR__ . '/lib'`), which the path is joined with once, when it
    /// is made.
    PlacePath {
        place_text: String,
        added_bytes: Vec<u8>,
    },
    /// Reading a variable; stops the script if it has no value yet.
    VariableRead {
        variable_slot: usize,
        line_number: u32,
    },
    /// `$$name` or `${<value>}`: the variable whose name is the value's
    /// text, in the scope that runs; stops the script if it has no value.
    VariableByName {
        name_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// The name in `$GLOBALS[<name>]`, as the name of a
    /// [`ScriptExpression::VariableByName`] and of the others by name: the
    /// variable is the script's own, whatever scope runs. `global_index`:
    /// its place in [`ScriptProgram::global_slot_items`], when the name is
    /// written in the script.
    GlobalName {
        name_value: Box<ScriptExpression>,
        global_index: Option<usize>,
    },
    /// `$GLOBALS`: a copy of the script's own variables, as an array by
    /// their names.
    ListGlobals {
        line_number: u32,
    },
    /// `compact(...)`, `extract(...)` or `get_defined_vars()`: works on
    /// the variables of the scope that runs.
    UseScope {
        scope_use: ScopeUse,
        argument_items: Vec<ScriptExpression>,
        line_number: u32,
    },
    /// `compact('first', 'second')` with only names written in the script:
    /// each with the slot of its variable.
    CompactNames {
        name_items: Vec<(String, usize)>,
        line_number: u32,
    },
    /// `$$name = <value>` or `${<name>} = <value>`: the name is worked
    /// out first, then the value; gives the value. Makes the variable when
    /// the scope has none of that name.
    AssignByName {
        name_value: Box<ScriptExpression>,
        assigned_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `$name(<values>)` or `call_user_func(<name>, <values>)`: the
    /// function the name's value names is found first, then the values
    /// are worked out, then it is called.
    CallByName {
        name_value: Box<ScriptExpression>,
        argument_items: Vec<ScriptExpression>,
        find_kind: FindKind,
        line_number: u32,
    },
    /// `function_exists(<value>)` or `is_callable(<value>)`: `true` or
    /// `false`.
    CheckFunction {
        checked_value: Box<ScriptExpression>,
        find_kind: FindKind,
        line_number: u32,
    },
    /// `func_num_args()`.
    CountArguments {
        line_number: u32,
    },
    /// `func_get_args()`.
    ListArguments {
        line_number: u32,
    },
    /// `...<value>` among the values of a call: the value's elements.
    SpreadValue {
        spread_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `[$first, $second] = <value>`: the value's elements go into the
    /// targets, in order. Gives the value.
    TakeApart {
        pattern_items: Vec<Option<PatternElement>>,
        source_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// A constant read by the name written in the script (`TAX_PERCENT`),
    /// which `define` makes while the script runs.
    ReadConstant {
        constant_name: String,
        line_number: u32,
    },
    /// `func_get_arg(<position>)`.
    ReadArgument {
        position_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `$name = <value>`, which gives the value.
    AssignVariable {
        variable_slot: usize,
        assigned_value: Box<ScriptExpression>,
        /// The variable's line, where PHP reads a value that is a
        /// variable itself.
        line_number: u32,
    },
    /// `<condition> ? <chosen> : <other>`, or, with no chosen value,
    /// `<condition> ?: <other>`, which gives the condition's own value
    /// when it is true.
    ChooseValue {
        condition_value: Box<ScriptExpression>,
        chosen_value: Option<Box<ScriptExpression>>,
        other_value: Box<ScriptExpression>,
        /// Where the condition ends.
        line_number: u32,
    },
    /// A string with variables in it (`"n{$loop_value}"`, a heredoc): its
    /// parts' texts, one after the other.
    JoinParts {
        part_items: Vec<TemplatePart>,
    },
    /// `<container>[<key>]`: an array's element or a string's character.
    ReadOffset {
        container_value: Box<ScriptExpression>,
        key_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `$list[<key>] = <value>`: the value is what is written; of a
    /// string, the character, or `null` when it has no such place.
    AssignOffset {
        assign_target: AssignTarget,
        assigned_value: Box<ScriptExpression>,
    },
    /// `<checked> ?? <other>`: the first value, or, when it is `null` or a
    /// variable with no value (no warning), the other one, worked out only
    /// then.
    FallbackValue {
        checked_value: Box<ScriptExpression>,
        other_value: Box<ScriptExpression>,
    },
    /// `$name += <value>` and the other forms that work on the variable's
    /// value: the value is worked out first, then the variable is read
    /// and given the result, which is the expression's value.
    CombineAssign {
        assign_target: AssignTarget,
        combine_operator: CombineOperator,
        right_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `$name ??= <value>`: the variable's value, or, when it has none or
    /// is `null`, the value, worked out only then and given to it.
    FillAssign {
        assign_target: AssignTarget,
        filling_value: Box<ScriptExpression>,
        /// The variable's line.
        line_number: u32,
    },
    /// `<left> + <right>`, and `-`, `*`, `/`, `%`; `-<value>` is
    /// `<value> * -1`, as in PHP.
    ArithmeticValue {
        arithmetic_operator: ArithmeticOperator,
        left_value: Box<ScriptExpression>,
        right_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `<left> . <right>`: the two values' texts, joined.
    JoinValues {
        left_value: Box<ScriptExpression>,
        right_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `<left> == <right>` and the other comparisons: `true` or `false`.
    CompareValues {
        comparison_operator: ComparisonOperator,
        left_value: Box<ScriptExpression>,
        right_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `!<value>`: `true` when the value counts as false.
    NotValue(Box<ScriptExpression>),
    /// `@<value>`: while it is worked out, only the errors that end the
    /// script are reported.
    SilencedValue(Box<ScriptExpression>),
    /// `<left> && <right>` or `<left> || <right>`: `true` or `false`; the
    /// right side is worked out only when the left one doesn't decide.
    LogicValue {
        logic_operator: LogicOperator,
        left_value: Box<ScriptExpression>,
        right_value: Box<ScriptExpression>,
    },
    /// `(int)<value>` and the other casts.
    CastValue {
        cast_kind: CastKind,
        inner_value: Box<ScriptExpression>,
        /// Where the value ends: the line PHP names.
        line_number: u32,
    },
    /// `isset(<value>, <value>)`: whether each is there and not `null`,
    /// with no warning, up to the first that isn't. Each is a variable or
    /// an offset of a value.
    CheckPresent {
        checked_items: Vec<ScriptExpression>,
    },
    /// `empty(<value>)`: whether the value is not there (no warning) or
    /// counts as false.
    CheckEmpty(Box<ScriptExpression>),
    /// `$name++` or `$name--`, which gives the value before, or
    /// `++$name` or `--$name`, which gives the new one.
    StepVariable {
        assign_target: AssignTarget,
        step_direction: StepDirection,
        gives_new_value: bool,
        line_number: u32,
    },
    /// `print <value>`: prints it, and gives 1.
    PrintValue {
        printed_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `match (<subject>) { ... }`: the result of the first arm with a
    /// value identical to the subject (`===`); stops the script when there
    /// is none.
    MatchValue {
        subject_value: Box<ScriptExpression>,
        arm_items: Vec<MatchArm>,
        /// Where the subject ends.
        line_number: u32,
    },
    /// `rand(<min>, <max>)`.
    RandomNumber {
        minimum_value: Box<ScriptExpression>,
        maximum_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `include '<name>'` with a fixed name (or `include_once`,
    /// `require`, `require_once`): runs the file, then gives the value of
    /// its `return`, or 1; `true` when it is `include_once` (or `require_once`) and it ran already.
    IncludeFile {
        file_index: usize,
        include_kind: IncludeKind,
        /// The name as written, when the file may be read again
        /// ([`ScriptFile::file_check`]).
        checked_name: Option<String>,
        line_number: u32,
    },
    /// `include <path>` with a path worked out while the script runs:
    /// the file is read and checked when the include runs, and runs in the
    /// scope that runs, as code from `eval` does.
    IncludePath {
        path_value: Box<ScriptExpression>,
        include_kind: IncludeKind,
        line_number: u32,
    },
    /// `eval(<code>)`: reads the value's text as PHP code, and runs it in
    /// the scope that runs, which gives the value of its `return`.
    EvalCode {
        code_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `name(<value>, <value>)`: a call of the program's function
    /// `function_index`, with the values worked out from left to right.
    CallFunction {
        function_index: usize,
        argument_items: Vec<ScriptExpression>,
        /// The line of the call's start, where PHP names a failed call.
        line_number: u32,
    },
}

impl ScriptExpression {
    /// Whether the expression gives `true` or `false`, whatever its
    /// values.
    pub fn gives_boolean(&self) -> bool {
        matches!(
            self,
            ScriptExpression::CompareValues { .. }
                | ScriptExpression::LogicValue { .. }
                | ScriptExpression::NotValue(_)
                | ScriptExpression::CheckPresent { .. }
                | ScriptExpression::CheckEmpty(_)
                | ScriptExpression::CastValue {
                    cast_kind: CastKind::BooleanValue,
                    ..
                }
                | ScriptExpression::ConstantValue(ScriptConstant::BooleanValue(_))
        )
    }

    /// Whether PHP works the expression out when it compiles the file:
    /// values written in it and operations on them. Gives what it knows
    /// of the value.
    pub fn find_fixed_kind(&self) -> Option<FixedKind> {
        match self {
            ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(_)) => {
                Some(FixedKind::WholeNumber)
            }
            ScriptExpression::ConstantValue(ScriptConstant::TextBytes(_)) => {
                Some(FixedKind::TextBytes)
            }
            ScriptExpression::ConstantValue(_) => Some(FixedKind::OtherValue),
            ScriptExpression::ArithmeticValue {
                arithmetic_operator,
                left_value,
                right_value,
                ..
            } => {
                let left_kind = left_value.find_fixed_kind()?;
                let right_kind = right_value.find_fixed_kind()?;
                let is_whole = left_kind == FixedKind::WholeNumber
                    && right_kind == FixedKind::WholeNumber
                    && !matches!(
                        arithmetic_operator,
                        ArithmeticOperator::DivideOperator | ArithmeticOperator::PowerOperator
                    );
                Some(if is_whole {
                    FixedKind::WholeNumber
                } else {
                    FixedKind::OtherValue
                })
            }
            ScriptExpression::JoinValues {
                left_value,
                right_value,
                ..
            } => {
                left_value.find_fixed_kind()?;
                right_value.find_fixed_kind()?;
                Some(FixedKind::TextBytes)
            }
            ScriptExpression::CompareValues {
                left_value,
                right_value,
                ..
            }
            | ScriptExpression::LogicValue {
                left_value,
                right_value,
                ..
            } => {
                left_value.find_fixed_kind()?;
                right_value.find_fixed_kind()?;
                Some(FixedKind::OtherValue)
            }
            ScriptExpression::NotValue(inner_value) => {
                inner_value.find_fixed_kind()?;
                Some(FixedKind::OtherValue)
            }
            ScriptExpression::CastValue {
                cast_kind,
                inner_value,
                ..
            } => {
                // PHP leaves the casts that warn for when the script runs.
                if let ScriptExpression::ConstantValue(ScriptConstant::FloatNumber(float_value)) =
                    **inner_value
                    && *cast_kind == CastKind::IntegerNumber
                    && !is_integer_range(float_value)
                {
                    return None;
                }
                inner_value.find_fixed_kind()?;
                Some(match cast_kind {
                    CastKind::IntegerNumber => FixedKind::WholeNumber,
                    CastKind::TextBytes => FixedKind::TextBytes,
                    _ => FixedKind::OtherValue,
                })
            }
            ScriptExpression::ReadOffset {
                container_value,
                key_value,
                ..
            } => {
                let container_kind = container_value.find_fixed_kind()?;
                key_value.find_fixed_kind()?;
                Some(match container_kind {
                    FixedKind::TextBytes => FixedKind::TextBytes,
                    _ => FixedKind::OtherValue,
                })
            }
            ScriptExpression::ArrayLiteral { element_items, .. } => {
                for array_element in element_items {
                    if array_element.is_spread {
                        return None;
                    }
                    if let Some(key_value) = &array_element.key_value {
                        key_value.find_fixed_kind()?;
                    }
                    array_element.element_value.find_fixed_kind()?;
                }
                Some(FixedKind::OtherValue)
            }
            ScriptExpression::ChooseValue {
                condition_value,
                chosen_value,
                other_value,
                ..
            } => {
                let condition_kind = condition_value.find_fixed_kind()?;
                let chosen_kind = match chosen_value {
                    Some(chosen_value) => chosen_value.find_fixed_kind()?,
                    None => condition_kind,
                };
                let other_kind = other_value.find_fixed_kind()?;
                Some(if chosen_kind == other_kind {
                    chosen_kind
                } else {
                    FixedKind::OtherValue
                })
            }
            _ => None,
        }
    }

    /// Whether PHP takes the expression as the value of a `const`: values,
    /// constants, and operations on them. Each operation is then on
    /// `line_number`, as PHP works them out where the `const` is.
    pub fn settle_constant_form(&mut self, line_number: u32) -> bool {
        if let ScriptExpression::ArithmeticValue {
            line_number: value_line,
            ..
        }
        | ScriptExpression::JoinValues {
            line_number: value_line,
            ..
        }
        | ScriptExpression::CompareValues {
            line_number: value_line,
            ..
        }
        | ScriptExpression::ReadOffset {
            line_number: value_line,
            ..
        }
        | ScriptExpression::CastValue {
            line_number: value_line,
            ..
        }
        | ScriptExpression::ChooseValue {
            line_number: value_line,
            ..
        } = self
        {
            *value_line = line_number;
        }
        match self {
            ScriptExpression::ConstantValue(_)
            | ScriptExpression::PlacePath { .. }
            | ScriptExpression::ReadConstant { .. } => true,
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
            }
            | ScriptExpression::FallbackValue {
                checked_value: left_value,
                other_value: right_value,
            }
            | ScriptExpression::ReadOffset {
                container_value: left_value,
                key_value: right_value,
                ..
            } => {
                left_value.settle_constant_form(line_number)
                    && right_value.settle_constant_form(line_number)
            }
            // PHP refuses `(array)` there only for what isn't written out.
            ScriptExpression::NotValue(inner_value)
            | ScriptExpression::CastValue { inner_value, .. } => {
                inner_value.settle_constant_form(line_number)
            }
            ScriptExpression::ArrayLiteral {
                element_items,
                line_number: value_line,
            } => {
                *value_line = line_number;
                element_items.iter_mut().all(|array_element| {
                    array_element.line_number = line_number;
                    array_element
                        .key_value
                        .as_mut()
                        .is_none_or(|key_value| key_value.settle_constant_form(line_number))
                        && array_element
                            .element_value
                            .settle_constant_form(line_number)
                })
            }
            ScriptExpression::ChooseValue {
                condition_value,
                chosen_value,
                other_value,
                ..
            } => {
                condition_value.settle_constant_form(line_number)
                    && chosen_value
                        .as_deref_mut()
                        .is_none_or(|chosen_value| chosen_value.settle_constant_form(line_number))
                    && other_value.settle_constant_form(line_number)
            }
            _ => false,
        }
    }
}

/// What is known of a value PHP works out when it compiles a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixedKind {
    WholeNumber,
    TextBytes,
    OtherValue,
}
