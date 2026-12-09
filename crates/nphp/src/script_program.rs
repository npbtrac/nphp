//! A script after the front end has read and checked it, with every file
//! it includes: what interpreter mode runs and what compiler mode turns
//! into machine code.
//!
//! Every value is a 64-bit whole number, and every variable has a fixed
//! place (a slot), shared by every file: an included file sees the
//! variables of the file that includes it.

/// The script and every file it includes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptProgram {
    /// The files; the script itself is the first.
    pub file_items: Vec<ScriptFile>,
    /// The variables' names, by slot.
    pub variable_names: Vec<String>,
}

/// One file of the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptFile {
    /// The file as nphp names it in messages.
    pub file_name: String,
    pub statement_list: Vec<ScriptStatement>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptStatement {
    /// Text outside the tags.
    PrintText(Vec<u8>),
    /// `echo <value>;`
    EchoValue(ScriptExpression),
    /// An expression whose value isn't used: `$a = 1;`, `$i++;`.
    EvaluateExpression(ScriptExpression),
    /// `for (<start>; <left> < <right>; <step>) { <body> }`.
    ForLoop {
        start_expression: ScriptExpression,
        condition_left: ScriptExpression,
        condition_right: ScriptExpression,
        step_expression: ScriptExpression,
        body_list: Vec<ScriptStatement>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptExpression {
    IntegerValue(i64),
    /// Reading a variable; stops the script if it has no value yet.
    VariableRead {
        variable_slot: usize,
        line_number: u32,
    },
    /// `$name = <value>`, which gives the value.
    AssignVariable {
        variable_slot: usize,
        assigned_value: Box<ScriptExpression>,
    },
    /// `<left> + <right>`; stops the script if the sum overflows.
    AddValues {
        left_value: Box<ScriptExpression>,
        right_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `$name++`, which gives the value before the increment.
    IncrementVariable {
        variable_slot: usize,
        line_number: u32,
    },
    /// `rand(<min>, <max>)`.
    RandomNumber {
        minimum_value: Box<ScriptExpression>,
        maximum_value: Box<ScriptExpression>,
    },
    /// `include('<name>')`: runs the file, then gives 1.
    IncludeFile {
        file_index: usize,
    },
}
