//! Interpreter mode: runs a [`ScriptProgram`] as PHP 8.5 would, writing
//! what it prints to `output_sink`. The program is first turned into
//! instructions ([`crate::script_bytecode`]); each is then made into a
//! [`RunInstruction`] that knows its operands' kinds, so the loop that
//! runs them asks no more than it must (see [`create_run_block`]).

use std::io::Write;

use crate::random_source::{RandomSource, measure_range};
use crate::script_bytecode::{BytecodeProgram, CodeInstruction, ValueOperand, compile_bytecode};
use crate::script_error::{ErrorKind, ScriptError};
use crate::script_program::ScriptProgram;

/// Why a run stopped early.
#[derive(Debug)]
pub enum RunStop {
    /// The script stopped with an error; what it printed before stays
    /// printed.
    ScriptFailure(ScriptError),
    /// The output can't be written (a closed pipe, a full disk).
    OutputFailure(std::io::Error),
}

/// Runs `script_program`, printing to `output_sink`.
pub fn run_script_program(
    script_program: &ScriptProgram,
    random_source: &mut RandomSource,
    output_sink: &mut dyn Write,
) -> Result<(), RunStop> {
    let bytecode_program = compile_bytecode(script_program);
    let mut slot_cells = vec![
        SlotCell {
            slot_value: 0,
            is_set: false,
        };
        bytecode_program.slot_count as usize
    ];
    // A temporary value is always written before it is read.
    for slot_cell in &mut slot_cells[bytecode_program.variable_count as usize..] {
        slot_cell.is_set = true;
    }
    let run_block_items = bytecode_program
        .block_items
        .iter()
        .map(|code_block| create_run_block(&code_block.instruction_items))
        .collect();
    let mut script_interpreter = ScriptInterpreter {
        script_program,
        bytecode_program: &bytecode_program,
        run_block_items,
        slot_cells,
        random_source,
        output_sink,
    };
    script_interpreter.run_block(0)
}

/// A slot's value, and whether it has one.
#[derive(Debug, Clone, Copy)]
struct SlotCell {
    slot_value: i64,
    is_set: bool,
}

/// Why an instruction failed, found again on the slow path to build the
/// message.
enum InstructionFailure {
    /// An operand (0 or 1) is a variable with no value.
    UnsetOperand(usize),
    /// The variable being incremented has no value.
    UnsetIncrement,
    SumOverflow(i64, i64),
    IncrementOverflow,
    /// The output failed, or an included file stopped: already a
    /// [`RunStop`].
    RunStopped(RunStop),
}

/// An instruction as the loop runs it: a [`CodeInstruction`] whose
/// operands' kinds are known, so it reads them without asking. A run
/// block has one for each instruction of its code block, at the same
/// index, so a failure is explained from the code block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunInstruction {
    /// Any [`CodeInstruction`] with no faster form.
    GeneralStep(CodeInstruction),
    /// `target = $left + $right`.
    AddSlots {
        target_slot: u32,
        left_slot: u32,
        right_slot: u32,
    },
    /// `target = rand(low, high)` with constant bounds: the range is
    /// measured once ([`measure_range`]).
    RandomFrom {
        target_slot: u32,
        low_value: i64,
        range_size: u64,
    },
    /// `$name < constant` and a jump.
    JumpIfBelow {
        variable_slot: u32,
        limit_value: i64,
        target_index: u32,
    },
    /// `$name++` and the [`CodeInstruction::JumpIfLess`] after it,
    /// `$name < constant`, at once: the end of a `for` loop. When
    /// `$name` is not below, the run goes on after that jump.
    IncrementJumpIfBelow {
        variable_slot: u32,
        limit_value: i64,
        target_index: u32,
    },
}

struct ScriptInterpreter<'run> {
    script_program: &'run ScriptProgram,
    bytecode_program: &'run BytecodeProgram,
    /// The [`RunInstruction`]s of each block, by the block's index.
    run_block_items: Vec<std::rc::Rc<[RunInstruction]>>,
    slot_cells: Vec<SlotCell>,
    random_source: &'run mut RandomSource,
    output_sink: &'run mut dyn Write,
}

impl ScriptInterpreter<'_> {
    #[inline(always)]
    fn read_operand(&self, value_operand: ValueOperand) -> Option<i64> {
        match value_operand {
            ValueOperand::ConstantValue(constant_value) => Some(constant_value),
            ValueOperand::SlotValue(slot_index) => {
                let slot_cell = self.slot_cells[slot_index as usize];
                slot_cell.is_set.then_some(slot_cell.slot_value)
            }
        }
    }

    #[inline(always)]
    fn read_operand_pair(
        &self,
        left_operand: ValueOperand,
        right_operand: ValueOperand,
    ) -> Result<(i64, i64), InstructionFailure> {
        let left_number = self
            .read_operand(left_operand)
            .ok_or(InstructionFailure::UnsetOperand(0))?;
        let right_number = self
            .read_operand(right_operand)
            .ok_or(InstructionFailure::UnsetOperand(1))?;
        Ok((left_number, right_number))
    }

    #[inline(always)]
    fn write_slot(&mut self, slot_index: u32, slot_value: i64) {
        self.slot_cells[slot_index as usize] = SlotCell {
            slot_value,
            is_set: true,
        };
    }

    /// Runs one file's instructions.
    fn run_block(&mut self, block_index: usize) -> Result<(), RunStop> {
        // Shared, so the loop borrows nothing of `self` (an included
        // file may run the same block again).
        let run_instruction_items = std::rc::Rc::clone(&self.run_block_items[block_index]);
        let mut instruction_index = 0;
        while let Some(&run_instruction) = run_instruction_items.get(instruction_index) {
            instruction_index += 1;
            let step_result = match run_instruction {
                RunInstruction::RandomFrom {
                    target_slot,
                    low_value,
                    range_size,
                } => {
                    let picked_number = self.random_source.pick_from(low_value, range_size);
                    self.write_slot(target_slot, picked_number);
                    Ok(())
                }
                RunInstruction::AddSlots {
                    target_slot,
                    left_slot,
                    right_slot,
                } => {
                    let left_cell = self.slot_cells[left_slot as usize];
                    let right_cell = self.slot_cells[right_slot as usize];
                    if !left_cell.is_set {
                        Err(InstructionFailure::UnsetOperand(0))
                    } else if !right_cell.is_set {
                        Err(InstructionFailure::UnsetOperand(1))
                    } else {
                        match left_cell.slot_value.checked_add(right_cell.slot_value) {
                            Some(sum_number) => {
                                self.write_slot(target_slot, sum_number);
                                Ok(())
                            }
                            None => Err(InstructionFailure::SumOverflow(
                                left_cell.slot_value,
                                right_cell.slot_value,
                            )),
                        }
                    }
                }
                RunInstruction::IncrementJumpIfBelow {
                    variable_slot,
                    limit_value,
                    target_index,
                } => self.increment_variable(variable_slot).map(|old_number| {
                    // The new value is old_number + 1, which the increment
                    // checked.
                    instruction_index = if old_number + 1 < limit_value {
                        target_index as usize
                    } else {
                        instruction_index + 1
                    };
                }),
                RunInstruction::JumpIfBelow {
                    variable_slot,
                    limit_value,
                    target_index,
                } => {
                    let slot_cell = self.slot_cells[variable_slot as usize];
                    if slot_cell.is_set {
                        if slot_cell.slot_value < limit_value {
                            instruction_index = target_index as usize;
                        }
                        Ok(())
                    } else {
                        Err(InstructionFailure::UnsetOperand(0))
                    }
                }
                RunInstruction::GeneralStep(code_instruction) => {
                    self.run_general_step(code_instruction, &mut instruction_index)
                }
            };
            if let Err(instruction_failure) = step_result {
                return Err(self.create_failure(
                    block_index,
                    instruction_index - 1,
                    instruction_failure,
                ));
            }
        }
        Ok(())
    }

    /// Runs an instruction with no faster form.
    #[inline(always)]
    fn run_general_step(
        &mut self,
        code_instruction: CodeInstruction,
        instruction_index: &mut usize,
    ) -> Result<(), InstructionFailure> {
        match code_instruction {
            CodeInstruction::AddValues {
                target_slot,
                left_operand,
                right_operand,
            } => self
                .read_operand_pair(left_operand, right_operand)
                .and_then(|(left_number, right_number)| {
                    left_number
                        .checked_add(right_number)
                        .ok_or(InstructionFailure::SumOverflow(left_number, right_number))
                })
                .map(|sum_number| self.write_slot(target_slot, sum_number)),
            CodeInstruction::RandomInto {
                target_slot,
                minimum_operand,
                maximum_operand,
            } => self
                .read_operand_pair(minimum_operand, maximum_operand)
                .map(|(minimum_number, maximum_number)| {
                    let picked_number = self
                        .random_source
                        .pick_number(minimum_number, maximum_number);
                    self.write_slot(target_slot, picked_number);
                }),
            CodeInstruction::IncrementSlot { variable_slot } => {
                self.increment_variable(variable_slot).map(|_| ())
            }
            CodeInstruction::IncrementInto {
                target_slot,
                variable_slot,
            } => self
                .increment_variable(variable_slot)
                .map(|old_number| self.write_slot(target_slot, old_number)),
            CodeInstruction::JumpIfLess {
                left_operand,
                right_operand,
                target_index,
            } => self.read_operand_pair(left_operand, right_operand).map(
                |(left_number, right_number)| {
                    if left_number < right_number {
                        *instruction_index = target_index as usize;
                    }
                },
            ),
            CodeInstruction::JumpTo { target_index } => {
                *instruction_index = target_index as usize;
                Ok(())
            }
            CodeInstruction::CopyValue {
                target_slot,
                source_operand,
            } => self
                .read_operand(source_operand)
                .ok_or(InstructionFailure::UnsetOperand(0))
                .map(|source_number| self.write_slot(target_slot, source_number)),
            CodeInstruction::EchoValue { echo_operand } => match self.read_operand(echo_operand) {
                Some(echo_number) => {
                    let mut number_buffer = create_number_buffer();
                    let number_text = format_integer(echo_number, &mut number_buffer);
                    self.write_output(number_text)
                        .map_err(InstructionFailure::RunStopped)
                }
                None => Err(InstructionFailure::UnsetOperand(0)),
            },
            CodeInstruction::PrintText { text_index } => {
                let bytecode_program = self.bytecode_program;
                self.write_output(&bytecode_program.text_items[text_index as usize])
                    .map_err(InstructionFailure::RunStopped)
            }
            CodeInstruction::IncludeFile { file_index } => self
                .run_block(file_index as usize)
                .map_err(InstructionFailure::RunStopped),
        }
    }

    /// `$name++`: gives the value before the increment.
    #[inline(always)]
    fn increment_variable(&mut self, variable_slot: u32) -> Result<i64, InstructionFailure> {
        let slot_cell = self.slot_cells[variable_slot as usize];
        if !slot_cell.is_set {
            return Err(InstructionFailure::UnsetIncrement);
        }
        let new_number = slot_cell
            .slot_value
            .checked_add(1)
            .ok_or(InstructionFailure::IncrementOverflow)?;
        self.write_slot(variable_slot, new_number);
        Ok(slot_cell.slot_value)
    }

    /// The message for an instruction that failed: built only then, so
    /// the loop carries no names or lines.
    #[cold]
    #[inline(never)]
    fn create_failure(
        &self,
        block_index: usize,
        instruction_index: usize,
        instruction_failure: InstructionFailure,
    ) -> RunStop {
        let code_block = &self.bytecode_program.block_items[block_index];
        let instruction_place = code_block.place_items[instruction_index];
        let code_instruction = code_block.instruction_items[instruction_index];
        let variable_names = &self.script_program.variable_names;
        let (error_message, line_number) = match instruction_failure {
            InstructionFailure::RunStopped(run_stop) => return run_stop,
            InstructionFailure::UnsetOperand(operand_index) => {
                let operand_items = list_operands(code_instruction);
                let variable_name = match operand_items[operand_index] {
                    Some(ValueOperand::SlotValue(slot_index)) => {
                        variable_names[slot_index as usize].as_str()
                    }
                    _ => "?",
                };
                (
                    format!("the variable ${variable_name} is read before it has a value"),
                    instruction_place.operand_lines[operand_index],
                )
            }
            InstructionFailure::UnsetIncrement => (
                format!(
                    "the variable ${} is read before it has a value",
                    variable_names[find_increment_slot(code_instruction)]
                ),
                instruction_place.instruction_line,
            ),
            InstructionFailure::SumOverflow(left_number, right_number) => (
                format!(
                    "the sum {left_number} + {right_number} is too large for a 64-bit whole number"
                ),
                instruction_place.instruction_line,
            ),
            InstructionFailure::IncrementOverflow => (
                format!(
                    "${}++ is too large for a 64-bit whole number",
                    variable_names[find_increment_slot(code_instruction)]
                ),
                instruction_place.instruction_line,
            ),
        };
        RunStop::ScriptFailure(ScriptError::create_error(
            ErrorKind::RunFailure,
            error_message,
            &self.script_program.file_items[block_index].file_name,
            line_number,
        ))
    }

    fn write_output(&mut self, output_bytes: &[u8]) -> Result<(), RunStop> {
        self.output_sink
            .write_all(output_bytes)
            .map_err(RunStop::OutputFailure)
    }
}

/// The [`RunInstruction`]s for a code block's instructions, one for each,
/// at the same index.
fn create_run_block(instruction_items: &[CodeInstruction]) -> std::rc::Rc<[RunInstruction]> {
    let mut run_instruction_items: Vec<RunInstruction> = instruction_items
        .iter()
        .map(|&code_instruction| create_run_instruction(code_instruction))
        .collect();
    // `$name++` just before `$name < constant` (the end of a `for`):
    // both in one step. The jump stays where it is, for the jump into
    // the loop's test.
    for instruction_index in 1..instruction_items.len() {
        if let (
            CodeInstruction::IncrementSlot { variable_slot },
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
            };
        }
    }
    run_instruction_items.into()
}

fn create_run_instruction(code_instruction: CodeInstruction) -> RunInstruction {
    match code_instruction {
        CodeInstruction::AddValues {
            target_slot,
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand: ValueOperand::SlotValue(right_slot),
        } => RunInstruction::AddSlots {
            target_slot,
            left_slot,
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
        _ => RunInstruction::GeneralStep(code_instruction),
    }
}

/// An instruction's operands, in order.
fn list_operands(code_instruction: CodeInstruction) -> [Option<ValueOperand>; 2] {
    match code_instruction {
        CodeInstruction::AddValues {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::JumpIfLess {
            left_operand,
            right_operand,
            ..
        } => [Some(left_operand), Some(right_operand)],
        CodeInstruction::RandomInto {
            minimum_operand,
            maximum_operand,
            ..
        } => [Some(minimum_operand), Some(maximum_operand)],
        CodeInstruction::CopyValue { source_operand, .. } => [Some(source_operand), None],
        CodeInstruction::EchoValue { echo_operand } => [Some(echo_operand), None],
        _ => [None, None],
    }
}

fn find_increment_slot(code_instruction: CodeInstruction) -> usize {
    match code_instruction {
        CodeInstruction::IncrementSlot { variable_slot }
        | CodeInstruction::IncrementInto { variable_slot, .. } => variable_slot as usize,
        _ => 0,
    }
}

/// Room for the longest 64-bit number, `-9223372036854775808`.
fn create_number_buffer() -> [u8; 20] {
    [0; 20]
}

/// Writes `integer_value` in decimal at the end of `number_buffer`.
fn format_integer(integer_value: i64, number_buffer: &mut [u8; 20]) -> &[u8] {
    let mut remaining_value = integer_value.unsigned_abs();
    let mut start_offset = number_buffer.len();
    loop {
        start_offset -= 1;
        number_buffer[start_offset] = b'0' + (remaining_value % 10) as u8;
        remaining_value /= 10;
        if remaining_value == 0 {
            break;
        }
    }
    if integer_value < 0 {
        start_offset -= 1;
        number_buffer[start_offset] = b'-';
    }
    &number_buffer[start_offset..]
}

#[cfg(test)]
mod script_interpreter_tests {
    use super::{RunInstruction, RunStop, create_run_block, format_integer, run_script_program};
    use crate::random_source::RandomSource;
    use crate::script_bytecode::{CodeInstruction, ValueOperand, compile_bytecode};
    use crate::script_reader::read_script_source;

    fn run_source_text(source_text: &str) -> Result<String, String> {
        let script_program = read_script_source(source_text.as_bytes(), "t.php")
            .map_err(|script_error| script_error.to_string())?;
        let mut output_bytes = Vec::new();
        let mut random_source = RandomSource::create_from_seed(1);
        match run_script_program(&script_program, &mut random_source, &mut output_bytes) {
            Ok(()) => Ok(String::from_utf8(output_bytes).expect("utf-8")),
            Err(RunStop::ScriptFailure(script_error)) => Err(script_error.to_string()),
            Err(RunStop::OutputFailure(io_error)) => Err(io_error.to_string()),
        }
    }

    #[test]
    fn formats_every_kind_of_number() {
        let mut number_buffer = [0; 20];
        for integer_value in [0, 7, -7, 10, 1234567890, i64::MAX, i64::MIN] {
            assert_eq!(
                format_integer(integer_value, &mut number_buffer),
                integer_value.to_string().as_bytes()
            );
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
            run_source_text("<?php echo 9223372036854775807; echo -1 ;").unwrap_err(),
            "nphp: not supported: the operator \"-\" in t.php on line 1"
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

    /// Script 1's loop runs as three steps: rand() with its range
    /// measured, the sum of two slots, and `$i++` with the loop's test.
    #[test]
    fn runs_script_one_in_faster_forms() {
        let script_program = read_script_source(
            b"<?php\n$sum = 0;\nfor ($i = 0; $i < 10000000; $i++) {\n    $sum = $sum + rand(1, 10);\n}\necho $sum;\n",
            "loop_sum.php",
        )
        .expect("valid");
        let bytecode_program = compile_bytecode(&script_program);
        let instruction_items = &bytecode_program.block_items[0].instruction_items;
        let run_instruction_items = create_run_block(instruction_items);
        assert_eq!(
            run_instruction_items[3..7],
            [
                RunInstruction::RandomFrom {
                    target_slot: 2,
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
                    target_index: 3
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
            RunInstruction::GeneralStep(CodeInstruction::JumpTo { target_index: 6 })
        );
        // rand() with its bounds the wrong way round, or all of them.
        let script_program =
            read_script_source(b"<?php echo rand(10, 1); echo rand(0, 0);", "t.php")
                .expect("valid");
        let bytecode_program = compile_bytecode(&script_program);
        let run_instruction_items =
            create_run_block(&bytecode_program.block_items[0].instruction_items);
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
        let other_items = create_run_block(&[
            CodeInstruction::IncrementSlot { variable_slot: 0 },
            CodeInstruction::JumpIfLess {
                left_operand: ValueOperand::SlotValue(1),
                right_operand: ValueOperand::ConstantValue(3),
                target_index: 0,
            },
        ]);
        assert_eq!(
            other_items[0],
            RunInstruction::GeneralStep(CodeInstruction::IncrementSlot { variable_slot: 0 })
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
            run_source_text("<?php\nfor ($i = 0; $i < 5;\n $i++) {\n $i = 9223372036854775807; }"),
            Err(
                "nphp: error: $i++ is too large for a 64-bit whole number in t.php on line 3"
                    .into()
            )
        );
        assert_eq!(
            run_source_text("<?php\n$a = 1;\necho $a +\n $b;"),
            Err(
                "nphp: error: the variable $b is read before it has a value in t.php on line 4"
                    .into()
            )
        );
        assert_eq!(
            run_source_text("<?php\n$a = 9223372036854775807; $b = 1;\n$c = $a + $b;"),
            Err("nphp: error: the sum 9223372036854775807 + 1 is too large for a 64-bit whole number in t.php on line 3".into())
        );
    }

    #[test]
    fn stops_where_php_would_go_on() {
        assert_eq!(run_source_text("<?php\n$a = 9223372036854775807;\necho 1;\necho $a + 1;"), Err("nphp: error: the sum 9223372036854775807 + 1 is too large for a 64-bit whole number in t.php on line 4".into()));
        assert_eq!(
            run_source_text("<?php\n$a = 9223372036854775807; $a++;"),
            Err(
                "nphp: error: $a++ is too large for a 64-bit whole number in t.php on line 2"
                    .into()
            )
        );
        assert_eq!(
            run_source_text("<?php\n\necho $nope;"),
            Err(
                "nphp: error: the variable $nope is read before it has a value in t.php on line 3"
                    .into()
            )
        );
        assert_eq!(
            run_source_text("<?php $n++;"),
            Err(
                "nphp: error: the variable $n is read before it has a value in t.php on line 1"
                    .into()
            )
        );
        assert_eq!(
            run_source_text("<?php\n$q;"),
            Err(
                "nphp: error: the variable $q is read before it has a value in t.php on line 2"
                    .into()
            )
        );
        assert_eq!(
            run_source_text("<?php\nfor ($i = 0;\n $i <\n $top; $i++) {}"),
            Err(
                "nphp: error: the variable $top is read before it has a value in t.php on line 4"
                    .into()
            )
        );
        assert_eq!(
            run_source_text("<?php\necho rand(1,\n $w);"),
            Err(
                "nphp: error: the variable $w is read before it has a value in t.php on line 3"
                    .into()
            )
        );
    }
}
