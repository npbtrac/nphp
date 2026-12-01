//! Dynamic features: `$$name` and `eval()`.
//!
//! `$$name` finds a variable by name when the code runs. Reading it looks
//! the name up in the frame's variables. Writing first binds a hidden
//! slot (one the compiler made for this write) to the named variable as a
//! reference, so the write itself is an ordinary variable write.
//!
//! `eval()` compiles its code as a unit of its own (named like PHP's
//! `/path/file.php(3) : eval()'d code`) and runs it with the current
//! variables, as `include` does.

use std::rc::Rc;
use std::sync::Arc;

use nphp_compiler::bytecode::{CompiledFunction, Instruction};
use nphp_runtime::{PhpString, PhpValue, RuntimeDiagnostic};

use super::{CallFrame, InstructionFlow, RaisedError, RunStop, ScriptRunner, make_index_reference};
use crate::value_operation::ThrownError;

impl ScriptRunner<'_> {
    /// `$$name`, `unset($$name)` and `eval()`.
    pub(super) fn run_dynamic_instruction(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        instruction: &Instruction,
        line_number: u32,
    ) -> Result<InstructionFlow, RaisedError> {
        match instruction {
            Instruction::FetchVariableVariable {
                name_operand,
                is_quiet,
                is_name_quiet,
                result_slot,
            } => {
                let variable_name = if *is_name_quiet {
                    let name_value = super::read_operand_quietly(current_frame, *name_operand);
                    self.convert_value_to_text(current_frame, &name_value, line_number)?
                } else {
                    self.read_variable_name(
                        compiled_function,
                        current_frame,
                        *name_operand,
                        line_number,
                    )?
                };
                let slot_index = current_frame
                    .get_slot_name_items()
                    .iter()
                    .position(|slot_name| **slot_name == *variable_name.get_byte_slice());
                let variable_value = slot_index
                    .and_then(|slot_index| current_frame.variable_slot_items[slot_index].clone());
                let variable_value = match variable_value {
                    Some(variable_value) => variable_value.resolve_reference(),
                    None if variable_name.get_byte_slice() == b"this" => current_frame
                        .this_object
                        .clone()
                        .map(PhpValue::Object)
                        .unwrap_or_default(),
                    None => {
                        if !is_quiet {
                            self.diagnostic_items
                                .push(RuntimeDiagnostic::create_warning(format!(
                                    "Undefined variable ${}",
                                    variable_name.convert_to_lossy_text()
                                )));
                        }
                        PhpValue::Null
                    }
                };
                current_frame.temporary_slot_items[*result_slot as usize] = variable_value;
            }
            Instruction::BindVariableVariable {
                name_operand,
                variable_slot,
            } => {
                let variable_name = self.read_variable_name(
                    compiled_function,
                    current_frame,
                    *name_operand,
                    line_number,
                )?;
                if variable_name.get_byte_slice() == b"this" {
                    return Err(ThrownError::create_error("Error", "Cannot re-assign $this").into());
                }
                let slot_index = current_frame.find_or_add_variable(variable_name.get_byte_slice());
                let variable_reference = make_index_reference(current_frame, slot_index);
                *current_frame.get_slot_mut(*variable_slot) =
                    Some(PhpValue::Reference(variable_reference));
            }
            Instruction::UnsetVariableVariable { name_operand } => {
                let variable_name = self.read_variable_name(
                    compiled_function,
                    current_frame,
                    *name_operand,
                    line_number,
                )?;
                if let Some(slot_index) = current_frame
                    .get_slot_name_items()
                    .iter()
                    .position(|slot_name| **slot_name == *variable_name.get_byte_slice())
                {
                    let old_value = current_frame.variable_slot_items[slot_index].take();
                    drop(old_value);
                }
            }
            Instruction::Eval {
                code_operand,
                result_slot,
            } => {
                let code_value = self.read_operand(compiled_function, current_frame, *code_operand);
                let code_text =
                    self.convert_value_to_text(current_frame, &code_value, line_number)?;
                return self.evaluate_code(current_frame, &code_text, *result_slot, line_number);
            }
            other_instruction => unreachable!("not a dynamic instruction: {other_instruction:?}"),
        }
        Ok(InstructionFlow::Next)
    }

    /// The name in `$$name`, as a string.
    fn read_variable_name(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        name_operand: nphp_compiler::bytecode::Operand,
        line_number: u32,
    ) -> Result<PhpString, RaisedError> {
        let name_value = self.read_operand(compiled_function, current_frame, name_operand);
        self.convert_value_to_text(current_frame, &name_value, line_number)
    }

    /// `eval($code)`.
    fn evaluate_code(
        &mut self,
        current_frame: &mut CallFrame,
        code_text: &PhpString,
        result_slot: u32,
        line_number: u32,
    ) -> Result<InstructionFlow, RaisedError> {
        let unit_path: Rc<str> = Rc::from(
            format!(
                "{}({line_number}) : eval()'d code",
                current_frame.function_handle.unit_path
            )
            .as_str(),
        );
        let mut source_code = b"<?php ".to_vec();
        source_code.extend_from_slice(code_text.get_byte_slice());
        let parse_result = nphp_syntax::parse_source(&source_code);
        if let Some(first_error) = parse_result.error_items.first() {
            // A syntax error in eval'd code is a `ParseError` exception.
            let error_line = nphp_syntax::LineIndex::new(&source_code)
                .find_line_column(first_error.source_span.start_offset)
                .0;
            let thrown_object = self.create_error_object(
                &ThrownError::create_error("ParseError", first_error.error_message.clone()),
                None,
                current_frame,
                line_number,
            );
            thrown_object.write_property(
                PhpString::from("\0*\0file"),
                PhpValue::String(PhpString::from(&*unit_path)),
            );
            thrown_object.write_property(
                PhpString::from("\0*\0line"),
                PhpValue::Int(i64::from(error_line)),
            );
            return Err(RaisedError::from_object(thrown_object));
        }
        let mut compiled_script = match crate::unit_check::compile_unit(
            &parse_result.source_file,
            &source_code,
            &unit_path,
            self.vm_setting.is_unit_round_trip,
        ) {
            Ok(compiled_script) => compiled_script,
            Err(nphp_compiler::CompileError::Fatal {
                error_message,
                line_number: error_line,
            }) => {
                let trace_text = self.format_trace_text(None, current_frame);
                return Ok(InstructionFlow::Stop(RunStop::Fatal(
                    error_message,
                    error_line,
                    trace_text,
                    unit_path,
                )));
            }
            Err(nphp_compiler::CompileError::Unsupported {
                feature_name,
                line_number: error_line,
            }) => {
                return Ok(InstructionFlow::Stop(RunStop::Unsupported(format!(
                    "nphp: not supported yet: {feature_name} in {unit_path} on line {error_line}"
                ))));
            }
        };
        // Unlike an included file, eval'd code gives null when it doesn't
        // return a value.
        if let Some(Instruction::Return { value_operand }) =
            compiled_script.main_function.instruction_items.last_mut()
        {
            *value_operand = None;
        }
        let compiled_script = Arc::new(compiled_script);
        self.loaded_unit_items.push(compiled_script.clone());
        self.enter_compiled_unit(
            current_frame,
            compiled_script,
            unit_path,
            "eval",
            result_slot,
            line_number,
        )
    }
}
