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
    Array,
    Object,
}

/// `#[\Deprecated]` on a function, method or class constant: using it
/// raises a deprecation with these details.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeprecationNote {
    pub note_message: Option<Box<str>>,
    pub since_text: Option<Box<str>>,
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
    /// `$this`, which PHP passes to a `&$x` parameter without a complaint
    /// (the parameter gets the object, not a reference to `$this`).
    ThisObject,
}

/// One `[...]` step of an element path: `[]` (append) or `[key]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DimensionKey {
    Append,
    Key(Operand),
}

/// Which class a `Class::member` or `new Class` refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassReference {
    /// A class by its full name (`name_index` in the constant pool).
    Named(u32),
    /// `self`: the class the code is written in.
    SelfClass,
    /// `parent`: its parent class.
    ParentClass,
    /// `static`: the class the method was called on (late static binding).
    StaticClass,
    /// `$className` or `$object`, known when the code runs.
    Dynamic(Operand),
    /// `new class { ... }`: an anonymous class (index in `class_items`),
    /// declared the first time it is used.
    Anonymous(u32),
}

/// A member name: written in the source, or computed (`$obj->$name`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberNameOperand {
    Constant(u32),
    Dynamic(Operand),
}

/// Where an element path starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathRoot {
    /// A variable: `$a[...]`.
    Variable(u32),
    /// An object property: `$obj->p[...]`, or `$obj->p` itself.
    Property {
        object_operand: Operand,
        property_name: MemberNameOperand,
    },
    /// A static property: `A::$p[...]`, or `A::$p` itself.
    StaticProperty {
        class_reference: ClassReference,
        property_name_index: u32,
    },
    /// A static property named at run time: `A::$$name[...]`,
    /// `A::${expr}`.
    DynamicStaticProperty {
        class_reference: ClassReference,
        name_operand: Operand,
    },
}

/// A place to write to: `$a['x'][0][]`, `$obj->items[]`, `A::$cache['k']`.
/// Writing creates the arrays on the way (a null value becomes an array).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementPath {
    pub path_root: PathRoot,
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
    /// The object in `$a->b->c = 1` (the `$a->b` part): no "undefined"
    /// warnings, and a magic `__get` is called without `__isset`.
    Write,
    /// The last element of `isset($a['x'])`: as `Quiet`, but an
    /// `ArrayAccess` object is only asked `offsetExists()`, and gives true
    /// or null. Only [`Instruction::FetchDimension`] uses it.
    IssetCheck,
    /// The last element of `empty($a['x'])`: as `Quiet`, but an
    /// `ArrayAccess` object is asked `offsetExists()`, then `offsetGet()`
    /// only when that is true. Only [`Instruction::FetchDimension`] uses
    /// it.
    EmptyCheck,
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
    /// The result of a call (`$a = &f()`): the reference a function that
    /// returns by reference gave back; any other value, with the notice
    /// "Only variables should be assigned by reference".
    CallResult(u32),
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
    /// Marks the constant just declared as `#[\Deprecated]` (PHP 8.5):
    /// reading it raises a deprecation.
    DeprecateConstant {
        name_index: u32,
        deprecation_note: DeprecationNote,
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
    /// `container[]` fetched for a write deeper in (`$o->list[]->p = 1`):
    /// an object's `read_dimension` with no key (SimpleXML appends an
    /// element); any other container gives null.
    FetchAppendDimension {
        container_operand: Operand,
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
    /// `$$name` read: the variable whose name the operand holds ("Undefined
    /// variable" unless `is_quiet`). With `is_global_lookup`, it is
    /// `$GLOBALS[name]`: the global variable of that name, from any scope
    /// ("Undefined global variable").
    FetchVariableVariable {
        name_operand: Operand,
        is_quiet: bool,
        /// The name itself is read quietly too (`isset($$name)`).
        is_name_quiet: bool,
        is_global_lookup: bool,
        result_slot: u32,
    },
    /// `$$name = ...`: makes `variable_slot` (a hidden slot) a reference
    /// to the variable named by the operand, created if needed, so the
    /// write can go through the slot. `$GLOBALS[name] = ...` with
    /// `is_global_lookup`.
    BindVariableVariable {
        name_operand: Operand,
        is_global_lookup: bool,
        variable_slot: u32,
    },
    /// `unset($$name)`, or `unset($GLOBALS[name])` with `is_global_lookup`.
    UnsetVariableVariable {
        name_operand: Operand,
        is_global_lookup: bool,
    },
    /// `$$name = &...` (or `$GLOBALS[name] = &...` with
    /// `is_global_lookup`): binds the variable named by the operand to the
    /// reference `reference_slot` (a hidden slot) holds.
    AssignVariableReference {
        name_operand: Operand,
        is_global_lookup: bool,
        reference_slot: u32,
    },
    /// `$GLOBALS` read: a copy of the global variables, as an array (PHP
    /// 8.1+). Writing to it changes only the copy.
    FetchGlobalsArray {
        result_slot: u32,
    },
    /// Before an argument that is `$GLOBALS[name]...`: jumps to
    /// `target_index` (the code that sends it by value) when the parameter
    /// it goes to doesn't take a reference, so only a by-reference
    /// argument creates the global variable.
    JumpIfSendByValue {
        name_index: Option<u32>,
        target_index: u32,
    },
    /// `eval($code)`: compiles the code and runs it with the current
    /// variables; its `return` value (else null) goes to `result_slot`.
    Eval {
        code_operand: Operand,
        result_slot: u32,
    },
    /// The end of a `foreach` (also reached by `break`): the iterator is
    /// released, so an object it holds can be destroyed.
    ForeachFree {
        iterator_index: u32,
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
    /// Declares a class at run time.
    DeclareClass {
        class_index: u32,
    },
    /// `new Class`: creates the object and prepares the constructor call
    /// (the arguments follow, then `DoCall`; without a constructor they
    /// are evaluated and dropped). The object goes to `result_slot`.
    NewObject {
        class_reference: ClassReference,
        result_slot: u32,
    },
    /// `$this`.
    FetchThis {
        result_slot: u32,
    },
    /// `$object->method(...)`: prepares the call.
    InitMethodCall {
        object_operand: Operand,
        method_name: MemberNameOperand,
    },
    /// `Class::method(...)`, `parent::method(...)`: prepares the call.
    InitStaticCall {
        class_reference: ClassReference,
        method_name: MemberNameOperand,
    },
    /// `$object->property`, read.
    FetchProperty {
        object_operand: Operand,
        property_name: MemberNameOperand,
        fetch_mode: FetchMode,
        result_slot: u32,
    },
    /// `isset($object->property)` (calls `__isset` for magic properties).
    IssetProperty {
        object_operand: Operand,
        property_name: MemberNameOperand,
        result_slot: u32,
    },
    /// `Class::$property`, read.
    FetchStaticProperty {
        class_reference: ClassReference,
        property_name_index: u32,
        fetch_mode: FetchMode,
        result_slot: u32,
    },
    /// `Class::$$name` and `Class::${expr}`, read: the property's name is
    /// the operand's value.
    FetchDynamicStaticProperty {
        class_reference: ClassReference,
        name_operand: Operand,
        fetch_mode: FetchMode,
        result_slot: u32,
    },
    /// `Class::CONSTANT`.
    FetchClassConstant {
        class_reference: ClassReference,
        constant_name_index: u32,
        result_slot: u32,
    },
    /// `static::class`, `$object::class`: the class name, known at run
    /// time.
    FetchClassName {
        class_reference: ClassReference,
        result_slot: u32,
    },
    /// `value instanceof Class`.
    InstanceOf {
        value_operand: Operand,
        class_reference: ClassReference,
        result_slot: u32,
    },
    /// `clone $object`, or `clone($object, ['p' => v])` (PHP 8.5), which
    /// then sets those properties on the copy.
    CloneObject {
        value_operand: Operand,
        with_operand: Option<Operand>,
        result_slot: u32,
    },
    /// `?->`: when the value is null, the result is null and the rest of
    /// the chain is skipped.
    JumpIfNull {
        value_operand: Operand,
        result_slot: u32,
        end_index: u32,
        /// Inside `isset()` or `??`: an undefined variable doesn't warn.
        is_quiet: bool,
    },
    /// No arm of a `match` matched: throws `UnhandledMatchError`.
    ThrowUnhandledMatch {
        value_operand: Operand,
    },
    /// `parent::$name::get()` or `parent::$name::set($value)` in a
    /// property hook: prepares the call to the parent's hook (or to the
    /// stored value when the parent has none).
    InitParentHookCall {
        property_name_index: u32,
        is_set: bool,
    },
    /// `function () use (...) {}` or `fn () => ...`: creates a `Closure`
    /// object (with `$this` and the class scope, unless `is_static`).
    MakeClosure {
        function_index: u32,
        capture_items: Vec<CaptureInfo>,
        is_static: bool,
        /// An arrow function: capturing an undefined variable is silent.
        is_arrow: bool,
        result_slot: u32,
    },
    /// `$callable(...)`: prepares a call through a value (a closure, a
    /// function name, `[$object, 'method']`, an invokable object).
    InitDynamicCall {
        callee_operand: Operand,
    },
    /// `f(...)`, `$o->m(...)`: turns the call being prepared into a
    /// `Closure` instead of making it.
    MakeCallableClosure {
        result_slot: u32,
    },
    /// `$callable(...)`: the value as a closure (a closure stays itself).
    MakeCallableValue {
        callee_operand: Operand,
        result_slot: u32,
    },
    /// `isset($this)`.
    IssetThis {
        result_slot: u32,
    },
    /// `__FUNCTION__` or `__METHOD__` in a closure: its name.
    FetchClosureName {
        result_slot: u32,
    },
    /// `throw $value`.
    Throw {
        value_operand: Operand,
    },
    /// `yield`, `yield $value`, `yield $key => $value`: the generator
    /// stops here; the value sent in when it resumes goes to
    /// `result_slot`.
    Yield {
        key_operand: Option<Operand>,
        value_operand: Option<Operand>,
        result_slot: u32,
    },
    /// `yield from $source`: the generator yields what the array,
    /// iterator or generator gives; the inner generator's return value
    /// goes to `result_slot`.
    YieldFrom {
        source_operand: Operand,
        result_slot: u32,
    },
    /// The start of a `catch` clause: when the exception being handled is
    /// an instance of one of the classes, it is stored in the variable
    /// (if any) and the clause runs; otherwise go to `next_index`.
    CatchException {
        class_name_index_items: Vec<u32>,
        variable_slot: Option<u32>,
        next_index: u32,
    },
    /// After the last `catch` clause: no clause matched, so the exception
    /// goes on.
    Rethrow,
    /// Leaves a `try` (or `catch`) block through its `finally` block: run
    /// it, then go to `target_index` (`break`, `continue`, or the end of
    /// the statement).
    JumpViaFinally {
        region_index: u32,
        target_index: u32,
    },
    /// `return` inside a `try` (or `catch`) block with a `finally` block:
    /// run it first.
    ReturnViaFinally {
        region_index: u32,
        value_operand: Option<Operand>,
    },
    /// Before a call to `assert()`: when `zend.assertions` is 0 or -1,
    /// the call (and its arguments) is skipped and the result is true
    /// (php-src's `ZEND_ASSERT_CHECK`).
    AssertCheck {
        result_slot: u32,
        end_index: u32,
    },
    /// `return $variable;` in a function that returns by reference.
    ReturnReference {
        reference_source: ReferenceSource,
    },
    /// The end of a `finally` block: carry on with what was pending (an
    /// exception, a `return` or a jump).
    FinallyEnd {
        region_index: u32,
    },
    /// Frees a temporary whose value isn't used (`new A;` as a
    /// statement), so an object in it is released right away.
    ReleaseTemporary {
        temporary_slot: u32,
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
    /// Run a built-in function's Rust handler (number `native_index` in
    /// the engine's list) on the frame's parameters, and return its
    /// result. Only the engine puts this into a built-in function's body.
    CallNative {
        native_index: u32,
    },
}

/// `public`, `protected` or `private`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberVisibility {
    Public,
    Protected,
    Private,
}

/// A class constant: `const NAME = value;`.
#[derive(Debug, Clone, PartialEq)]
pub struct ClassConstantInfo {
    pub constant_name: Box<[u8]>,
    pub visibility: MemberVisibility,
    pub is_final: bool,
    /// A typed class constant (PHP 8.3): `const int X = 1;`.
    pub constant_type: Option<TypeDecl>,
    /// `#[\Deprecated]`: reading it raises a deprecation.
    pub deprecation_note: Option<DeprecationNote>,
    /// A function (in `function_items`) that computes the value, run the
    /// first time the constant is read. For an enum case, the backing
    /// value (none for a case of a pure enum).
    pub initializer_index: Option<u32>,
    /// An enum `case` rather than a `const`.
    pub is_enum_case: bool,
    pub declared_line: u32,
    pub attribute_items: Vec<AttributeInfo>,
}

/// An attribute on a declaration: `#[Route('/home', name: 'home')]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttributeInfo {
    /// The class name, resolved as a class name is.
    pub attribute_name: Box<[u8]>,
    /// Each argument's name; `None` for a positional one.
    pub argument_name_items: Vec<Option<Box<[u8]>>>,
    /// A function (in `function_items`) that computes the arguments'
    /// values as a list, in the declaration's class scope; `None` without
    /// arguments.
    pub arguments_index: Option<u32>,
    pub line_number: u32,
}

/// A property declaration.
#[derive(Debug, Clone, PartialEq)]
pub struct ClassPropertyInfo {
    pub property_name: Box<[u8]>,
    pub visibility: MemberVisibility,
    pub is_static: bool,
    /// A function that computes the default value; `None` means null
    /// (or, for a typed property, that it starts uninitialized).
    pub initializer_index: Option<u32>,
    /// The declared type (`public int $x`).
    pub property_type: Option<TypeDecl>,
    pub is_readonly: bool,
    /// Asymmetric visibility (PHP 8.4): `public private(set) $x`.
    pub set_visibility: Option<MemberVisibility>,
    /// `#[\Override]` (PHP 8.5): a parent or interface property of that
    /// name must exist.
    pub has_override_attribute: bool,
    /// PHP 8.4 property hooks: `{ get => ...; set { ... } }`.
    pub get_hook: Option<PropertyHookInfo>,
    pub set_hook: Option<PropertyHookInfo>,
    /// A hooked property whose hooks never use `$this->name`: it has no
    /// storage.
    pub is_virtual: bool,
    pub is_final: bool,
    pub is_abstract: bool,
    /// The `/** ... */` comment before it (`ReflectionProperty::getDocComment()`).
    pub doc_comment: Option<Box<[u8]>>,
    /// Declared by a promoted constructor parameter.
    pub is_promoted: bool,
    pub attribute_items: Vec<AttributeInfo>,
}

/// A property hook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyHookInfo {
    /// The compiled hook (named `$name::get` or `$name::set`).
    pub function_index: u32,
    pub is_abstract: bool,
    pub is_final: bool,
}

/// A method declaration.
#[derive(Debug, Clone, PartialEq)]
pub struct ClassMethodInfo {
    pub method_name: Box<[u8]>,
    /// The compiled method, in `function_items`.
    pub function_index: u32,
    pub visibility: MemberVisibility,
    pub is_static: bool,
    pub is_abstract: bool,
    pub is_final: bool,
    /// `#[\Override]`: the method must override another.
    pub has_override_attribute: bool,
}

/// A class, an interface, a trait or an enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassFlavor {
    Class,
    Interface,
    Trait,
    Enum,
}

/// The backing type of an enum: `enum Suit: string`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnumBacking {
    Int,
    String,
}

/// `use A, B { ... }` in a class body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitUseInfo {
    /// The full names of the traits.
    pub trait_name_items: Vec<Box<[u8]>>,
    pub rule_items: Vec<TraitRule>,
}

/// A conflict resolution rule inside `use A, B { ... }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TraitRule {
    /// `A::f insteadof B, C;`: `f` comes from `A`, not from the others.
    Exclude {
        trait_name: Box<[u8]>,
        method_name: Box<[u8]>,
        excluded_trait_items: Vec<Box<[u8]>>,
    },
    /// `[A::]f as [visibility] [g];`: `f` is also added as `g`, or (with
    /// no new name) gets another visibility.
    Alias {
        trait_name: Option<Box<[u8]>>,
        method_name: Box<[u8]>,
        alias_name: Option<Box<[u8]>>,
        alias_visibility: Option<MemberVisibility>,
        /// `as final` (PHP 8.3).
        is_final: bool,
    },
}

/// A compiled class declaration.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledClass {
    /// The full name, with its namespace.
    pub class_name: Box<[u8]>,
    pub declared_line: u32,
    pub class_flavor: ClassFlavor,
    pub is_abstract: bool,
    pub is_final: bool,
    /// `#[AllowDynamicProperties]`: creating undeclared properties isn't
    /// deprecated.
    pub allows_dynamic_properties: bool,
    pub parent_name: Option<Box<[u8]>>,
    /// Interfaces it implements (or, for an interface, extends).
    pub interface_name_items: Vec<Box<[u8]>>,
    pub constant_items: Vec<ClassConstantInfo>,
    pub property_items: Vec<ClassPropertyInfo>,
    pub method_items: Vec<ClassMethodInfo>,
    pub trait_use_items: Vec<TraitUseInfo>,
    /// For a backed enum, its backing type.
    pub enum_backing: Option<EnumBacking>,
    /// An anonymous class: `class_name` is then `class@anonymous` (or
    /// `Parent@anonymous`), and the VM adds where it was declared.
    pub is_anonymous: bool,
    /// `readonly class`: every property is readonly.
    pub is_readonly: bool,
    /// The line of its closing `}` (`ReflectionClass::getEndLine()`).
    pub end_line: u32,
    /// The `/** ... */` comment before it.
    pub doc_comment: Option<Box<[u8]>>,
    pub attribute_items: Vec<AttributeInfo>,
}

/// A function parameter.
#[derive(Debug, Clone, PartialEq)]
pub struct ParameterInfo {
    /// The name without the `$`.
    pub parameter_name: Box<[u8]>,
    pub variable_slot: u32,
    pub is_by_reference: bool,
    /// A built-in function's "prefer reference" parameter
    /// (`array_multisort()`): a variable is passed by reference, any other
    /// value by value. Only extension stubs declare one, with
    /// `#[\PreferReference]`.
    pub is_prefer_reference: bool,
    /// `#[\SensitiveParameter]`: stack traces show the argument as a
    /// `SensitiveParameterValue` object instead of its value.
    pub is_sensitive: bool,
    pub is_variadic: bool,
    /// Has a default value (or is treated as optional).
    pub is_optional: bool,
    pub line_number: u32,
    /// The declared type (`int $x`).
    pub parameter_type: Option<TypeDecl>,
    /// The default value as PHP writes it in "Declaration of ... must be
    /// compatible" errors: `1`, `'text'`, `null`, `[]`, `PHP_EOL`, ...
    pub default_text: Option<Box<str>>,
    /// A default php-src keeps as a constant expression, written back as
    /// `zend_ast_export()` does (`new \Foo(1)`), for
    /// `ReflectionParameter::__toString()`.
    pub default_export_text: Option<Box<str>>,
    /// A function (in `function_items`) that computes the default value
    /// on its own, for `ReflectionParameter::getDefaultValue()`; calls fill
    /// defaults with the function's own opening code.
    pub default_initializer_index: Option<u32>,
    /// The default is a constant: its name as PHP gives it
    /// (`ReflectionParameter::getDefaultValueConstantName()`), `PHP_EOL`
    /// or `self::LIMIT`.
    pub default_constant_name: Option<Box<[u8]>>,
    /// A promoted constructor parameter (`public int $x`).
    pub is_promoted: bool,
    pub attribute_items: Vec<AttributeInfo>,
}

/// A declared type: `int`, `?A`, `A|B|null`, `(A&B)|null`, ...
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TypeDecl {
    /// The built-in types it allows ([`TypeDecl::NULL_MASK`], ...).
    pub type_mask: u32,
    /// The classes it allows, in declaration order.
    pub class_items: Vec<ClassTypeItem>,
}

/// A class in a type: a name (`self` and `parent` stay as written, in
/// lowercase, and are resolved when the code runs), or an intersection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClassTypeItem {
    Named(Box<[u8]>),
    Intersection(Vec<Box<[u8]>>),
}

impl TypeDecl {
    pub const NULL_MASK: u32 = 1;
    pub const FALSE_MASK: u32 = 1 << 1;
    pub const TRUE_MASK: u32 = 1 << 2;
    pub const BOOL_MASK: u32 = Self::FALSE_MASK | Self::TRUE_MASK;
    pub const INT_MASK: u32 = 1 << 3;
    pub const FLOAT_MASK: u32 = 1 << 4;
    pub const STRING_MASK: u32 = 1 << 5;
    pub const ARRAY_MASK: u32 = 1 << 6;
    pub const OBJECT_MASK: u32 = 1 << 7;
    pub const CALLABLE_MASK: u32 = 1 << 8;
    pub const STATIC_MASK: u32 = 1 << 9;
    pub const VOID_MASK: u32 = 1 << 10;
    pub const NEVER_MASK: u32 = 1 << 11;
    /// Set only by `mixed` itself, so `mixed` differs from the union of
    /// every type (which a parameter may not narrow it to).
    pub const MIXED_FLAG: u32 = 1 << 12;
    /// `mixed`: every value.
    pub const MIXED_MASK: u32 = Self::MIXED_FLAG
        | Self::NULL_MASK
        | Self::BOOL_MASK
        | Self::INT_MASK
        | Self::FLOAT_MASK
        | Self::STRING_MASK
        | Self::ARRAY_MASK
        | Self::OBJECT_MASK;

    /// Whether `null` is allowed.
    pub fn allows_null(&self) -> bool {
        self.type_mask & Self::NULL_MASK != 0
    }

    /// The type as PHP's messages write it (php-src's
    /// `zend_type_to_string`): classes first, then the built-in types in a
    /// fixed order; `?T` for a single type and null. `resolve_name` turns
    /// `self` and `parent` into class names.
    pub fn format_type(&self, resolve_name: &dyn Fn(&[u8]) -> String) -> String {
        if self.type_mask == Self::MIXED_MASK && self.class_items.is_empty() {
            return "mixed".to_string();
        }
        let mut part_items: Vec<String> = Vec::new();
        let has_union = self.class_items.len() > 1
            || (self.type_mask & !Self::NULL_MASK != 0 && !self.class_items.is_empty());
        for class_item in &self.class_items {
            part_items.push(match class_item {
                ClassTypeItem::Named(class_name) => resolve_name(class_name),
                ClassTypeItem::Intersection(name_items) => {
                    let joined_text = name_items
                        .iter()
                        .map(|class_name| resolve_name(class_name))
                        .collect::<Vec<_>>()
                        .join("&");
                    if has_union || self.allows_null() {
                        format!("({joined_text})")
                    } else {
                        joined_text
                    }
                }
            });
        }
        for (type_bit, type_word) in [
            (Self::STATIC_MASK, "static"),
            (Self::CALLABLE_MASK, "callable"),
            (Self::OBJECT_MASK, "object"),
            (Self::ARRAY_MASK, "array"),
            (Self::STRING_MASK, "string"),
            (Self::INT_MASK, "int"),
            (Self::FLOAT_MASK, "float"),
        ] {
            if self.type_mask & type_bit != 0 {
                part_items.push(type_word.to_string());
            }
        }
        match self.type_mask & Self::BOOL_MASK {
            Self::BOOL_MASK => part_items.push("bool".to_string()),
            Self::FALSE_MASK => part_items.push("false".to_string()),
            Self::TRUE_MASK => part_items.push("true".to_string()),
            _ => {}
        }
        if self.type_mask & Self::VOID_MASK != 0 {
            part_items.push("void".to_string());
        }
        if self.type_mask & Self::NEVER_MASK != 0 {
            part_items.push("never".to_string());
        }
        if self.allows_null() {
            let has_intersection = self
                .class_items
                .iter()
                .any(|class_item| matches!(class_item, ClassTypeItem::Intersection(_)));
            if part_items.is_empty() {
                return "null".to_string();
            }
            if part_items.len() == 1 && !has_intersection {
                return format!("?{}", part_items[0]);
            }
            part_items.push("null".to_string());
        }
        part_items.join("|")
    }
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
    /// The function computes a class constant or a property's default
    /// value; it doesn't appear in stack traces.
    pub is_initializer: bool,
    /// A closure or an arrow function.
    pub is_closure: bool,
    /// For a closure: the name of the function it is written in, for its
    /// own name (`{closure:A::m():3}`). `None` when that is known only
    /// when the code runs (the file, or an enclosing closure).
    pub closure_scope_label: Option<Box<[u8]>>,
    /// The function uses `$this` (a closure using `$this` can't be
    /// unbound from its object).
    pub uses_this: bool,
    /// The function's `try` statements, in the order they start (so an
    /// inner one comes after the ones around it).
    pub try_region_items: Vec<TryRegion>,
    /// The declared return type.
    pub return_type: Option<TypeDecl>,
    /// A built-in method's return type is tentative (PHP 8.1+, a stub's
    /// `@tentative-return-type`): an override without a compatible one
    /// gets a deprecation instead of an error, the type isn't checked when
    /// the method returns, and reflection shows it as
    /// `getTentativeReturnType()`.
    pub has_tentative_return_type: bool,
    /// Compiled in a file with `declare(strict_types=1)`: the calls this
    /// function makes, and its return values, are checked strictly.
    pub is_strict: bool,
    /// The body uses `yield`: a call makes a `Generator`.
    pub is_generator: bool,
    /// `function &f()`: `return $variable;` returns a reference to it.
    pub returns_reference: bool,
    /// `#[\Deprecated]`: calling it raises a deprecation.
    pub deprecation_note: Option<DeprecationNote>,
    /// `#[\NoDiscard]`: ignoring the result warns (with this message).
    pub no_discard_note: Option<Box<str>>,
    /// A built-in function or method, declared by an extension's stub:
    /// messages and stack traces show where it was called from, not the
    /// stub.
    pub is_internal: bool,
    /// The line of its closing `}` (or, for an arrow function, of its
    /// end): `ReflectionFunction::getEndLine()`.
    pub end_line: u32,
    /// The `/** ... */` comment before it.
    pub doc_comment: Option<Box<[u8]>>,
    pub attribute_items: Vec<AttributeInfo>,
    /// The attributes of the `const` statements in its body, by the
    /// constant's full name (`ReflectionConstant::getAttributes()`).
    pub constant_attribute_items: Vec<(Box<[u8]>, Vec<AttributeInfo>)>,
    /// [`CompiledFunction::read_release_table`], made the first time.
    /// Not saved in a unit file: it is made from the instructions.
    pub release_table_cache: ReleaseTableCache,
}

/// What a function's [`CompiledFunction::read_release_table`] made: data
/// derived from the instructions, shared by every request that runs the
/// function. Two caches are always equal (only the instructions count).
#[derive(Debug, Clone, Default)]
pub struct ReleaseTableCache(std::sync::OnceLock<std::sync::Arc<[Box<[u32]>]>>);

impl PartialEq for ReleaseTableCache {
    fn eq(&self, _other_cache: &Self) -> bool {
        true
    }
}

impl CompiledFunction {
    /// For each instruction, the temporaries it reads for the last time:
    /// the engine empties them once it has run, as php-src frees a
    /// `TMP_VAR` when it is used (see [`build_release_table`]). Made the
    /// first time it is asked for, then shared.
    pub fn read_release_table(&self) -> std::sync::Arc<[Box<[u32]>]> {
        self.release_table_cache
            .0
            .get_or_init(|| build_release_table(self))
            .clone()
    }
}

/// For each instruction of a function, the temporaries it is the only
/// reader of. A temporary read at one place is dead once that read ran,
/// unless the read is in a loop that doesn't set the temporary again (it
/// is then read on every turn), or the instruction also stores its result
/// there.
fn build_release_table(compiled_function: &CompiledFunction) -> std::sync::Arc<[Box<[u32]>]> {
    let instruction_items = &compiled_function.instruction_items;
    let temporary_count = compiled_function.temporary_count as usize;
    let mut read_count_items = vec![0u32; temporary_count];
    let mut reader_index_items = vec![0usize; temporary_count];
    for (instruction_index, instruction_item) in instruction_items.iter().enumerate() {
        instruction_item.visit_read_temporaries(&mut |temporary_slot| {
            if let Some(read_count) = read_count_items.get_mut(temporary_slot as usize) {
                *read_count += 1;
                reader_index_items[temporary_slot as usize] = instruction_index;
            }
        });
    }
    // The loops: each jump back to an earlier instruction.
    let mut loop_range_items: Vec<(usize, usize, std::collections::HashSet<u32>)> = Vec::new();
    for (instruction_index, instruction_item) in instruction_items.iter().enumerate() {
        instruction_item.visit_jump_targets(&mut |target_index| {
            let loop_start = target_index as usize;
            if loop_start <= instruction_index {
                let written_slot_set = instruction_items[loop_start..=instruction_index]
                    .iter()
                    .filter_map(Instruction::find_result_slot)
                    .collect();
                loop_range_items.push((loop_start, instruction_index, written_slot_set));
            }
        });
    }
    let mut release_items: Vec<Vec<u32>> = vec![Vec::new(); instruction_items.len()];
    for temporary_slot in 0..temporary_count {
        if read_count_items[temporary_slot] != 1 {
            continue;
        }
        let reader_index = reader_index_items[temporary_slot];
        match &instruction_items[reader_index] {
            // The value a `foreach` walks lives until the loop ends (php-src
            // keeps it in the loop's variable until `FE_FREE`): it goes at
            // the end the loop reaches when it runs out. A `break` or
            // `return` leaves it to the end of the function, as before
            // (php-src runs `finally` blocks first).
            Instruction::ForeachStart { iterator_index, .. }
            | Instruction::ForeachStartReference { iterator_index, .. } => {
                for loop_instruction in instruction_items.iter() {
                    if let Instruction::ForeachNext {
                        iterator_index: next_iterator,
                        end_index,
                        ..
                    } = loop_instruction
                        && next_iterator == iterator_index
                        && matches!(
                            instruction_items.get(*end_index as usize),
                            Some(Instruction::ForeachFree { iterator_index: freed_index })
                                if freed_index == iterator_index
                        )
                    {
                        release_items[*end_index as usize].push(temporary_slot as u32);
                    }
                }
                continue;
            }
            // A delegate generator keeps what it walks itself.
            Instruction::YieldFrom { .. } => continue,
            reader_instruction
                if reader_instruction.find_result_slot() == Some(temporary_slot as u32) =>
            {
                continue;
            }
            _ => {}
        }
        let is_loop_invariant =
            loop_range_items
                .iter()
                .any(|(loop_start, loop_end, written_slot_set)| {
                    *loop_start <= reader_index
                        && reader_index <= *loop_end
                        && !written_slot_set.contains(&(temporary_slot as u32))
                });
        if !is_loop_invariant {
            release_items[reader_index].push(temporary_slot as u32);
        }
    }
    release_items
        .into_iter()
        .map(Vec::into_boxed_slice)
        .collect()
}

/// A `try` statement, by instruction index. Its body runs from
/// `try_start` to `try_end`, its `catch` clauses from `try_end` to
/// `catch_end`, and its `finally` block (if any) from `finally_start` to
/// the `FinallyEnd` instruction at `finally_end`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TryRegion {
    pub try_start: u32,
    pub try_end: u32,
    pub catch_end: u32,
    /// Where the `catch` clauses start; none when there are no `catch`
    /// clauses.
    pub catch_start: Option<u32>,
    pub finally_start: Option<u32>,
    pub finally_end: Option<u32>,
}

/// A variable a closure captures: `use ($x)` or `use (&$x)`, or a variable
/// an arrow function uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureInfo {
    /// The variable in the code that creates the closure.
    pub source_slot: u32,
    /// The variable inside the closure.
    pub target_slot: u32,
    pub is_by_reference: bool,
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
    /// Every function declared in the file, at any depth (methods and
    /// initializers of class members too).
    pub function_items: Vec<CompiledFunction>,
    /// Every class declared in the file.
    pub class_items: Vec<CompiledClass>,
    /// Classes declared before the script starts (indexes into
    /// `class_items`): top-level classes whose parent and interfaces are
    /// declared before them in the same file, or have none.
    pub early_class_items: Vec<u32>,
    /// Top-level functions, declared before the script starts, so they
    /// can be called before their declaration (indexes into
    /// `function_items`).
    pub early_function_items: Vec<u32>,
    pub compile_diagnostic_items: Vec<CompileDiagnostic>,
}

impl Instruction {
    /// Calls `slot_visitor` with every temporary the instruction reads
    /// (operands, path roots and keys, reference sources, and the
    /// temporaries it updates in place). Every variant is listed, so a new
    /// instruction can't be forgotten: the engine releases a temporary
    /// after its last read only when it knows all of them.
    pub fn visit_read_temporaries(&self, slot_visitor: &mut dyn FnMut(u32)) {
        match self {
            Instruction::Echo { value_operand }
            | Instruction::Print { value_operand, .. }
            | Instruction::Assign { value_operand, .. }
            | Instruction::CompoundAssign { value_operand, .. }
            | Instruction::Unary { value_operand, .. }
            | Instruction::Cast { value_operand, .. }
            | Instruction::Copy { value_operand, .. }
            | Instruction::ToBool { value_operand, .. }
            | Instruction::CoalesceJump { value_operand, .. }
            | Instruction::IssetValue { value_operand, .. }
            | Instruction::EmptyValue { value_operand, .. }
            | Instruction::DeclareConstant { value_operand, .. }
            | Instruction::SendValue { value_operand, .. }
            | Instruction::SendSpread { value_operand, .. }
            | Instruction::InitializeStatic { value_operand, .. }
            | Instruction::ForeachStart { value_operand, .. }
            | Instruction::JumpIfNull { value_operand, .. }
            | Instruction::ThrowUnhandledMatch { value_operand }
            | Instruction::Throw { value_operand } => {
                visit_operand_temporary(*value_operand, slot_visitor)
            }
            Instruction::JumpIfFalse {
                condition_operand, ..
            }
            | Instruction::JumpIfTrue {
                condition_operand, ..
            } => visit_operand_temporary(*condition_operand, slot_visitor),
            Instruction::Binary {
                left_operand,
                right_operand,
                ..
            } => {
                visit_operand_temporary(*left_operand, slot_visitor);
                visit_operand_temporary(*right_operand, slot_visitor);
            }
            Instruction::FetchDimension {
                container_operand,
                key_operand,
                ..
            } => {
                visit_operand_temporary(*container_operand, slot_visitor);
                visit_operand_temporary(*key_operand, slot_visitor);
            }
            Instruction::FetchAppendDimension {
                container_operand, ..
            } => visit_operand_temporary(*container_operand, slot_visitor),
            Instruction::AssignPath {
                element_path,
                value_operand,
                ..
            }
            | Instruction::CompoundAssignPath {
                element_path,
                value_operand,
                ..
            } => {
                visit_path_temporaries(element_path, slot_visitor);
                visit_operand_temporary(*value_operand, slot_visitor);
            }
            Instruction::StepPath { element_path, .. }
            | Instruction::UnsetPath { element_path }
            | Instruction::SendPath { element_path, .. } => {
                visit_path_temporaries(element_path, slot_visitor)
            }
            Instruction::AssignReference {
                store_target,
                reference_source,
            } => {
                if let StoreTarget::Path(element_path) = store_target {
                    visit_path_temporaries(element_path, slot_visitor);
                }
                visit_source_temporaries(reference_source, slot_visitor);
            }
            Instruction::AddArrayElement {
                array_slot,
                key_operand,
                value_operand,
            } => {
                slot_visitor(*array_slot);
                if let Some(key_operand) = key_operand {
                    visit_operand_temporary(*key_operand, slot_visitor);
                }
                visit_operand_temporary(*value_operand, slot_visitor);
            }
            Instruction::AddArrayReference {
                array_slot,
                key_operand,
                reference_source,
            } => {
                slot_visitor(*array_slot);
                if let Some(key_operand) = key_operand {
                    visit_operand_temporary(*key_operand, slot_visitor);
                }
                visit_source_temporaries(reference_source, slot_visitor);
            }
            Instruction::AddArraySpread {
                array_slot,
                value_operand,
            } => {
                slot_visitor(*array_slot);
                visit_operand_temporary(*value_operand, slot_visitor);
            }
            Instruction::ForeachStartReference {
                reference_source, ..
            }
            | Instruction::ReturnReference { reference_source } => {
                visit_source_temporaries(reference_source, slot_visitor)
            }
            Instruction::FetchVariableVariable { name_operand, .. }
            | Instruction::BindVariableVariable { name_operand, .. }
            | Instruction::UnsetVariableVariable { name_operand, .. } => {
                visit_operand_temporary(*name_operand, slot_visitor)
            }
            Instruction::AssignVariableReference {
                name_operand,
                reference_slot,
                ..
            } => {
                visit_operand_temporary(*name_operand, slot_visitor);
                // A hidden slot: counted as a read in case it is a
                // temporary.
                slot_visitor(*reference_slot);
            }
            Instruction::Eval { code_operand, .. } => {
                visit_operand_temporary(*code_operand, slot_visitor)
            }
            Instruction::BuildString { part_items, .. } => {
                for part_operand in part_items {
                    visit_operand_temporary(*part_operand, slot_visitor);
                }
            }
            Instruction::Include { path_operand, .. } => {
                visit_operand_temporary(*path_operand, slot_visitor)
            }
            Instruction::NewObject {
                class_reference, ..
            }
            | Instruction::FetchStaticProperty {
                class_reference, ..
            }
            | Instruction::FetchClassConstant {
                class_reference, ..
            }
            | Instruction::FetchClassName {
                class_reference, ..
            } => visit_class_temporary(class_reference, slot_visitor),
            Instruction::FetchDynamicStaticProperty {
                class_reference,
                name_operand,
                ..
            } => {
                visit_class_temporary(class_reference, slot_visitor);
                visit_operand_temporary(*name_operand, slot_visitor);
            }
            Instruction::InitMethodCall {
                object_operand,
                method_name,
            } => {
                visit_operand_temporary(*object_operand, slot_visitor);
                visit_member_temporary(method_name, slot_visitor);
            }
            Instruction::InitStaticCall {
                class_reference,
                method_name,
            } => {
                visit_class_temporary(class_reference, slot_visitor);
                visit_member_temporary(method_name, slot_visitor);
            }
            Instruction::FetchProperty {
                object_operand,
                property_name,
                ..
            }
            | Instruction::IssetProperty {
                object_operand,
                property_name,
                ..
            } => {
                visit_operand_temporary(*object_operand, slot_visitor);
                visit_member_temporary(property_name, slot_visitor);
            }
            Instruction::InstanceOf {
                value_operand,
                class_reference,
                ..
            } => {
                visit_operand_temporary(*value_operand, slot_visitor);
                visit_class_temporary(class_reference, slot_visitor);
            }
            Instruction::CloneObject {
                value_operand,
                with_operand,
                ..
            } => {
                visit_operand_temporary(*value_operand, slot_visitor);
                if let Some(with_operand) = with_operand {
                    visit_operand_temporary(*with_operand, slot_visitor);
                }
            }
            Instruction::InitDynamicCall { callee_operand }
            | Instruction::MakeCallableValue { callee_operand, .. } => {
                visit_operand_temporary(*callee_operand, slot_visitor)
            }
            Instruction::Yield {
                key_operand,
                value_operand,
                ..
            } => {
                if let Some(key_operand) = key_operand {
                    visit_operand_temporary(*key_operand, slot_visitor);
                }
                if let Some(value_operand) = value_operand {
                    visit_operand_temporary(*value_operand, slot_visitor);
                }
            }
            Instruction::YieldFrom { source_operand, .. } => {
                visit_operand_temporary(*source_operand, slot_visitor)
            }
            Instruction::ReturnViaFinally { value_operand, .. }
            | Instruction::Exit { value_operand }
            | Instruction::Return { value_operand } => {
                if let Some(value_operand) = value_operand {
                    visit_operand_temporary(*value_operand, slot_visitor);
                }
            }
            Instruction::ReleaseTemporary { temporary_slot } => slot_visitor(*temporary_slot),
            Instruction::CoalesceAssignJump { .. }
            | Instruction::FetchGlobalsArray { .. }
            | Instruction::JumpIfSendByValue { .. }
            | Instruction::StepVariable { .. }
            | Instruction::Jump { .. }
            | Instruction::IssetVariable { .. }
            | Instruction::EmptyVariable { .. }
            | Instruction::UnsetVariable { .. }
            | Instruction::FetchConstant { .. }
            | Instruction::DeprecateConstant { .. }
            | Instruction::DeclareFunction { .. }
            | Instruction::InitCall { .. }
            | Instruction::SendVariable { .. }
            | Instruction::DoCall { .. }
            | Instruction::JumpIfArgumentPassed { .. }
            | Instruction::BindStatic { .. }
            | Instruction::BindGlobal { .. }
            | Instruction::InitArray { .. }
            | Instruction::ForeachNext { .. }
            | Instruction::ForeachFree { .. }
            | Instruction::FetchUnitPath { .. }
            | Instruction::DeclareClass { .. }
            | Instruction::FetchThis { .. }
            | Instruction::InitParentHookCall { .. }
            | Instruction::MakeClosure { .. }
            | Instruction::MakeCallableClosure { .. }
            | Instruction::IssetThis { .. }
            | Instruction::FetchClosureName { .. }
            | Instruction::CatchException { .. }
            | Instruction::Rethrow
            | Instruction::JumpViaFinally { .. }
            | Instruction::AssertCheck { .. }
            | Instruction::FinallyEnd { .. }
            | Instruction::BeginSilence
            | Instruction::EndSilence
            | Instruction::CallNative { .. } => {}
        }
    }

    /// The temporary the instruction stores its result in, if it has one
    /// (best effort: only used to see which temporaries a loop sets).
    pub fn find_result_slot(&self) -> Option<u32> {
        match self {
            Instruction::Print { result_slot, .. }
            | Instruction::Binary { result_slot, .. }
            | Instruction::Unary { result_slot, .. }
            | Instruction::Cast { result_slot, .. }
            | Instruction::Copy { result_slot, .. }
            | Instruction::ToBool { result_slot, .. }
            | Instruction::CoalesceJump { result_slot, .. }
            | Instruction::IssetVariable { result_slot, .. }
            | Instruction::IssetValue { result_slot, .. }
            | Instruction::EmptyVariable { result_slot, .. }
            | Instruction::EmptyValue { result_slot, .. }
            | Instruction::FetchConstant { result_slot, .. }
            | Instruction::FetchDimension { result_slot, .. }
            | Instruction::FetchAppendDimension { result_slot, .. }
            | Instruction::InitArray { result_slot }
            | Instruction::FetchVariableVariable { result_slot, .. }
            | Instruction::FetchGlobalsArray { result_slot }
            | Instruction::Eval { result_slot, .. }
            | Instruction::FetchUnitPath { result_slot, .. }
            | Instruction::BuildString { result_slot, .. }
            | Instruction::Include { result_slot, .. }
            | Instruction::NewObject { result_slot, .. }
            | Instruction::FetchThis { result_slot }
            | Instruction::FetchProperty { result_slot, .. }
            | Instruction::IssetProperty { result_slot, .. }
            | Instruction::FetchStaticProperty { result_slot, .. }
            | Instruction::FetchDynamicStaticProperty { result_slot, .. }
            | Instruction::FetchClassConstant { result_slot, .. }
            | Instruction::FetchClassName { result_slot, .. }
            | Instruction::InstanceOf { result_slot, .. }
            | Instruction::CloneObject { result_slot, .. }
            | Instruction::JumpIfNull { result_slot, .. }
            | Instruction::MakeClosure { result_slot, .. }
            | Instruction::MakeCallableClosure { result_slot }
            | Instruction::MakeCallableValue { result_slot, .. }
            | Instruction::IssetThis { result_slot }
            | Instruction::FetchClosureName { result_slot }
            | Instruction::Yield { result_slot, .. }
            | Instruction::YieldFrom { result_slot, .. }
            | Instruction::AssertCheck { result_slot, .. } => Some(*result_slot),
            Instruction::Assign { result_slot, .. }
            | Instruction::CompoundAssign { result_slot, .. }
            | Instruction::CoalesceAssignJump { result_slot, .. }
            | Instruction::StepVariable { result_slot, .. }
            | Instruction::DoCall { result_slot }
            | Instruction::AssignPath { result_slot, .. }
            | Instruction::CompoundAssignPath { result_slot, .. }
            | Instruction::StepPath { result_slot, .. } => *result_slot,
            _ => None,
        }
    }

    /// Calls `target_visitor` with each instruction this one may jump to.
    /// Every variant is listed.
    pub fn visit_jump_targets(&self, target_visitor: &mut dyn FnMut(u32)) {
        match self {
            Instruction::Jump { target_index }
            | Instruction::JumpIfFalse { target_index, .. }
            | Instruction::JumpIfTrue { target_index, .. }
            | Instruction::JumpIfArgumentPassed { target_index, .. }
            | Instruction::JumpIfSendByValue { target_index, .. }
            | Instruction::JumpViaFinally { target_index, .. } => target_visitor(*target_index),
            Instruction::CoalesceAssignJump { end_index, .. }
            | Instruction::CoalesceJump { end_index, .. }
            | Instruction::BindStatic { end_index, .. }
            | Instruction::ForeachStart { end_index, .. }
            | Instruction::ForeachStartReference { end_index, .. }
            | Instruction::ForeachNext { end_index, .. }
            | Instruction::JumpIfNull { end_index, .. }
            | Instruction::AssertCheck { end_index, .. } => target_visitor(*end_index),
            Instruction::CatchException { next_index, .. } => target_visitor(*next_index),
            Instruction::Echo { .. }
            | Instruction::Print { .. }
            | Instruction::Assign { .. }
            | Instruction::CompoundAssign { .. }
            | Instruction::StepVariable { .. }
            | Instruction::Binary { .. }
            | Instruction::Unary { .. }
            | Instruction::Cast { .. }
            | Instruction::Copy { .. }
            | Instruction::ToBool { .. }
            | Instruction::IssetVariable { .. }
            | Instruction::IssetValue { .. }
            | Instruction::EmptyVariable { .. }
            | Instruction::EmptyValue { .. }
            | Instruction::UnsetVariable { .. }
            | Instruction::FetchConstant { .. }
            | Instruction::DeclareConstant { .. }
            | Instruction::DeprecateConstant { .. }
            | Instruction::DeclareFunction { .. }
            | Instruction::InitCall { .. }
            | Instruction::SendValue { .. }
            | Instruction::SendVariable { .. }
            | Instruction::SendSpread { .. }
            | Instruction::DoCall { .. }
            | Instruction::InitializeStatic { .. }
            | Instruction::BindGlobal { .. }
            | Instruction::FetchDimension { .. }
            | Instruction::FetchAppendDimension { .. }
            | Instruction::AssignPath { .. }
            | Instruction::CompoundAssignPath { .. }
            | Instruction::StepPath { .. }
            | Instruction::UnsetPath { .. }
            | Instruction::AssignReference { .. }
            | Instruction::SendPath { .. }
            | Instruction::InitArray { .. }
            | Instruction::AddArrayElement { .. }
            | Instruction::AddArrayReference { .. }
            | Instruction::AddArraySpread { .. }
            | Instruction::FetchVariableVariable { .. }
            | Instruction::BindVariableVariable { .. }
            | Instruction::UnsetVariableVariable { .. }
            | Instruction::AssignVariableReference { .. }
            | Instruction::FetchGlobalsArray { .. }
            | Instruction::Eval { .. }
            | Instruction::ForeachFree { .. }
            | Instruction::FetchUnitPath { .. }
            | Instruction::BuildString { .. }
            | Instruction::Include { .. }
            | Instruction::DeclareClass { .. }
            | Instruction::NewObject { .. }
            | Instruction::FetchThis { .. }
            | Instruction::InitMethodCall { .. }
            | Instruction::InitStaticCall { .. }
            | Instruction::FetchProperty { .. }
            | Instruction::IssetProperty { .. }
            | Instruction::FetchStaticProperty { .. }
            | Instruction::FetchDynamicStaticProperty { .. }
            | Instruction::FetchClassConstant { .. }
            | Instruction::FetchClassName { .. }
            | Instruction::InstanceOf { .. }
            | Instruction::CloneObject { .. }
            | Instruction::ThrowUnhandledMatch { .. }
            | Instruction::InitParentHookCall { .. }
            | Instruction::MakeClosure { .. }
            | Instruction::InitDynamicCall { .. }
            | Instruction::MakeCallableClosure { .. }
            | Instruction::MakeCallableValue { .. }
            | Instruction::IssetThis { .. }
            | Instruction::FetchClosureName { .. }
            | Instruction::Throw { .. }
            | Instruction::Yield { .. }
            | Instruction::YieldFrom { .. }
            | Instruction::Rethrow
            | Instruction::ReturnViaFinally { .. }
            | Instruction::ReturnReference { .. }
            | Instruction::FinallyEnd { .. }
            | Instruction::ReleaseTemporary { .. }
            | Instruction::BeginSilence
            | Instruction::EndSilence
            | Instruction::Exit { .. }
            | Instruction::Return { .. }
            | Instruction::CallNative { .. } => {}
        }
    }
}

fn visit_operand_temporary(operand: Operand, slot_visitor: &mut dyn FnMut(u32)) {
    if let Operand::Temporary(temporary_slot) = operand {
        slot_visitor(temporary_slot);
    }
}

fn visit_class_temporary(class_reference: &ClassReference, slot_visitor: &mut dyn FnMut(u32)) {
    if let ClassReference::Dynamic(operand) = class_reference {
        visit_operand_temporary(*operand, slot_visitor);
    }
}

fn visit_member_temporary(member_name: &MemberNameOperand, slot_visitor: &mut dyn FnMut(u32)) {
    if let MemberNameOperand::Dynamic(operand) = member_name {
        visit_operand_temporary(*operand, slot_visitor);
    }
}

fn visit_path_temporaries(element_path: &ElementPath, slot_visitor: &mut dyn FnMut(u32)) {
    match &element_path.path_root {
        PathRoot::Variable(_) => {}
        PathRoot::Property {
            object_operand,
            property_name,
        } => {
            visit_operand_temporary(*object_operand, slot_visitor);
            visit_member_temporary(property_name, slot_visitor);
        }
        PathRoot::StaticProperty {
            class_reference, ..
        } => visit_class_temporary(class_reference, slot_visitor),
        PathRoot::DynamicStaticProperty {
            class_reference,
            name_operand,
        } => {
            visit_class_temporary(class_reference, slot_visitor);
            visit_operand_temporary(*name_operand, slot_visitor);
        }
    }
    for dimension_item in &element_path.dimension_items {
        if let DimensionKey::Key(operand) = dimension_item {
            visit_operand_temporary(*operand, slot_visitor);
        }
    }
}

fn visit_source_temporaries(reference_source: &ReferenceSource, slot_visitor: &mut dyn FnMut(u32)) {
    match reference_source {
        ReferenceSource::Variable(_) => {}
        ReferenceSource::Path(element_path) => visit_path_temporaries(element_path, slot_visitor),
        ReferenceSource::Temporary(temporary_slot)
        | ReferenceSource::CallResult(temporary_slot) => slot_visitor(*temporary_slot),
    }
}
