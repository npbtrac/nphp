//! Running compiled bytecode.
//!
//! The VM keeps one frame per running function: its variable slots, its
//! temporaries, and its constants turned into runtime values. It runs
//! instructions in order, following jumps, until the function returns,
//! the script calls `exit`, or an exception nobody catches stops it.

use std::io::Write;

use nphp_compiler::bytecode::{
    CastTarget, CompiledFunction, CompiledScript, ConstantValue, Instruction, Operand, StepKind,
};
use nphp_runtime::value_conversion::{convert_to_bool, convert_to_float, convert_to_int};
use nphp_runtime::{PhpString, PhpValue, RuntimeDiagnostic};

use crate::builtin_registry::{
    BuiltinFunction, find_builtin_constant, find_builtin_function, format_var_dump,
};
use crate::error_output::{
    ErrorDisplay, VmSetting, format_diagnostic_message, format_uncaught_message,
};
use crate::value_operation::{
    ThrownError, compute_binary_operation, compute_unary_operation, convert_operand_to_string,
    step_value,
};

/// How a script ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunOutcome {
    /// The process exit code: 0 normally, the `exit()` status, or 255
    /// after an uncaught exception.
    pub exit_code: u8,
}

/// Runs a compiled script, writing its output to `standard_output` and
/// error messages where `display_errors` says.
pub fn run_script(
    compiled_script: &CompiledScript,
    script_path: &str,
    vm_setting: &VmSetting,
    standard_output: &mut dyn Write,
) -> RunOutcome {
    let mut script_runner = ScriptRunner {
        vm_setting,
        script_path,
        standard_output,
        silence_depth: 0,
        diagnostic_items: Vec::new(),
    };
    let run_stop = script_runner.run_function(&compiled_script.main_function);
    let exit_code = match run_stop {
        RunStop::Returned => 0,
        RunStop::Exited(exit_code) => exit_code,
        RunStop::Thrown(thrown_error, line_number) => {
            let message_text = format_uncaught_message(
                thrown_error.class_name,
                &thrown_error.error_message,
                script_path,
                line_number,
            );
            script_runner.write_error_text(&message_text);
            255
        }
        RunStop::OutputClosed => 0,
    };
    let _ = script_runner.standard_output.flush();
    RunOutcome { exit_code }
}

/// Why a function stopped running.
enum RunStop {
    Returned,
    Exited(u8),
    /// An uncaught exception, and the line it was thrown on.
    Thrown(ThrownError, u32),
    /// Writing output failed (the reader went away).
    OutputClosed,
}

/// The state of one running function.
struct FunctionFrame {
    variable_slot_items: Vec<Option<PhpValue>>,
    temporary_slot_items: Vec<PhpValue>,
    constant_value_items: Vec<PhpValue>,
}

struct ScriptRunner<'run> {
    vm_setting: &'run VmSetting,
    script_path: &'run str,
    standard_output: &'run mut dyn Write,
    /// How many `@` operators are active.
    silence_depth: u32,
    diagnostic_items: Vec<RuntimeDiagnostic>,
}

impl ScriptRunner<'_> {
    fn run_function(&mut self, compiled_function: &CompiledFunction) -> RunStop {
        let mut function_frame = FunctionFrame {
            variable_slot_items: vec![None; compiled_function.variable_name_items.len()],
            temporary_slot_items: vec![PhpValue::Null; compiled_function.temporary_count as usize],
            constant_value_items: compiled_function
                .constant_items
                .iter()
                .map(convert_constant_value)
                .collect(),
        };
        let mut instruction_index = 0usize;
        loop {
            let line_number = compiled_function.line_number_items[instruction_index];
            let step_result = self.run_instruction(
                compiled_function,
                &mut function_frame,
                &compiled_function.instruction_items[instruction_index],
                line_number,
            );
            self.flush_diagnostic_items(line_number);
            match step_result {
                Ok(InstructionFlow::Next) => instruction_index += 1,
                Ok(InstructionFlow::JumpTo(target_index)) => {
                    instruction_index = target_index as usize
                }
                Ok(InstructionFlow::Stop(run_stop)) => return run_stop,
                Err(thrown_error) => return RunStop::Thrown(thrown_error, line_number),
            }
        }
    }

    fn run_instruction(
        &mut self,
        compiled_function: &CompiledFunction,
        function_frame: &mut FunctionFrame,
        instruction: &Instruction,
        line_number: u32,
    ) -> Result<InstructionFlow, ThrownError> {
        let runtime_setting = self.vm_setting.runtime_setting;
        match instruction {
            Instruction::Echo { value_operand } => {
                let php_value =
                    self.read_operand(compiled_function, function_frame, *value_operand);
                let string_value = convert_operand_to_string(
                    &php_value,
                    &runtime_setting,
                    &mut self.diagnostic_items,
                )?;
                // Warnings raised while converting come before the text.
                self.flush_diagnostic_items(line_number);
                if !self.write_output_bytes(string_value.get_byte_slice()) {
                    return Ok(InstructionFlow::Stop(RunStop::OutputClosed));
                }
            }
            Instruction::Print {
                value_operand,
                result_slot,
            } => {
                let php_value =
                    self.read_operand(compiled_function, function_frame, *value_operand);
                let string_value = convert_operand_to_string(
                    &php_value,
                    &runtime_setting,
                    &mut self.diagnostic_items,
                )?;
                self.flush_diagnostic_items(line_number);
                if !self.write_output_bytes(string_value.get_byte_slice()) {
                    return Ok(InstructionFlow::Stop(RunStop::OutputClosed));
                }
                function_frame.temporary_slot_items[*result_slot as usize] = PhpValue::Int(1);
            }
            Instruction::Assign {
                variable_slot,
                value_operand,
                result_slot,
            } => {
                let php_value =
                    self.read_operand(compiled_function, function_frame, *value_operand);
                if let Some(result_slot) = result_slot {
                    function_frame.temporary_slot_items[*result_slot as usize] = php_value.clone();
                }
                function_frame.variable_slot_items[*variable_slot as usize] = Some(php_value);
            }
            Instruction::CompoundAssign {
                binary_operator,
                variable_slot,
                value_operand,
                result_slot,
            } => {
                let current_value = self.read_operand(
                    compiled_function,
                    function_frame,
                    Operand::Variable(*variable_slot),
                );
                let right_value =
                    self.read_operand(compiled_function, function_frame, *value_operand);
                let new_value = compute_binary_operation(
                    *binary_operator,
                    &current_value,
                    &right_value,
                    &runtime_setting,
                    &mut self.diagnostic_items,
                )?;
                if let Some(result_slot) = result_slot {
                    function_frame.temporary_slot_items[*result_slot as usize] = new_value.clone();
                }
                function_frame.variable_slot_items[*variable_slot as usize] = Some(new_value);
            }
            Instruction::CoalesceAssignJump {
                variable_slot,
                result_slot,
                end_index,
            } => {
                if let Some(current_value) =
                    &function_frame.variable_slot_items[*variable_slot as usize]
                    && !matches!(current_value.resolve_reference(), PhpValue::Null)
                {
                    if let Some(result_slot) = result_slot {
                        function_frame.temporary_slot_items[*result_slot as usize] =
                            current_value.resolve_reference();
                    }
                    return Ok(InstructionFlow::JumpTo(*end_index));
                }
            }
            Instruction::StepVariable {
                step_kind,
                variable_slot,
                result_slot,
            } => {
                let current_value =
                    match &function_frame.variable_slot_items[*variable_slot as usize] {
                        Some(current_value) => current_value.resolve_reference(),
                        None => {
                            self.report_undefined_variable(compiled_function, *variable_slot);
                            PhpValue::Null
                        }
                    };
                let new_value = step_value(*step_kind, &current_value, &mut self.diagnostic_items)?;
                if let Some(result_slot) = result_slot {
                    let is_prefix =
                        matches!(step_kind, StepKind::PreIncrement | StepKind::PreDecrement);
                    function_frame.temporary_slot_items[*result_slot as usize] = if is_prefix {
                        new_value.clone()
                    } else {
                        current_value
                    };
                }
                function_frame.variable_slot_items[*variable_slot as usize] = Some(new_value);
            }
            Instruction::Binary {
                binary_operator,
                left_operand,
                right_operand,
                result_slot,
            } => {
                let left_value =
                    self.read_operand(compiled_function, function_frame, *left_operand);
                let right_value =
                    self.read_operand(compiled_function, function_frame, *right_operand);
                let result_value = compute_binary_operation(
                    *binary_operator,
                    &left_value,
                    &right_value,
                    &runtime_setting,
                    &mut self.diagnostic_items,
                )?;
                function_frame.temporary_slot_items[*result_slot as usize] = result_value;
            }
            Instruction::Unary {
                unary_operator,
                value_operand,
                result_slot,
            } => {
                let php_value =
                    self.read_operand(compiled_function, function_frame, *value_operand);
                let result_value = compute_unary_operation(
                    *unary_operator,
                    &php_value,
                    &runtime_setting,
                    &mut self.diagnostic_items,
                )?;
                function_frame.temporary_slot_items[*result_slot as usize] = result_value;
            }
            Instruction::Cast {
                cast_target,
                value_operand,
                result_slot,
            } => {
                let php_value =
                    self.read_operand(compiled_function, function_frame, *value_operand);
                let result_value = match cast_target {
                    CastTarget::Bool => {
                        PhpValue::Bool(convert_to_bool(&php_value, &mut self.diagnostic_items))
                    }
                    CastTarget::Int => {
                        PhpValue::Int(convert_to_int(&php_value, &mut self.diagnostic_items))
                    }
                    CastTarget::Float => {
                        PhpValue::Float(convert_to_float(&php_value, &mut self.diagnostic_items))
                    }
                    CastTarget::String => PhpValue::String(convert_operand_to_string(
                        &php_value,
                        &runtime_setting,
                        &mut self.diagnostic_items,
                    )?),
                };
                function_frame.temporary_slot_items[*result_slot as usize] = result_value;
            }
            Instruction::Copy {
                value_operand,
                result_slot,
            } => {
                let php_value =
                    self.read_operand(compiled_function, function_frame, *value_operand);
                function_frame.temporary_slot_items[*result_slot as usize] = php_value;
            }
            Instruction::ToBool {
                value_operand,
                result_slot,
            } => {
                let php_value =
                    self.read_operand(compiled_function, function_frame, *value_operand);
                function_frame.temporary_slot_items[*result_slot as usize] =
                    PhpValue::Bool(convert_to_bool(&php_value, &mut self.diagnostic_items));
            }
            Instruction::Jump { target_index } => {
                return Ok(InstructionFlow::JumpTo(*target_index));
            }
            Instruction::JumpIfFalse {
                condition_operand,
                target_index,
            } => {
                let php_value =
                    self.read_operand(compiled_function, function_frame, *condition_operand);
                if !convert_to_bool(&php_value, &mut self.diagnostic_items) {
                    return Ok(InstructionFlow::JumpTo(*target_index));
                }
            }
            Instruction::JumpIfTrue {
                condition_operand,
                target_index,
            } => {
                let php_value =
                    self.read_operand(compiled_function, function_frame, *condition_operand);
                if convert_to_bool(&php_value, &mut self.diagnostic_items) {
                    return Ok(InstructionFlow::JumpTo(*target_index));
                }
            }
            Instruction::CoalesceJump {
                value_operand,
                result_slot,
                end_index,
            } => {
                let php_value = self.read_operand_quietly(function_frame, *value_operand);
                if !matches!(php_value, PhpValue::Null) {
                    function_frame.temporary_slot_items[*result_slot as usize] = php_value;
                    return Ok(InstructionFlow::JumpTo(*end_index));
                }
            }
            Instruction::IssetVariable {
                variable_slot,
                result_slot,
            } => {
                let is_set = !matches!(
                    self.read_operand_quietly(function_frame, Operand::Variable(*variable_slot)),
                    PhpValue::Null
                );
                function_frame.temporary_slot_items[*result_slot as usize] = PhpValue::Bool(is_set);
            }
            Instruction::EmptyVariable {
                variable_slot,
                result_slot,
            } => {
                let php_value =
                    self.read_operand_quietly(function_frame, Operand::Variable(*variable_slot));
                function_frame.temporary_slot_items[*result_slot as usize] =
                    PhpValue::Bool(!convert_to_bool(&php_value, &mut self.diagnostic_items));
            }
            Instruction::EmptyValue {
                value_operand,
                result_slot,
            } => {
                let php_value =
                    self.read_operand(compiled_function, function_frame, *value_operand);
                function_frame.temporary_slot_items[*result_slot as usize] =
                    PhpValue::Bool(!convert_to_bool(&php_value, &mut self.diagnostic_items));
            }
            Instruction::UnsetVariable { variable_slot } => {
                let old_value = function_frame.variable_slot_items[*variable_slot as usize].take();
                drop(old_value);
            }
            Instruction::FetchConstant {
                name_index,
                result_slot,
            } => {
                let constant_name = read_constant_name(compiled_function, *name_index);
                let Some(constant_value) = find_builtin_constant(constant_name) else {
                    return Err(ThrownError::create_error(
                        "Error",
                        format!(
                            "Undefined constant \"{}\"",
                            String::from_utf8_lossy(constant_name)
                        ),
                    ));
                };
                function_frame.temporary_slot_items[*result_slot as usize] = constant_value;
            }
            Instruction::CallFunction {
                name_index,
                argument_items,
                result_slot,
            } => {
                let function_name = read_constant_name(compiled_function, *name_index);
                let Some(builtin_function) =
                    find_builtin_function(&function_name.to_ascii_lowercase())
                else {
                    return Err(ThrownError::create_error(
                        "Error",
                        format!(
                            "Call to undefined function {}()",
                            String::from_utf8_lossy(function_name)
                        ),
                    ));
                };
                let argument_value_items: Vec<PhpValue> = argument_items
                    .iter()
                    .map(|argument_operand| {
                        self.read_operand(compiled_function, function_frame, *argument_operand)
                    })
                    .collect();
                self.flush_diagnostic_items(line_number);
                let result_value = match builtin_function {
                    BuiltinFunction::VarDump => {
                        for argument_value in &argument_value_items {
                            if !self.write_output_bytes(&format_var_dump(
                                argument_value,
                                &runtime_setting,
                            )) {
                                return Ok(InstructionFlow::Stop(RunStop::OutputClosed));
                            }
                        }
                        PhpValue::Null
                    }
                };
                if let Some(result_slot) = result_slot {
                    function_frame.temporary_slot_items[*result_slot as usize] = result_value;
                }
            }
            Instruction::BeginSilence => self.silence_depth += 1,
            Instruction::EndSilence => self.silence_depth = self.silence_depth.saturating_sub(1),
            Instruction::Exit { value_operand } => {
                let exit_code = match value_operand {
                    None => 0,
                    Some(value_operand) => {
                        match self.read_operand(compiled_function, function_frame, *value_operand) {
                            PhpValue::Int(exit_status) => exit_status as u8,
                            PhpValue::String(exit_message) => {
                                if !self.write_output_bytes(exit_message.get_byte_slice()) {
                                    return Ok(InstructionFlow::Stop(RunStop::OutputClosed));
                                }
                                0
                            }
                            other_value => {
                                let message_text = convert_operand_to_string(
                                    &other_value,
                                    &runtime_setting,
                                    &mut self.diagnostic_items,
                                )?;
                                if !self.write_output_bytes(message_text.get_byte_slice()) {
                                    return Ok(InstructionFlow::Stop(RunStop::OutputClosed));
                                }
                                0
                            }
                        }
                    }
                };
                return Ok(InstructionFlow::Stop(RunStop::Exited(exit_code)));
            }
            Instruction::Return { value_operand } => {
                if let Some(value_operand) = value_operand {
                    let _ = self.read_operand(compiled_function, function_frame, *value_operand);
                }
                return Ok(InstructionFlow::Stop(RunStop::Returned));
            }
        }
        Ok(InstructionFlow::Next)
    }

    /// The value of an operand; an unset variable warns and reads as null.
    fn read_operand(
        &mut self,
        compiled_function: &CompiledFunction,
        function_frame: &FunctionFrame,
        operand: Operand,
    ) -> PhpValue {
        match operand {
            Operand::Variable(variable_slot) => {
                match &function_frame.variable_slot_items[variable_slot as usize] {
                    Some(php_value) => php_value.resolve_reference(),
                    None => {
                        self.report_undefined_variable(compiled_function, variable_slot);
                        PhpValue::Null
                    }
                }
            }
            Operand::Temporary(temporary_slot) => {
                function_frame.temporary_slot_items[temporary_slot as usize].clone()
            }
            Operand::Constant(constant_index) => {
                function_frame.constant_value_items[constant_index as usize].clone()
            }
        }
    }

    /// Like [`Self::read_operand`], but an unset variable is just null
    /// (`isset()`, `??`).
    fn read_operand_quietly(&self, function_frame: &FunctionFrame, operand: Operand) -> PhpValue {
        match operand {
            Operand::Variable(variable_slot) => function_frame.variable_slot_items
                [variable_slot as usize]
                .as_ref()
                .map(PhpValue::resolve_reference)
                .unwrap_or_default(),
            Operand::Temporary(temporary_slot) => {
                function_frame.temporary_slot_items[temporary_slot as usize].clone()
            }
            Operand::Constant(constant_index) => {
                function_frame.constant_value_items[constant_index as usize].clone()
            }
        }
    }

    fn report_undefined_variable(
        &mut self,
        compiled_function: &CompiledFunction,
        variable_slot: u32,
    ) {
        let variable_name =
            String::from_utf8_lossy(&compiled_function.variable_name_items[variable_slot as usize]);
        self.diagnostic_items
            .push(RuntimeDiagnostic::create_warning(format!(
                "Undefined variable ${variable_name}"
            )));
    }

    /// Shows the collected warnings, as PHP does: each one right after the
    /// operation that raised it.
    fn flush_diagnostic_items(&mut self, line_number: u32) {
        if self.diagnostic_items.is_empty() {
            return;
        }
        let diagnostic_items = std::mem::take(&mut self.diagnostic_items);
        if self.silence_depth > 0 {
            return;
        }
        for runtime_diagnostic in diagnostic_items {
            if !self
                .vm_setting
                .is_level_reported(runtime_diagnostic.diagnostic_level)
            {
                continue;
            }
            let message_text = format_diagnostic_message(
                runtime_diagnostic.diagnostic_level,
                &runtime_diagnostic.diagnostic_message,
                self.script_path,
                line_number,
            );
            self.write_error_text(&message_text);
        }
    }

    fn write_error_text(&mut self, message_text: &str) {
        match self.vm_setting.error_display {
            ErrorDisplay::Hidden => {}
            ErrorDisplay::StandardOutput => {
                let _ = self.standard_output.write_all(message_text.as_bytes());
            }
            ErrorDisplay::StandardError => {
                let _ = self.standard_output.flush();
                let _ =
                    std::io::stderr().write_all(message_text.trim_start_matches('\n').as_bytes());
            }
        }
    }

    /// Writes script output; false when the reader has gone away.
    fn write_output_bytes(&mut self, output_byte_slice: &[u8]) -> bool {
        self.standard_output.write_all(output_byte_slice).is_ok()
    }
}

/// What to do after an instruction.
enum InstructionFlow {
    Next,
    JumpTo(u32),
    Stop(RunStop),
}

fn convert_constant_value(constant_value: &ConstantValue) -> PhpValue {
    match constant_value {
        ConstantValue::Null => PhpValue::Null,
        ConstantValue::Bool(bool_value) => PhpValue::Bool(*bool_value),
        ConstantValue::Int(int_value) => PhpValue::Int(*int_value),
        ConstantValue::Float(float_value) => PhpValue::Float(*float_value),
        ConstantValue::String(string_byte_box) => {
            PhpValue::String(PhpString::from(&string_byte_box[..]))
        }
    }
}

fn read_constant_name(compiled_function: &CompiledFunction, name_index: u32) -> &[u8] {
    match &compiled_function.constant_items[name_index as usize] {
        ConstantValue::String(name_byte_box) => name_byte_box,
        other_constant => unreachable!("a name constant is a string, got {other_constant:?}"),
    }
}
