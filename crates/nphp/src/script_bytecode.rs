//! Interpreter mode's instructions: a [`ScriptProgram`] turned into a
//! flat list of instructions per file, over numbered slots, as PHP's own
//! compiler does. Running a flat list is several times faster than
//! walking the program's tree, and it reads variables when PHP does:
//! when the instruction that uses them runs (`$a + ($a = 5)` is 10 in
//! PHP, with `$a` read after the assignment).
//!
//! Slots: the program's variables first, by their slot in the
//! [`ScriptProgram`], then the temporary values of expressions.

use crate::script_program::{ScriptExpression, ScriptProgram, ScriptStatement};

/// Where an instruction finds a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueOperand {
    ConstantValue(i64),
    /// A variable's or a temporary value's slot. A variable's slot may
    /// have no value yet; a temporary's always has one when it is read.
    SlotValue(u32),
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
    /// `target = left + right`; stops the script if the sum overflows.
    AddValues {
        target_slot: u32,
        left_operand: ValueOperand,
        right_operand: ValueOperand,
    },
    /// `$name++` whose value isn't used.
    IncrementSlot {
        variable_slot: u32,
    },
    /// `target = $name++`: the value before the increment.
    IncrementInto {
        target_slot: u32,
        variable_slot: u32,
    },
    /// `target = rand(min, max)`.
    RandomInto {
        target_slot: u32,
        minimum_operand: ValueOperand,
        maximum_operand: ValueOperand,
    },
    /// Runs the program's file `file_index`.
    IncludeFile {
        file_index: u32,
    },
    JumpTo {
        target_index: u32,
    },
    /// Goes to `target_index` when left < right.
    JumpIfLess {
        left_operand: ValueOperand,
        right_operand: ValueOperand,
        target_index: u32,
    },
}

/// The lines of an instruction, for error messages: its own, and the
/// lines of the variables it reads, in the order of its operands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InstructionPlace {
    pub instruction_line: u32,
    pub operand_lines: [u32; 2],
}

/// One file's instructions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeBlock {
    pub instruction_items: Vec<CodeInstruction>,
    /// The place of each instruction, by index.
    pub place_items: Vec<InstructionPlace>,
}

/// The whole program's instructions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BytecodeProgram {
    /// One block per file of the [`ScriptProgram`], by the same index.
    pub block_items: Vec<CodeBlock>,
    /// The texts outside the tags, for [`CodeInstruction::PrintText`].
    pub text_items: Vec<Vec<u8>>,
    /// How many slots are variables (the first ones).
    pub variable_count: u32,
    /// Variables and temporary values together.
    pub slot_count: u32,
}

/// Turns `script_program` into instructions.
pub fn compile_bytecode(script_program: &ScriptProgram) -> BytecodeProgram {
    let variable_count = script_program.variable_names.len() as u32;
    let mut block_compiler = BlockCompiler {
        text_items: Vec::new(),
        slot_count: variable_count,
        instruction_items: Vec::new(),
        place_items: Vec::new(),
    };
    let mut block_items = Vec::with_capacity(script_program.file_items.len());
    for script_file in &script_program.file_items {
        block_compiler.compile_statement_list(&script_file.statement_list);
        block_items.push(CodeBlock {
            instruction_items: std::mem::take(&mut block_compiler.instruction_items),
            place_items: std::mem::take(&mut block_compiler.place_items),
        });
    }
    BytecodeProgram {
        block_items,
        text_items: block_compiler.text_items,
        variable_count,
        slot_count: block_compiler.slot_count,
    }
}

/// A value an expression gave, and the line of the variable it reads, if
/// it is one.
#[derive(Debug, Clone, Copy)]
struct CompiledValue {
    value_operand: ValueOperand,
    read_line: u32,
}

struct BlockCompiler {
    text_items: Vec<Vec<u8>>,
    slot_count: u32,
    instruction_items: Vec<CodeInstruction>,
    place_items: Vec<InstructionPlace>,
}

impl BlockCompiler {
    fn emit_instruction(
        &mut self,
        code_instruction: CodeInstruction,
        instruction_place: InstructionPlace,
    ) -> usize {
        self.instruction_items.push(code_instruction);
        self.place_items.push(instruction_place);
        self.instruction_items.len() - 1
    }

    fn allocate_temporary(&mut self) -> u32 {
        self.slot_count += 1;
        self.slot_count - 1
    }

    fn compile_statement_list(&mut self, statement_list: &[ScriptStatement]) {
        for script_statement in statement_list {
            self.compile_statement(script_statement);
        }
    }

    fn compile_statement(&mut self, script_statement: &ScriptStatement) {
        match script_statement {
            ScriptStatement::PrintText(text_bytes) => {
                let text_index = self.text_items.len() as u32;
                self.text_items.push(text_bytes.clone());
                self.emit_instruction(
                    CodeInstruction::PrintText { text_index },
                    InstructionPlace::default(),
                );
            }
            ScriptStatement::EchoValue(echo_value) => {
                let compiled_value = self.compile_value(echo_value);
                self.emit_instruction(
                    CodeInstruction::EchoValue {
                        echo_operand: compiled_value.value_operand,
                    },
                    create_place(0, [compiled_value.read_line, 0]),
                );
            }
            ScriptStatement::EvaluateExpression(script_expression) => {
                self.compile_effect(script_expression)
            }
            ScriptStatement::ForLoop {
                start_expression,
                condition_left,
                condition_right,
                step_expression,
                body_list,
            } => {
                // start; goto condition; body: ...; step; condition: if
                // left < right goto body. One jump per turn of the loop.
                self.compile_effect(start_expression);
                let jump_index = self.emit_instruction(
                    CodeInstruction::JumpTo { target_index: 0 },
                    InstructionPlace::default(),
                );
                let body_index = self.instruction_items.len() as u32;
                self.compile_statement_list(body_list);
                self.compile_effect(step_expression);
                let condition_index = self.instruction_items.len() as u32;
                self.instruction_items[jump_index] = CodeInstruction::JumpTo {
                    target_index: condition_index,
                };
                let left_value = self.compile_value(condition_left);
                let right_value = self.compile_value(condition_right);
                self.emit_instruction(
                    CodeInstruction::JumpIfLess {
                        left_operand: left_value.value_operand,
                        right_operand: right_value.value_operand,
                        target_index: body_index,
                    },
                    create_place(0, [left_value.read_line, right_value.read_line]),
                );
            }
        }
    }

    /// An expression whose value isn't used.
    fn compile_effect(&mut self, script_expression: &ScriptExpression) {
        match script_expression {
            ScriptExpression::AssignVariable {
                variable_slot,
                assigned_value,
            } => self.compile_into(assigned_value, *variable_slot as u32),
            ScriptExpression::IncrementVariable {
                variable_slot,
                line_number,
            } => {
                self.emit_instruction(
                    CodeInstruction::IncrementSlot {
                        variable_slot: *variable_slot as u32,
                    },
                    create_place(*line_number, [*line_number, 0]),
                );
            }
            _ => {
                // A value alone still runs: its reads can fail, and an
                // include or rand() has effects.
                let compiled_value = self.compile_value(script_expression);
                if let ValueOperand::SlotValue(_) = compiled_value.value_operand
                    && compiled_value.read_line > 0
                {
                    // `$name;` stops the script if $name has no value.
                    let target_slot = self.allocate_temporary();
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
    }

    /// An expression whose value goes into `target_slot`.
    fn compile_into(&mut self, script_expression: &ScriptExpression, target_slot: u32) {
        match script_expression {
            ScriptExpression::AddValues {
                left_value,
                right_value,
                line_number,
            } => {
                let left_compiled = self.compile_value(left_value);
                let right_compiled = self.compile_value(right_value);
                self.emit_instruction(
                    CodeInstruction::AddValues {
                        target_slot,
                        left_operand: left_compiled.value_operand,
                        right_operand: right_compiled.value_operand,
                    },
                    create_place(
                        *line_number,
                        [left_compiled.read_line, right_compiled.read_line],
                    ),
                );
            }
            ScriptExpression::IncrementVariable {
                variable_slot,
                line_number,
            } => {
                self.emit_instruction(
                    CodeInstruction::IncrementInto {
                        target_slot,
                        variable_slot: *variable_slot as u32,
                    },
                    create_place(*line_number, [*line_number, 0]),
                );
            }
            ScriptExpression::RandomNumber {
                minimum_value,
                maximum_value,
            } => {
                let minimum_compiled = self.compile_argument(minimum_value, maximum_value);
                let maximum_compiled = self.compile_value(maximum_value);
                self.emit_instruction(
                    CodeInstruction::RandomInto {
                        target_slot,
                        minimum_operand: minimum_compiled.value_operand,
                        maximum_operand: maximum_compiled.value_operand,
                    },
                    create_place(0, [minimum_compiled.read_line, maximum_compiled.read_line]),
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

    /// An expression whose value is used: gives where it is.
    fn compile_value(&mut self, script_expression: &ScriptExpression) -> CompiledValue {
        match script_expression {
            ScriptExpression::IntegerValue(integer_value) => CompiledValue {
                value_operand: ValueOperand::ConstantValue(*integer_value),
                read_line: 0,
            },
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
            } => {
                // PHP's assignment gives a copy of the value: in
                // `($a = 1) + ($a = 2)`, the left side is 1.
                let compiled_value = self.compile_value(assigned_value);
                let copy_slot = match compiled_value.value_operand {
                    ValueOperand::SlotValue(_) if compiled_value.read_line > 0 => {
                        let copy_slot = self.allocate_temporary();
                        self.emit_instruction(
                            CodeInstruction::CopyValue {
                                target_slot: copy_slot,
                                source_operand: compiled_value.value_operand,
                            },
                            create_place(0, [compiled_value.read_line, 0]),
                        );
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
            ScriptExpression::IncludeFile { file_index } => {
                self.emit_instruction(
                    CodeInstruction::IncludeFile {
                        file_index: *file_index as u32,
                    },
                    InstructionPlace::default(),
                );
                CompiledValue {
                    value_operand: ValueOperand::ConstantValue(1),
                    read_line: 0,
                }
            }
            ScriptExpression::AddValues { .. }
            | ScriptExpression::IncrementVariable { .. }
            | ScriptExpression::RandomNumber { .. } => {
                let target_slot = self.allocate_temporary();
                self.compile_into(script_expression, target_slot);
                CompiledValue {
                    value_operand: ValueOperand::SlotValue(target_slot),
                    read_line: 0,
                }
            }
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
            ScriptExpression::IntegerValue(_) | ScriptExpression::VariableRead { .. }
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

fn create_place(instruction_line: u32, operand_lines: [u32; 2]) -> InstructionPlace {
    InstructionPlace {
        instruction_line,
        operand_lines,
    }
}

#[cfg(test)]
mod script_bytecode_tests {
    use super::{CodeInstruction, ValueOperand, compile_bytecode};
    use crate::script_reader::read_script_source;

    /// Script 1's loop is four instructions a turn: rand, add, increment
    /// and the jump back.
    #[test]
    fn compiles_script_one_tightly() {
        let script_program = read_script_source(
            b"<?php\n$sum = 0;\nfor ($i = 0; $i < 10000000; $i++) {\n    $sum = $sum + rand(1, 10);\n}\necho $sum;\n",
            "loop_sum.php",
        )
        .expect("valid");
        let bytecode_program = compile_bytecode(&script_program);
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
                CodeInstruction::AddValues {
                    target_slot: 0,
                    left_operand: ValueOperand::SlotValue(0),
                    right_operand: ValueOperand::SlotValue(2),
                },
                CodeInstruction::IncrementSlot { variable_slot: 1 },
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
            (bytecode_program.variable_count, bytecode_program.slot_count),
            (2, 3)
        );
    }
}
