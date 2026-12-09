//! Interpreter mode: runs a [`ScriptProgram`] as PHP 8.5 would, writing
//! what it prints to `output_sink`. The program is first turned into
//! instructions ([`crate::script_bytecode`]); each is then made into a
//! [`RunInstruction`] that knows its operands' kinds, so the loop that
//! runs them asks no more than it must (see [`create_run_block`]).
//!
//! Each value is a [`ScriptValue`]. The faster forms check for whole
//! numbers, the common case, and leave every other case to the rules of
//! [`crate::value_rules`], which compiled programs follow too.

use std::io::Write;
use std::rc::Rc;

use crate::native_layout::MAX_TEXT_TOTAL;
use crate::random_source::{RandomSource, measure_range};
use crate::script_bytecode::{
    BytecodeProgram, CodeInstruction, ValueOperand, compile_bytecode, view_constant,
};
use crate::script_error::{ErrorKind, ScriptError};
use crate::script_program::{ScriptConstant, ScriptProgram};
use crate::script_value::{ScriptValue, TextValue};
use crate::value_rules::{
    ArithmeticOperator, NumberValue, OperationFailure, StepDirection, ValueBuffer, ValueView,
    compare_loosely, compare_values, compute_arithmetic, convert_to_integer_argument, format_value,
    step_value, test_condition,
};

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
    // A temporary value is always written before it is read.
    let slot_cells = vec![ScriptValue::NoValue; bytecode_program.slot_count as usize];
    let constant_values = bytecode_program
        .constant_items
        .iter()
        .map(create_constant_value)
        .collect();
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
        constant_values,
        random_source,
        output_sink,
    };
    script_interpreter.run_block(0)
}

/// Why an instruction failed, found again on the slow path to build the
/// message.
#[derive(Debug)]
enum InstructionFailure {
    /// An operand (0 or 1) is a variable with no value.
    UnsetOperand(usize),
    /// The variable of `++` or `--` has no value.
    UnsetStep,
    /// PHP would stop, or warn and go on.
    OperationFailed(OperationFailure),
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
    /// `$name++` and the [`CodeInstruction::JumpIfLess`] after it,
    /// `$name < <whole number>`, at once: the end of a `for` loop. When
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
    run_block_items: Vec<Rc<[RunInstruction]>>,
    /// The value of each variable and temporary value, by slot.
    slot_cells: Vec<ScriptValue>,
    /// The values written in the script, by constant index.
    constant_values: Vec<ScriptValue>,
    random_source: &'run mut RandomSource,
    output_sink: &'run mut dyn Write,
}

impl ScriptInterpreter<'_> {
    /// An operand's value; `None` for a variable with no value.
    #[inline(always)]
    fn view_operand(&self, value_operand: ValueOperand) -> Option<ValueView<'_>> {
        view_operand_in(&self.slot_cells, &self.constant_values, value_operand)
    }

    #[inline(always)]
    fn view_operand_pair(
        &self,
        left_operand: ValueOperand,
        right_operand: ValueOperand,
    ) -> Result<(ValueView<'_>, ValueView<'_>), InstructionFailure> {
        let left_view = self
            .view_operand(left_operand)
            .ok_or(InstructionFailure::UnsetOperand(0))?;
        let right_view = self
            .view_operand(right_operand)
            .ok_or(InstructionFailure::UnsetOperand(1))?;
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
    fn run_block(&mut self, block_index: usize) -> Result<(), RunStop> {
        // Shared, so the loop borrows nothing of `self` (an included
        // file may run the same block again).
        let run_instruction_items = Rc::clone(&self.run_block_items[block_index]);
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
                    self.write_slot(target_slot, ScriptValue::IntegerNumber(picked_number));
                    Ok(())
                }
                RunInstruction::AddSlots {
                    target_slot,
                    left_slot,
                    right_slot,
                } => match (self.read_integer(left_slot), self.read_integer(right_slot)) {
                    (Some(left_number), Some(right_number))
                        if let Some(sum_number) = left_number.checked_add(right_number) =>
                    {
                        self.write_slot(target_slot, ScriptValue::IntegerNumber(sum_number));
                        Ok(())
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
                        Ok(())
                    }
                    _ => self.compute_general(
                        arithmetic_operator,
                        target_slot,
                        ValueOperand::SlotValue(left_slot),
                        ValueOperand::SlotValue(right_slot),
                    ),
                },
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
                        Ok(())
                    }
                    _ => self.compute_general(
                        arithmetic_operator,
                        target_slot,
                        ValueOperand::SlotValue(left_slot),
                        ValueOperand::ConstantValue(right_number),
                    ),
                },
                RunInstruction::IncrementJumpIfBelow {
                    variable_slot,
                    limit_value,
                    target_index,
                } => match self.read_integer(variable_slot) {
                    Some(old_number) if old_number < i64::MAX => {
                        self.write_slot(variable_slot, ScriptValue::IntegerNumber(old_number + 1));
                        instruction_index = if old_number + 1 < limit_value {
                            target_index as usize
                        } else {
                            instruction_index + 1
                        };
                        Ok(())
                    }
                    // Another type, no value, or a float to come: the
                    // increment as it is, then the jump after it.
                    _ => self
                        .step_variable(StepDirection::StepUp, variable_slot)
                        .map(|_| ()),
                },
                RunInstruction::JumpIfBelow {
                    variable_slot,
                    limit_value,
                    target_index,
                } => match self.read_integer(variable_slot) {
                    Some(variable_number) => {
                        if variable_number < limit_value {
                            instruction_index = target_index as usize;
                        }
                        Ok(())
                    }
                    None => self.jump_general(
                        ValueOperand::SlotValue(variable_slot),
                        ValueOperand::ConstantValue(limit_value),
                        target_index,
                        &mut instruction_index,
                    ),
                },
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

    /// Runs an instruction with no faster form. Kept out of the loop, so
    /// the loop's own code stays small.
    #[inline(never)]
    fn run_general_step(
        &mut self,
        code_instruction: CodeInstruction,
        instruction_index: &mut usize,
    ) -> Result<(), InstructionFailure> {
        match code_instruction {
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
                let source_view = self
                    .view_operand(source_operand)
                    .ok_or(InstructionFailure::UnsetOperand(0))?;
                let not_result =
                    !test_condition(source_view).map_err(InstructionFailure::OperationFailed)?;
                self.write_slot(target_slot, ScriptValue::BooleanValue(not_result));
                Ok(())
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
                let condition_view = self
                    .view_operand(condition_operand)
                    .ok_or(InstructionFailure::UnsetOperand(0))?;
                if test_condition(condition_view).map_err(InstructionFailure::OperationFailed)?
                    == jump_when
                {
                    *instruction_index = target_index as usize;
                }
                Ok(())
            }
            CodeInstruction::JoinValues {
                target_slot,
                left_operand,
                right_operand,
            } => {
                let (left_view, right_view) =
                    self.view_operand_pair(left_operand, right_operand)?;
                let (mut left_buffer, mut right_buffer) =
                    (ValueBuffer::default(), ValueBuffer::default());
                let left_text = format_value(left_view, &mut left_buffer)
                    .map_err(InstructionFailure::OperationFailed)?;
                let right_text = format_value(right_view, &mut right_buffer)
                    .map_err(InstructionFailure::OperationFailed)?;
                let too_large_failure =
                    InstructionFailure::OperationFailed(OperationFailure::TextTooLarge);
                let joined_length = left_text.len() as u64 + right_text.len() as u64;
                // Checked before the memory is taken; create_text checks
                // again as it counts the bytes.
                if joined_length > MAX_TEXT_TOTAL - TextValue::count_live_bytes() {
                    return Err(too_large_failure);
                }
                let joined_bytes = [left_text, right_text].concat();
                let text_value = TextValue::create_text(joined_bytes).ok_or(too_large_failure)?;
                self.write_slot(target_slot, ScriptValue::TextString(text_value));
                Ok(())
            }
            CodeInstruction::RandomInto {
                target_slot,
                minimum_operand,
                maximum_operand,
            } => {
                let (minimum_view, maximum_view) =
                    self.view_operand_pair(minimum_operand, maximum_operand)?;
                let minimum_number = convert_to_integer_argument("rand", minimum_view)
                    .map_err(InstructionFailure::OperationFailed)?;
                let maximum_number = convert_to_integer_argument("rand", maximum_view)
                    .map_err(InstructionFailure::OperationFailed)?;
                let picked_number = self
                    .random_source
                    .pick_number(minimum_number, maximum_number);
                self.write_slot(target_slot, ScriptValue::IntegerNumber(picked_number));
                Ok(())
            }
            CodeInstruction::StepSlot {
                variable_slot,
                step_direction,
            } => self
                .step_variable(step_direction, variable_slot)
                .map(|_| ()),
            CodeInstruction::StepInto {
                target_slot,
                variable_slot,
                step_direction,
            } => {
                let old_value = self.step_variable(step_direction, variable_slot)?;
                self.write_slot(target_slot, old_value);
                Ok(())
            }
            CodeInstruction::JumpIfLess {
                left_operand,
                right_operand,
                target_index,
            } => self.jump_general(left_operand, right_operand, target_index, instruction_index),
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
                let echo_view =
                    view_operand_in(&self.slot_cells, &self.constant_values, echo_operand)
                        .ok_or(InstructionFailure::UnsetOperand(0))?;
                let mut value_buffer = ValueBuffer::default();
                let echo_bytes = format_value(echo_view, &mut value_buffer)
                    .map_err(InstructionFailure::OperationFailed)?;
                self.output_sink.write_all(echo_bytes).map_err(|io_error| {
                    InstructionFailure::RunStopped(RunStop::OutputFailure(io_error))
                })
            }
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

    /// `target = left <operator> right`, by the rules of every type.
    #[inline(never)]
    fn compute_general(
        &mut self,
        arithmetic_operator: ArithmeticOperator,
        target_slot: u32,
        left_operand: ValueOperand,
        right_operand: ValueOperand,
    ) -> Result<(), InstructionFailure> {
        let (left_view, right_view) = self.view_operand_pair(left_operand, right_operand)?;
        let number_value = compute_arithmetic(arithmetic_operator, left_view, right_view)
            .map_err(InstructionFailure::OperationFailed)?;
        self.write_number(target_slot, number_value);
        Ok(())
    }

    /// Goes to `target_index` when `left < right`, by the rules of every
    /// type.
    #[inline(never)]
    fn jump_general(
        &mut self,
        left_operand: ValueOperand,
        right_operand: ValueOperand,
        target_index: u32,
        instruction_index: &mut usize,
    ) -> Result<(), InstructionFailure> {
        let (left_view, right_view) = self.view_operand_pair(left_operand, right_operand)?;
        if compare_loosely(left_view, right_view) < 0 {
            *instruction_index = target_index as usize;
        }
        Ok(())
    }

    /// `$name++` or `$name--`: gives the value before.
    fn step_variable(
        &mut self,
        step_direction: StepDirection,
        variable_slot: u32,
    ) -> Result<ScriptValue, InstructionFailure> {
        let old_view = view_value(&self.slot_cells[variable_slot as usize])
            .ok_or(InstructionFailure::UnsetStep)?;
        let new_number =
            step_value(step_direction, old_view).map_err(InstructionFailure::OperationFailed)?;
        let new_value = create_number_value(new_number);
        Ok(std::mem::replace(
            &mut self.slot_cells[variable_slot as usize],
            new_value,
        ))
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
            InstructionFailure::UnsetStep => (
                format!(
                    "the variable ${} is read before it has a value",
                    variable_names[find_step_slot(code_instruction)]
                ),
                instruction_place.instruction_line,
            ),
            InstructionFailure::OperationFailed(operation_failure) => {
                let mut error_message = String::new();
                let _ = operation_failure.write_message(&mut error_message);
                (error_message, instruction_place.instruction_line)
            }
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
        ValueView::TextBytes(text_bytes) => TextValue::create_text(text_bytes.to_vec())
            .map_or(ScriptValue::NullValue, ScriptValue::TextString),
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
    }
}

/// The [`RunInstruction`]s for a code block's instructions, one for each,
/// at the same index.
fn create_run_block(instruction_items: &[CodeInstruction]) -> Rc<[RunInstruction]> {
    let mut run_instruction_items: Vec<RunInstruction> = instruction_items
        .iter()
        .map(|&code_instruction| create_run_instruction(code_instruction))
        .collect();
    // `$name++` just before `$name < <whole number>` (the end of a
    // `for`): both in one step. The jump stays where it is, for the jump
    // into the loop's test.
    for instruction_index in 1..instruction_items.len() {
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
            };
        }
    }
    run_instruction_items.into()
}

fn create_run_instruction(code_instruction: CodeInstruction) -> RunInstruction {
    match code_instruction {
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
            arithmetic_operator,
            target_slot,
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand: ValueOperand::ConstantValue(right_number),
        } => RunInstruction::ArithmeticConstant {
            arithmetic_operator,
            target_slot,
            left_slot,
            right_number,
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
        CodeInstruction::RandomInto {
            minimum_operand,
            maximum_operand,
            ..
        } => [Some(minimum_operand), Some(maximum_operand)],
        CodeInstruction::CopyValue { source_operand, .. }
        | CodeInstruction::NotValue { source_operand, .. } => [Some(source_operand), None],
        CodeInstruction::JumpIfValue {
            condition_operand, ..
        } => [Some(condition_operand), None],
        CodeInstruction::EchoValue { echo_operand } => [Some(echo_operand), None],
        _ => [None, None],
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
    use super::{RunInstruction, RunStop, create_run_block, run_script_program};
    use crate::random_source::RandomSource;
    use crate::script_bytecode::{CodeInstruction, ValueOperand, compile_bytecode};
    use crate::script_reader::read_script_source;
    use crate::value_rules::StepDirection;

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
            CodeInstruction::StepSlot {
                variable_slot: 0,
                step_direction: StepDirection::StepUp,
            },
            CodeInstruction::JumpIfLess {
                left_operand: ValueOperand::SlotValue(1),
                right_operand: ValueOperand::ConstantValue(3),
                target_index: 0,
            },
        ]);
        assert_eq!(
            other_items[0],
            RunInstruction::GeneralStep(CodeInstruction::StepSlot {
                variable_slot: 0,
                step_direction: StepDirection::StepUp,
            })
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
            Err(
                "nphp: error: the variable $b is read before it has a value in t.php on line 4"
                    .into()
            )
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
        ] {
            // Once with values written in the script, once in variables.
            assert_eq!(
                run_source_text(&format!("<?php echo {expression_text};")),
                Ok(php_output.to_string()),
                "{expression_text}"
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
        // The right side is left alone when the left decides.
        assert_eq!(
            run_source_text("<?php echo 0 && $nope; echo 1 || $nope;"),
            Ok("1".into())
        );
        assert_eq!(
            run_source_text("<?php\necho 1 && $nope;"),
            Err(
                "nphp: error: the variable $nope is read before it has a value in t.php on line 2"
                    .into()
            )
        );
    }

    #[test]
    fn stops_where_php_would_go_on() {
        assert_eq!(
            run_source_text("<?php\necho 1;\necho 7 /\n 0;"),
            Err("nphp: error: division by zero in t.php on line 3".into())
        );
        assert_eq!(
            run_source_text("<?php\n$a = 7.5;\necho 1;\necho $a % 2;"),
            Err(
                "nphp: error: implicit conversion from float 7.5 to int loses precision in t.php on line 4"
                    .into()
            )
        );
        assert_eq!(
            run_source_text("<?php\n$n = null;\n$n--;"),
            Err(
                "nphp: error: -- on a value of type null, which nphp doesn't support in t.php on line 3"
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
