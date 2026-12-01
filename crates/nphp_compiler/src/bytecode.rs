//! The bytecode: what the compiler produces and the VM runs.
//!
//! A compiled function is a flat list of [`Instruction`]s. Each one reads
//! a few operands and writes at most one result:
//!
//! - **variables** (`$name`) live in numbered slots, one per name used in
//!   the function, like php-src's "compiled variables";
//! - **temporaries** hold intermediate results (`$a + $b` before it is
//!   echoed), also in numbered slots;
//! - **constants** are literals from the source, in a per-function pool.
//!
//! Jumps name the index of the instruction to go to.
//!
//! Bytecode is plain data: no reference-counted values, no pointers, no
//! per-request state. It can be shared between threads and, later, saved
//! to a file and loaded again (a bytecode cache, like OPcache).

/// A literal in the constant pool. Strings are bytes, as in PHP.
#[derive(Debug, Clone, PartialEq)]
pub enum ConstantValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(Box<[u8]>),
}

/// Where an instruction reads a value from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operand {
    /// A variable slot. Reading an unset variable gives null and the
    /// warning "Undefined variable $name".
    Variable(u32),
    /// A temporary slot.
    Temporary(u32),
    /// An entry in the constant pool.
    Constant(u32),
}

/// A binary operator the VM computes on two values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOperator {
    Add,
    Subtract,
    Multiply,
    Divide,
    Modulo,
    Power,
    Concat,
    ShiftLeft,
    ShiftRight,
    BitAnd,
    BitOr,
    BitXor,
    LogicalXor,
    Equal,
    NotEqual,
    Identical,
    NotIdentical,
    Less,
    LessEqual,
    Spaceship,
}

impl BinaryOperator {
    /// The operator as PHP spells it in "Unsupported operand types: array
    /// + int".
    pub fn get_operator_symbol(self) -> &'static str {
        match self {
            BinaryOperator::Add => "+",
            BinaryOperator::Subtract => "-",
            BinaryOperator::Multiply => "*",
            BinaryOperator::Divide => "/",
            BinaryOperator::Modulo => "%",
            BinaryOperator::Power => "**",
            BinaryOperator::Concat => ".",
            BinaryOperator::ShiftLeft => "<<",
            BinaryOperator::ShiftRight => ">>",
            BinaryOperator::BitAnd => "&",
            BinaryOperator::BitOr => "|",
            BinaryOperator::BitXor => "^",
            BinaryOperator::LogicalXor => "xor",
            BinaryOperator::Equal => "==",
            BinaryOperator::NotEqual => "!=",
            BinaryOperator::Identical => "===",
            BinaryOperator::NotIdentical => "!==",
            BinaryOperator::Less => "<",
            BinaryOperator::LessEqual => "<=",
            BinaryOperator::Spaceship => "<=>",
        }
    }
}

/// A unary operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOperator {
    /// `!`
    BoolNot,
    /// `~`
    BitNot,
    /// `-` (PHP computes it as `* -1`)
    Negate,
    /// `+` (PHP computes it as `* 1`)
    Identity,
}

/// A cast, `(int) $x` and friends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CastTarget {
    Bool,
    Int,
    Float,
    String,
}

/// `++` or `--`, before or after.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepKind {
    PreIncrement,
    PreDecrement,
    PostIncrement,
    PostDecrement,
}

/// Where a value passed to a function came from. Passing something that
/// isn't a variable to a `&$x` parameter is an error for most expressions,
/// but only a notice for the result of a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueSource {
    Expression,
    CallResult,
}

/// One `[...]` step of an element path: `[]` (append) or `[key]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DimensionKey {
    Append,
    Key(Operand),
}

/// A place inside a variable: `$a['x'][0][]`. Writing to it creates the
/// arrays on the way (`$a` null becomes an array).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementPath {
    pub variable_slot: u32,
    pub dimension_items: Vec<DimensionKey>,
}

/// How [`Instruction::FetchDimension`] reports problems.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchMode {
    /// `$a['x']`: "Undefined array key" and friends are warnings.
    Read,
    /// `isset($a['x'])`, `$a['x'] ?? ...`: no warnings at all.
    Quiet,
    /// `[$x, $y] = $value`: as `Read`, but a non-array value gives "Cannot
    /// use int as array" (null is silent).
    Destructure,
}

/// Where a reference comes from, for `=&`, `[&$x]` and `foreach` by
/// reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReferenceSource {
    Variable(u32),
    Path(ElementPath),
    /// A temporary that already holds a reference (from `foreach`), or a
    /// value to wrap in a new reference.
    Temporary(u32),
}

/// Where a value is stored: a variable or a place inside one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreTarget {
    Variable(u32),
    Path(ElementPath),
}

/// Which of the four include statements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncludeKind {
    Include,
    IncludeOnce,
    Require,
    RequireOnce,
}

impl IncludeKind {
    /// The keyword, as messages and stack traces spell it.
    pub fn get_keyword_text(self) -> &'static str {
        match self {
            IncludeKind::Include => "include",
            IncludeKind::IncludeOnce => "include_once",
            IncludeKind::Require => "require",
            IncludeKind::RequireOnce => "require_once",
        }
    }
}

/// One instruction.
#[derive(Debug, Clone, PartialEq)]
pub enum Instruction {
    /// `echo`: print a value as a string.
    Echo {
        value_operand: Operand,
    },
    /// `print`: print a value; the result is int 1.
    Print {
        value_operand: Operand,
        result_slot: u32,
    },
    /// `$variable = value`; the result (if any) is the assigned value.
    Assign {
        variable_slot: u32,
        value_operand: Operand,
        result_slot: Option<u32>,
    },
    /// `$variable op= value`.
    CompoundAssign {
        binary_operator: BinaryOperator,
        variable_slot: u32,
        value_operand: Operand,
        result_slot: Option<u32>,
    },
    /// `$variable ??= value` when `$variable` is null or unset; jumps to
    /// `end_index` (with the current value as result) otherwise.
    CoalesceAssignJump {
        variable_slot: u32,
        result_slot: Option<u32>,
        end_index: u32,
    },
    /// `++$x`, `$x--`, ...
    StepVariable {
        step_kind: StepKind,
        variable_slot: u32,
        result_slot: Option<u32>,
    },
    /// `left op right`.
    Binary {
        binary_operator: BinaryOperator,
        left_operand: Operand,
        right_operand: Operand,
        result_slot: u32,
    },
    /// `op value`.
    Unary {
        unary_operator: UnaryOperator,
        value_operand: Operand,
        result_slot: u32,
    },
    /// `(type) value`.
    Cast {
        cast_target: CastTarget,
        value_operand: Operand,
        result_slot: u32,
    },
    /// Copy a value into a temporary (used to merge the branches of
    /// `?:`, `&&`, ...).
    Copy {
        value_operand: Operand,
        result_slot: u32,
    },
    /// Read a value as a bool into a temporary.
    ToBool {
        value_operand: Operand,
        result_slot: u32,
    },
    Jump {
        target_index: u32,
    },
    JumpIfFalse {
        condition_operand: Operand,
        target_index: u32,
    },
    JumpIfTrue {
        condition_operand: Operand,
        target_index: u32,
    },
    /// `left ?? right`: if `value_operand` (read without "undefined"
    /// warnings) is set and not null, store it and jump to `end_index`.
    CoalesceJump {
        value_operand: Operand,
        result_slot: u32,
        end_index: u32,
    },
    /// `isset($variable)`.
    IssetVariable {
        variable_slot: u32,
        result_slot: u32,
    },
    /// `isset(value)` for a value read quietly (an element): not null.
    IssetValue {
        value_operand: Operand,
        result_slot: u32,
    },
    /// `empty($variable)`, without "undefined" warnings.
    EmptyVariable {
        variable_slot: u32,
        result_slot: u32,
    },
    /// `empty(expression)`.
    EmptyValue {
        value_operand: Operand,
        result_slot: u32,
    },
    /// `unset($variable)`.
    UnsetVariable {
        variable_slot: u32,
    },
    /// A constant by name, resolved when the script runs (`PHP_EOL`).
    /// An unqualified name inside a namespace has a global fallback:
    /// `FOO` in `namespace A` is `A\FOO`, else `FOO`.
    FetchConstant {
        name_index: u32,
        fallback_index: Option<u32>,
        result_slot: u32,
    },
    /// `const NAME = value;` at the top level of a file (`name_index`
    /// holds the full name, with its namespace).
    DeclareConstant {
        name_index: u32,
        value_operand: Operand,
    },
    /// Declares a function at run time (a function inside an `if` or
    /// another function); top-level ones are declared before the script
    /// starts (see [`CompiledScript::early_function_items`]).
    DeclareFunction {
        function_index: u32,
    },
    /// Starts a call: finds the function by name (`name_index` holds the
    /// name as written; function names are case-insensitive) and prepares
    /// its arguments. "Call to undefined function" is thrown here, before
    /// the arguments are evaluated, as in PHP.
    ///
    /// An unqualified call inside a namespace has a global fallback:
    /// `strlen()` in `namespace A` is `A\strlen()`, else `strlen()`.
    InitCall {
        name_index: u32,
        fallback_index: Option<u32>,
    },
    /// Passes a value to the call being prepared, by position or, with
    /// `name_index`, by name.
    SendValue {
        value_operand: Operand,
        value_source: ValueSource,
        name_index: Option<u32>,
    },
    /// Passes a variable: by reference when the parameter is `&$x`,
    /// else its current value.
    SendVariable {
        variable_slot: u32,
        name_index: Option<u32>,
    },
    /// `...$array`: passes every element (string keys by name). When the
    /// array is a plain variable (`source_slot`), elements going to `&$p`
    /// parameters are passed by reference.
    SendSpread {
        value_operand: Operand,
        source_slot: Option<u32>,
    },
    /// Calls the prepared function.
    DoCall {
        result_slot: Option<u32>,
    },
    /// In a function's opening code: jumps to `target_index` when the
    /// parameter was passed, skipping the code that computes its default.
    JumpIfArgumentPassed {
        parameter_index: u32,
        target_index: u32,
    },
    /// `static $x = ...;`: binds `$x` to the function's static cell, and
    /// jumps to `end_index` when the cell already exists (the initializer
    /// runs only the first time).
    BindStatic {
        variable_slot: u32,
        static_index: u32,
        end_index: u32,
    },
    /// Creates the static cell with its first value and binds `$x` to it.
    InitializeStatic {
        variable_slot: u32,
        static_index: u32,
        value_operand: Operand,
    },
    /// `global $x;`: binds `$x` to the global variable of that name.
    BindGlobal {
        variable_slot: u32,
        name_index: u32,
    },
    /// `container[key]`, read.
    FetchDimension {
        container_operand: Operand,
        key_operand: Operand,
        fetch_mode: FetchMode,
        result_slot: u32,
    },
    /// `$a['x'][] = value`; the result is the stored value.
    AssignPath {
        element_path: ElementPath,
        value_operand: Operand,
        result_slot: Option<u32>,
    },
    /// `$a['x'] op= value`.
    CompoundAssignPath {
        binary_operator: BinaryOperator,
        element_path: ElementPath,
        value_operand: Operand,
        result_slot: Option<u32>,
    },
    /// `$a['x']++` and friends.
    StepPath {
        step_kind: StepKind,
        element_path: ElementPath,
        result_slot: Option<u32>,
    },
    /// `unset($a['x'])`.
    UnsetPath {
        element_path: ElementPath,
    },
    /// `target = &source`: binds the target to the source's reference
    /// cell (making one if needed).
    AssignReference {
        store_target: StoreTarget,
        reference_source: ReferenceSource,
    },
    /// Passes `$a['x']` to a call: by reference for a `&$p` parameter,
    /// else its value.
    SendPath {
        element_path: ElementPath,
        name_index: Option<u32>,
    },
    /// Starts an array literal: an empty array in a temporary.
    InitArray {
        result_slot: u32,
    },
    /// Adds `key => value` (or `value` with the next key) to an array
    /// literal.
    AddArrayElement {
        array_slot: u32,
        key_operand: Option<Operand>,
        value_operand: Operand,
    },
    /// Adds `key => &source` to an array literal.
    AddArrayReference {
        array_slot: u32,
        key_operand: Option<Operand>,
        reference_source: ReferenceSource,
    },
    /// `...$values` inside an array literal.
    AddArraySpread {
        array_slot: u32,
        value_operand: Operand,
    },
    /// Starts `foreach` over a value: iterates over that value (later
    /// changes to the variable don't affect the loop). A value that isn't
    /// an array warns and jumps to `end_index`.
    ForeachStart {
        value_operand: Operand,
        iterator_index: u32,
        end_index: u32,
    },
    /// Starts `foreach` by reference: iterates over the live array in the
    /// source, so elements added during the loop are visited too.
    ForeachStartReference {
        reference_source: ReferenceSource,
        iterator_index: u32,
        end_index: u32,
    },
    /// Moves to the next element: its value (or a reference to it) goes to
    /// `value_slot`, its key to `key_slot`; jumps to `end_index` after the
    /// last one.
    ForeachNext {
        iterator_index: u32,
        value_slot: u32,
        key_slot: Option<u32>,
        end_index: u32,
    },
    /// `__FILE__` (or `__DIR__` with `is_directory`): the path the unit was
    /// loaded from. Paths are never stored in bytecode, so a compiled unit
    /// can run from another folder.
    FetchUnitPath {
        is_directory: bool,
        result_slot: u32,
    },
    /// Joins the parts of an interpolated string (`"a $b c"`). Each part
    /// is already a string: expressions are converted right after they are
    /// evaluated, as PHP's rope instructions do.
    BuildString {
        part_items: Vec<Operand>,
        result_slot: u32,
    },
    /// `include 'file.php'` and friends: compiles the file (a separate
    /// unit) and runs it with the current variables; the result is its
    /// `return` value, 1 without one, `true` for an `_once` file already
    /// included, or `false` when an `include` fails.
    Include {
        include_kind: IncludeKind,
        path_operand: Operand,
        result_slot: u32,
    },
    /// Stop warnings from being shown (`@expr`) until the matching
    /// [`Instruction::EndSilence`].
    BeginSilence,
    EndSilence,
    /// `exit` / `die`, with an optional status or message.
    Exit {
        value_operand: Option<Operand>,
    },
    /// Leave the function (the end of a script).
    Return {
        value_operand: Option<Operand>,
    },
}

/// A function parameter.
#[derive(Debug, Clone, PartialEq)]
pub struct ParameterInfo {
    /// The name without the `$`.
    pub parameter_name: Box<[u8]>,
    pub variable_slot: u32,
    pub is_by_reference: bool,
    pub is_variadic: bool,
    /// Has a default value (or is treated as optional).
    pub is_optional: bool,
    pub line_number: u32,
}

/// A compiled function, or the top level of a file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CompiledFunction {
    /// The name as declared; empty for the top level of a file.
    pub function_name: Box<[u8]>,
    pub parameter_items: Vec<ParameterInfo>,
    /// The line of the `function` keyword.
    pub declared_line: u32,
    pub instruction_items: Vec<Instruction>,
    /// The source line of each instruction, for messages.
    pub line_number_items: Vec<u32>,
    pub constant_items: Vec<ConstantValue>,
    /// The name of each variable slot, without the `$`.
    pub variable_name_items: Vec<Box<[u8]>>,
    pub temporary_count: u32,
    /// How many `static $x` declarations the function has.
    pub static_count: u32,
    /// How many `foreach` loops the function has (each needs an
    /// iterator).
    pub iterator_count: u32,
}

/// A warning or deprecation found while compiling, shown before the
/// script runs (for example "Optional parameter $a declared before
/// required parameter $b is implicitly treated as a required parameter").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileDiagnostic {
    pub is_deprecation: bool,
    pub diagnostic_message: String,
    pub line_number: u32,
}

/// A compiled file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CompiledScript {
    pub main_function: CompiledFunction,
    /// Every function declared in the file, at any depth.
    pub function_items: Vec<CompiledFunction>,
    /// Top-level functions, declared before the script starts, so they
    /// can be called before their declaration (indexes into
    /// `function_items`).
    pub early_function_items: Vec<u32>,
    pub compile_diagnostic_items: Vec<CompileDiagnostic>,
}
