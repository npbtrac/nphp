//! Dynamic features: `$$name`, `$GLOBALS` and `eval()`.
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
use nphp_runtime::{ArrayKey, PhpArray, PhpString, PhpValue, RuntimeDiagnostic};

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
                is_global_lookup,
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
                let variable_value = {
                    let scope_frame = self.find_scope_frame(current_frame, *is_global_lookup);
                    let slot_index = scope_frame
                        .get_slot_name_items()
                        .iter()
                        .position(|slot_name| **slot_name == *variable_name.get_byte_slice());
                    slot_index
                        .and_then(|slot_index| scope_frame.variable_slot_items[slot_index].clone())
                };
                let variable_value = match variable_value {
                    Some(variable_value) => variable_value.resolve_reference(),
                    None if variable_name.get_byte_slice() == b"this" && !is_global_lookup => {
                        current_frame
                            .this_object
                            .clone()
                            .map(PhpValue::Object)
                            .unwrap_or_default()
                    }
                    None => {
                        if !is_quiet {
                            let scope_word = if *is_global_lookup { "global " } else { "" };
                            self.diagnostic_items
                                .push(RuntimeDiagnostic::create_warning(format!(
                                    "Undefined {scope_word}variable ${}",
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
                is_global_lookup,
                variable_slot,
            } => {
                let variable_name = self.read_variable_name(
                    compiled_function,
                    current_frame,
                    *name_operand,
                    line_number,
                )?;
                if variable_name.get_byte_slice() == b"this" && !is_global_lookup {
                    return Err(ThrownError::create_error("Error", "Cannot re-assign $this").into());
                }
                let variable_reference = {
                    let scope_frame = self.find_scope_frame(current_frame, *is_global_lookup);
                    let slot_index =
                        scope_frame.find_or_add_variable(variable_name.get_byte_slice());
                    make_index_reference(scope_frame, slot_index)
                };
                *current_frame.get_slot_mut(*variable_slot) =
                    Some(PhpValue::Reference(variable_reference));
            }
            Instruction::AssignVariableReference {
                name_operand,
                is_global_lookup,
                reference_slot,
            } => {
                let variable_name = self.read_variable_name(
                    compiled_function,
                    current_frame,
                    *name_operand,
                    line_number,
                )?;
                if variable_name.get_byte_slice() == b"this" && !is_global_lookup {
                    return Err(ThrownError::create_error("Error", "Cannot re-assign $this").into());
                }
                let bound_value = current_frame.get_slot(*reference_slot).clone();
                let scope_frame = self.find_scope_frame(current_frame, *is_global_lookup);
                let slot_index = scope_frame.find_or_add_variable(variable_name.get_byte_slice());
                let old_value = std::mem::replace(
                    &mut scope_frame.variable_slot_items[slot_index],
                    bound_value,
                );
                drop(old_value);
            }
            Instruction::UnsetVariableVariable {
                name_operand,
                is_global_lookup,
            } => {
                let variable_name = self.read_variable_name(
                    compiled_function,
                    current_frame,
                    *name_operand,
                    line_number,
                )?;
                let old_value = {
                    let scope_frame = self.find_scope_frame(current_frame, *is_global_lookup);
                    scope_frame
                        .get_slot_name_items()
                        .iter()
                        .position(|slot_name| **slot_name == *variable_name.get_byte_slice())
                        .and_then(|slot_index| scope_frame.variable_slot_items[slot_index].take())
                };
                drop(old_value);
            }
            Instruction::FetchGlobalsArray { result_slot } => {
                let globals_array = {
                    let scope_frame = self.find_scope_frame(current_frame, true);
                    build_globals_array(scope_frame)
                };
                current_frame.temporary_slot_items[*result_slot as usize] =
                    PhpValue::Array(globals_array);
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

    /// The frame whose variables `$$name` (or, with `is_global_lookup`,
    /// `$GLOBALS[name]`) uses: the running one, or the one holding the
    /// global variables (the main script, or a file it included that is
    /// running).
    fn find_scope_frame<'frame>(
        &'frame mut self,
        current_frame: &'frame mut CallFrame,
        is_global_lookup: bool,
    ) -> &'frame mut CallFrame {
        if !is_global_lookup || current_frame.is_global_scope {
            return current_frame;
        }
        self.frame_items
            .iter_mut()
            .rev()
            .find(|call_frame| call_frame.is_global_scope)
            .expect("the main script's frame is at the bottom of the stack")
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
        if let Some(compiled_script) = self.find_reusable_unit(&unit_path, &source_code) {
            return self.enter_compiled_unit(
                current_frame,
                compiled_script,
                unit_path,
                "eval",
                result_slot,
                line_number,
            );
        }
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
        self.keep_loaded_unit(&compiled_script);
        // php-src compiles eval'd code every time: an anonymous class in it
        // is a new class each time, so such code isn't reused.
        if !compiled_script
            .class_items
            .iter()
            .any(|compiled_class| compiled_class.is_anonymous)
        {
            self.remember_reusable_unit(&unit_path, &source_code, &compiled_script);
        }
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

/// `$GLOBALS`: a copy of the global variables, as php-src's
/// `zend_proptable_to_symtable()` makes it. A numeric name becomes an int
/// key, and a variable that is a reference only for itself is copied as a
/// plain value.
fn build_globals_array(global_frame: &mut CallFrame) -> PhpArray {
    let mut globals_array = PhpArray::create_empty();
    let name_items = global_frame.get_slot_name_items().clone();
    for (slot_index, variable_name) in name_items.iter().enumerate() {
        if variable_name.first() == Some(&0) {
            continue;
        }
        let Some(variable_value) = &global_frame.variable_slot_items[slot_index] else {
            continue;
        };
        let element_value = match variable_value {
            PhpValue::Reference(variable_reference)
                if variable_reference.get_binding_count() == 1 =>
            {
                variable_reference.get_value()
            }
            other_value => other_value.clone(),
        };
        globals_array.set_value(
            ArrayKey::create_from_string(PhpString::from(&variable_name[..])),
            element_value,
        );
    }
    globals_array
}
