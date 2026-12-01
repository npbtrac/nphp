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
    FetchConstant {
        name_index: u32,
        result_slot: u32,
    },
    /// A call to a function by name (`name_index` holds the name as
    /// written; function names are case-insensitive).
    CallFunction {
        name_index: u32,
        argument_items: Vec<Operand>,
        result_slot: Option<u32>,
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

/// A compiled function, or the top level of a file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CompiledFunction {
    pub instruction_items: Vec<Instruction>,
    /// The source line of each instruction, for messages.
    pub line_number_items: Vec<u32>,
    pub constant_items: Vec<ConstantValue>,
    /// The name of each variable slot, without the `$`.
    pub variable_name_items: Vec<Box<[u8]>>,
    pub temporary_count: u32,
}

/// A compiled file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CompiledScript {
    pub main_function: CompiledFunction,
}
