//! Running compiled bytecode.
//!
//! The VM keeps a stack of frames, one per running function: its variable
//! slots, its temporaries and its constants. The call stack is data, not
//! Rust recursion, so deep PHP recursion can't overflow the Rust stack.
//!
//! The VM runs the top frame's instructions in order, following jumps. A
//! call pushes a new frame; `return` pops it and hands the value back to
//! the caller. The script ends when the bottom frame (the file's top
//! level) returns, when it calls `exit`, or when an exception nobody
//! catches stops it.

use std::collections::HashMap;
use std::io::Write;
use std::rc::Rc;
use std::sync::Arc;

use nphp_compiler::bytecode::{
    CastTarget, CompiledFunction, CompiledScript, ConstantValue, Instruction, Operand,
    ParameterInfo, StepKind, ValueSource,
};
use nphp_runtime::float_format::format_float_with_zero_fraction;
use nphp_runtime::value_conversion::{convert_to_bool, convert_to_float, convert_to_int};
use nphp_runtime::{
    ArrayKey, DiagnosticLevel, PhpArray, PhpReference, PhpString, PhpValue, RuntimeDiagnostic,
};

use crate::builtin_registry::{
    BuiltinFunction, find_builtin_constant, find_builtin_function, format_var_dump,
};
use crate::error_output::{
    ErrorDisplay, VmSetting, format_diagnostic_message, format_fatal_message,
    format_uncaught_message,
};
use crate::value_operation::{
    ThrownError, compute_binary_operation, compute_unary_operation, convert_operand_to_string,
    step_value,
};

/// How a script ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunOutcome {
    /// The process exit code: 0 normally, the `exit()` status, or 255
    /// after an uncaught exception or a fatal error.
    pub exit_code: u8,
}

/// Runs a compiled script, writing its output to `standard_output` and
/// error messages where `display_errors` says.
pub fn run_script(
    compiled_script: Arc<CompiledScript>,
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
        frame_items: Vec::new(),
        function_map: HashMap::new(),
        constant_cache_map: HashMap::new(),
        static_cell_map: HashMap::new(),
        extra_global_map: HashMap::new(),
    };
    for compile_diagnostic in &compiled_script.compile_diagnostic_items {
        let diagnostic_level = if compile_diagnostic.is_deprecation {
            DiagnosticLevel::Deprecated
        } else {
            DiagnosticLevel::Warning
        };
        script_runner.report_diagnostic(
            diagnostic_level,
            &compile_diagnostic.diagnostic_message,
            compile_diagnostic.line_number,
        );
    }
    for function_index in &compiled_script.early_function_items {
        let function_handle = FunctionHandle {
            compiled_script: compiled_script.clone(),
            function_index: Some(*function_index),
        };
        let lower_name = function_handle
            .get_function()
            .function_name
            .to_ascii_lowercase();
        script_runner
            .function_map
            .insert(lower_name, function_handle);
    }
    let main_frame = script_runner.create_frame(
        FunctionHandle {
            compiled_script,
            function_index: None,
        },
        None,
        0,
        Vec::new(),
    );
    script_runner.frame_items.push(main_frame);
    let run_stop = script_runner.run_frame_stack();
    let exit_code = match run_stop {
        RunStop::Returned => 0,
        RunStop::Exited(exit_code) => exit_code,
        RunStop::Thrown(uncaught_text) => {
            script_runner.write_error_text(&uncaught_text);
            255
        }
        RunStop::Fatal(error_message, line_number, trace_text) => {
            let message_text = format_fatal_message(
                &error_message,
                script_path,
                line_number,
                &trace_text,
                vm_setting,
            );
            script_runner.write_error_text(&message_text);
            255
        }
        RunStop::OutputClosed => 0,
    };
    let _ = script_runner.standard_output.flush();
    RunOutcome { exit_code }
}

/// A compiled function: the script it belongs to, and which function
/// (`None` for the script's top level).
#[derive(Clone)]
struct FunctionHandle {
    compiled_script: Arc<CompiledScript>,
    function_index: Option<u32>,
}

impl FunctionHandle {
    fn get_function(&self) -> &CompiledFunction {
        match self.function_index {
            Some(function_index) => &self.compiled_script.function_items[function_index as usize],
            None => &self.compiled_script.main_function,
        }
    }

    /// A key that identifies the function for caches.
    fn get_cache_key(&self) -> (usize, u32) {
        (
            Arc::as_ptr(&self.compiled_script) as usize,
            self.function_index.unwrap_or(u32::MAX),
        )
    }
}

/// Why the script stopped running.
enum RunStop {
    Returned,
    Exited(u8),
    /// An uncaught exception, with its full message.
    Thrown(String),
    /// A fatal error that isn't an exception, and its line.
    Fatal(String, u32, String),
    /// Writing output failed (the reader went away).
    OutputClosed,
}

/// What a call goes to.
#[derive(Clone)]
enum CallTarget {
    User(FunctionHandle),
    Builtin(BuiltinFunction),
}

/// A call whose arguments are being sent.
struct PendingCall {
    call_target: CallTarget,
    /// The name as written in the call, for messages.
    display_name: Vec<u8>,
    positional_items: Vec<PhpValue>,
    named_items: Vec<(Box<[u8]>, PhpValue)>,
}

/// One running function.
struct CallFrame {
    function_handle: FunctionHandle,
    instruction_index: usize,
    variable_slot_items: Vec<Option<PhpValue>>,
    temporary_slot_items: Vec<PhpValue>,
    constant_value_items: Rc<Vec<PhpValue>>,
    pending_call_items: Vec<PendingCall>,
    /// Where the caller wants the return value.
    return_slot: Option<u32>,
    /// The caller's line, for stack traces.
    call_line: u32,
    /// Which parameters were passed (for defaults).
    passed_parameter_items: Vec<bool>,
    /// The arguments as passed, for stack traces; named ones that a
    /// variadic parameter collected keep their name.
    trace_argument_items: Vec<TraceArgument>,
}

/// An argument as a stack trace shows it.
struct TraceArgument {
    argument_name: Option<Vec<u8>>,
    argument_value: PhpValue,
}

impl TraceArgument {
    fn create_positional(argument_value: PhpValue) -> Self {
        Self {
            argument_name: None,
            argument_value: argument_value.resolve_reference(),
        }
    }
}

/// An exception being raised, with where it came from.
struct RaisedError {
    thrown_error: ThrownError,
    /// A built-in function's own line in the stack trace
    /// (`#0 /path(3): var_dump()`).
    builtin_trace_entry: Option<String>,
}

impl From<ThrownError> for RaisedError {
    fn from(thrown_error: ThrownError) -> Self {
        Self {
            thrown_error,
            builtin_trace_entry: None,
        }
    }
}

/// What to do after an instruction.
enum InstructionFlow {
    Next,
    JumpTo(u32),
    /// Leave the current function with this value.
    Return(PhpValue),
    /// Start running a new frame (the current one continues after it).
    Enter(Box<CallFrame>),
    /// Enter a new frame and raise an error inside it at this line
    /// (missing arguments are reported from inside the callee).
    EnterAndRaise(Box<CallFrame>, RaisedError, u32),
    Stop(RunStop),
}

struct ScriptRunner<'run> {
    vm_setting: &'run VmSetting,
    script_path: &'run str,
    standard_output: &'run mut dyn Write,
    /// How many `@` operators are active.
    silence_depth: u32,
    diagnostic_items: Vec<RuntimeDiagnostic>,
    /// The call stack; the running frame is taken out while it runs.
    frame_items: Vec<CallFrame>,
    /// Declared functions, by lowercase name.
    function_map: HashMap<Vec<u8>, FunctionHandle>,
    /// Each function's constants as runtime values, made once.
    constant_cache_map: HashMap<(usize, u32), Rc<Vec<PhpValue>>>,
    /// `static $x` cells, by function and position.
    static_cell_map: HashMap<(usize, u32, u32), PhpReference>,
    /// Globals that the top level doesn't use by name, created by
    /// `global $x` inside a function.
    extra_global_map: HashMap<Vec<u8>, PhpReference>,
}

impl ScriptRunner<'_> {
    fn run_frame_stack(&mut self) -> RunStop {
        loop {
            let mut current_frame = self.frame_items.pop().expect("a frame is running");
            let function_handle = current_frame.function_handle.clone();
            let compiled_function = function_handle.get_function();
            let instruction_index = current_frame.instruction_index;
            let line_number = compiled_function.line_number_items[instruction_index];
            let step_result = self.run_instruction(
                compiled_function,
                &mut current_frame,
                &compiled_function.instruction_items[instruction_index],
                line_number,
            );
            self.flush_diagnostic_items(line_number);
            match step_result {
                Ok(InstructionFlow::Next) => {
                    current_frame.instruction_index += 1;
                    self.frame_items.push(current_frame);
                }
                Ok(InstructionFlow::JumpTo(target_index)) => {
                    current_frame.instruction_index = target_index as usize;
                    self.frame_items.push(current_frame);
                }
                Ok(InstructionFlow::Return(return_value)) => {
                    let return_slot = current_frame.return_slot;
                    drop(current_frame);
                    let Some(caller_frame) = self.frame_items.last_mut() else {
                        return RunStop::Returned;
                    };
                    if let Some(return_slot) = return_slot {
                        caller_frame.temporary_slot_items[return_slot as usize] = return_value;
                    }
                }
                Ok(InstructionFlow::Enter(callee_frame)) => {
                    current_frame.instruction_index += 1;
                    self.frame_items.push(current_frame);
                    self.frame_items.push(*callee_frame);
                }
                Ok(InstructionFlow::EnterAndRaise(callee_frame, raised_error, error_line)) => {
                    current_frame.instruction_index += 1;
                    self.frame_items.push(current_frame);
                    let uncaught_text =
                        self.format_uncaught_error(&raised_error, &callee_frame, error_line);
                    return RunStop::Thrown(uncaught_text);
                }
                Ok(InstructionFlow::Stop(run_stop)) => return run_stop,
                Err(raised_error) => {
                    let uncaught_text =
                        self.format_uncaught_error(&raised_error, &current_frame, line_number);
                    return RunStop::Thrown(uncaught_text);
                }
            }
        }
    }

    fn run_instruction(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        instruction: &Instruction,
        line_number: u32,
    ) -> Result<InstructionFlow, RaisedError> {
        let runtime_setting = self.vm_setting.runtime_setting;
        match instruction {
            Instruction::Echo { value_operand } => {
                let php_value = self.read_operand(compiled_function, current_frame, *value_operand);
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
                let php_value = self.read_operand(compiled_function, current_frame, *value_operand);
                let string_value = convert_operand_to_string(
                    &php_value,
                    &runtime_setting,
                    &mut self.diagnostic_items,
                )?;
                self.flush_diagnostic_items(line_number);
                if !self.write_output_bytes(string_value.get_byte_slice()) {
                    return Ok(InstructionFlow::Stop(RunStop::OutputClosed));
                }
                current_frame.temporary_slot_items[*result_slot as usize] = PhpValue::Int(1);
            }
            Instruction::Assign {
                variable_slot,
                value_operand,
                result_slot,
            } => {
                let php_value = self.read_operand(compiled_function, current_frame, *value_operand);
                if let Some(result_slot) = result_slot {
                    current_frame.temporary_slot_items[*result_slot as usize] = php_value.clone();
                }
                assign_variable_slot(current_frame, *variable_slot, php_value);
            }
            Instruction::CompoundAssign {
                binary_operator,
                variable_slot,
                value_operand,
                result_slot,
            } => {
                let current_value = self.read_operand(
                    compiled_function,
                    current_frame,
                    Operand::Variable(*variable_slot),
                );
                let right_value =
                    self.read_operand(compiled_function, current_frame, *value_operand);
                let new_value = compute_binary_operation(
                    *binary_operator,
                    &current_value,
                    &right_value,
                    &runtime_setting,
                    &mut self.diagnostic_items,
                )?;
                if let Some(result_slot) = result_slot {
                    current_frame.temporary_slot_items[*result_slot as usize] = new_value.clone();
                }
                assign_variable_slot(current_frame, *variable_slot, new_value);
            }
            Instruction::CoalesceAssignJump {
                variable_slot,
                result_slot,
                end_index,
            } => {
                let current_value = read_variable_quietly(current_frame, *variable_slot);
                if !matches!(current_value, PhpValue::Null) {
                    if let Some(result_slot) = result_slot {
                        current_frame.temporary_slot_items[*result_slot as usize] = current_value;
                    }
                    return Ok(InstructionFlow::JumpTo(*end_index));
                }
            }
            Instruction::StepVariable {
                step_kind,
                variable_slot,
                result_slot,
            } => {
                let current_value = self.read_operand(
                    compiled_function,
                    current_frame,
                    Operand::Variable(*variable_slot),
                );
                let new_value = step_value(*step_kind, &current_value, &mut self.diagnostic_items)?;
                if let Some(result_slot) = result_slot {
                    let is_prefix =
                        matches!(step_kind, StepKind::PreIncrement | StepKind::PreDecrement);
                    current_frame.temporary_slot_items[*result_slot as usize] = if is_prefix {
                        new_value.clone()
                    } else {
                        current_value
                    };
                }
                assign_variable_slot(current_frame, *variable_slot, new_value);
            }
            Instruction::Binary {
                binary_operator,
                left_operand,
                right_operand,
                result_slot,
            } => {
                let left_value = self.read_operand(compiled_function, current_frame, *left_operand);
                let right_value =
                    self.read_operand(compiled_function, current_frame, *right_operand);
                let result_value = compute_binary_operation(
                    *binary_operator,
                    &left_value,
                    &right_value,
                    &runtime_setting,
                    &mut self.diagnostic_items,
                )?;
                current_frame.temporary_slot_items[*result_slot as usize] = result_value;
            }
            Instruction::Unary {
                unary_operator,
                value_operand,
                result_slot,
            } => {
                let php_value = self.read_operand(compiled_function, current_frame, *value_operand);
                let result_value = compute_unary_operation(
                    *unary_operator,
                    &php_value,
                    &runtime_setting,
                    &mut self.diagnostic_items,
                )?;
                current_frame.temporary_slot_items[*result_slot as usize] = result_value;
            }
            Instruction::Cast {
                cast_target,
                value_operand,
                result_slot,
            } => {
                let php_value = self.read_operand(compiled_function, current_frame, *value_operand);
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
                current_frame.temporary_slot_items[*result_slot as usize] = result_value;
            }
            Instruction::Copy {
                value_operand,
                result_slot,
            } => {
                let php_value = self.read_operand(compiled_function, current_frame, *value_operand);
                current_frame.temporary_slot_items[*result_slot as usize] = php_value;
            }
            Instruction::ToBool {
                value_operand,
                result_slot,
            } => {
                let php_value = self.read_operand(compiled_function, current_frame, *value_operand);
                current_frame.temporary_slot_items[*result_slot as usize] =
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
                    self.read_operand(compiled_function, current_frame, *condition_operand);
                if !convert_to_bool(&php_value, &mut self.diagnostic_items) {
                    return Ok(InstructionFlow::JumpTo(*target_index));
                }
            }
            Instruction::JumpIfTrue {
                condition_operand,
                target_index,
            } => {
                let php_value =
                    self.read_operand(compiled_function, current_frame, *condition_operand);
                if convert_to_bool(&php_value, &mut self.diagnostic_items) {
                    return Ok(InstructionFlow::JumpTo(*target_index));
                }
            }
            Instruction::CoalesceJump {
                value_operand,
                result_slot,
                end_index,
            } => {
                let php_value = read_operand_quietly(current_frame, *value_operand);
                if !matches!(php_value, PhpValue::Null) {
                    current_frame.temporary_slot_items[*result_slot as usize] = php_value;
                    return Ok(InstructionFlow::JumpTo(*end_index));
                }
            }
            Instruction::IssetVariable {
                variable_slot,
                result_slot,
            } => {
                let is_set = !matches!(
                    read_variable_quietly(current_frame, *variable_slot),
                    PhpValue::Null
                );
                current_frame.temporary_slot_items[*result_slot as usize] = PhpValue::Bool(is_set);
            }
            Instruction::EmptyVariable {
                variable_slot,
                result_slot,
            } => {
                let php_value = read_variable_quietly(current_frame, *variable_slot);
                current_frame.temporary_slot_items[*result_slot as usize] =
                    PhpValue::Bool(!convert_to_bool(&php_value, &mut self.diagnostic_items));
            }
            Instruction::EmptyValue {
                value_operand,
                result_slot,
            } => {
                let php_value = self.read_operand(compiled_function, current_frame, *value_operand);
                current_frame.temporary_slot_items[*result_slot as usize] =
                    PhpValue::Bool(!convert_to_bool(&php_value, &mut self.diagnostic_items));
            }
            Instruction::UnsetVariable { variable_slot } => {
                // Unsetting a reference only unbinds this name.
                let old_value = current_frame.variable_slot_items[*variable_slot as usize].take();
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
                    )
                    .into());
                };
                current_frame.temporary_slot_items[*result_slot as usize] = constant_value;
            }
            Instruction::DeclareFunction { function_index } => {
                let function_handle = FunctionHandle {
                    compiled_script: current_frame.function_handle.compiled_script.clone(),
                    function_index: Some(*function_index),
                };
                let function_name = function_handle.get_function().function_name.clone();
                let lower_name = function_name.to_ascii_lowercase();
                if let Some(existing_handle) = self.function_map.get(&lower_name) {
                    let error_message = format!(
                        "Cannot redeclare function {}() (previously declared in {}:{})",
                        String::from_utf8_lossy(&function_name),
                        self.script_path,
                        existing_handle.get_function().declared_line
                    );
                    let trace_text = self.format_trace_text(None, current_frame);
                    return Ok(InstructionFlow::Stop(RunStop::Fatal(
                        error_message,
                        line_number,
                        trace_text,
                    )));
                }
                self.function_map.insert(lower_name, function_handle);
            }
            Instruction::InitCall { name_index } => {
                let function_name = read_constant_name(compiled_function, *name_index);
                let lower_name = function_name.to_ascii_lowercase();
                let call_target = if let Some(function_handle) = self.function_map.get(&lower_name)
                {
                    CallTarget::User(function_handle.clone())
                } else if let Some(builtin_function) = find_builtin_function(&lower_name) {
                    CallTarget::Builtin(builtin_function)
                } else {
                    return Err(ThrownError::create_error(
                        "Error",
                        format!(
                            "Call to undefined function {}()",
                            String::from_utf8_lossy(function_name)
                        ),
                    )
                    .into());
                };
                current_frame.pending_call_items.push(PendingCall {
                    call_target,
                    display_name: function_name.to_vec(),
                    positional_items: Vec::new(),
                    named_items: Vec::new(),
                });
            }
            Instruction::SendValue {
                value_operand,
                value_source,
                name_index,
            } => {
                let php_value = self.read_operand(compiled_function, current_frame, *value_operand);
                let parameter_info =
                    self.find_send_parameter(compiled_function, current_frame, *name_index);
                if let Some((parameter_position, parameter_info)) = parameter_info
                    && parameter_info.is_by_reference
                {
                    match value_source {
                        ValueSource::CallResult => self.diagnostic_items.push(RuntimeDiagnostic {
                            diagnostic_level: DiagnosticLevel::Notice,
                            diagnostic_message: "Only variables should be passed by reference"
                                .to_string(),
                        }),
                        ValueSource::Expression => {
                            let pending_call = current_frame
                                .pending_call_items
                                .last()
                                .expect("a call is pending");
                            let parameter_label = if parameter_info.is_variadic {
                                String::new()
                            } else {
                                format!(
                                    " (${})",
                                    String::from_utf8_lossy(&parameter_info.parameter_name)
                                )
                            };
                            return Err(ThrownError::create_error(
                                "Error",
                                format!(
                                    "{}(): Argument #{}{parameter_label} could not be passed by reference",
                                    self.get_target_name(pending_call),
                                    parameter_position + 1,
                                ),
                            )
                            .into());
                        }
                    }
                }
                self.push_argument_value(compiled_function, current_frame, *name_index, php_value)?;
            }
            Instruction::SendVariable {
                variable_slot,
                name_index,
            } => {
                let is_by_reference = self
                    .find_send_parameter(compiled_function, current_frame, *name_index)
                    .is_some_and(|(_, parameter_info)| parameter_info.is_by_reference);
                let php_value = if is_by_reference {
                    PhpValue::Reference(make_slot_reference(current_frame, *variable_slot))
                } else {
                    self.read_operand(
                        compiled_function,
                        current_frame,
                        Operand::Variable(*variable_slot),
                    )
                };
                self.push_argument_value(compiled_function, current_frame, *name_index, php_value)?;
            }
            Instruction::SendSpread { value_operand } => {
                let spread_value =
                    self.read_operand(compiled_function, current_frame, *value_operand);
                let PhpValue::Array(spread_array) = spread_value else {
                    return Err(ThrownError::create_error(
                        "TypeError",
                        format!(
                            "Only arrays and Traversables can be unpacked, {} given",
                            spread_value.get_type_name()
                        ),
                    )
                    .into());
                };
                let pending_call = current_frame
                    .pending_call_items
                    .last_mut()
                    .expect("a call is pending");
                for (array_key, element_value) in spread_array.iterate_entry_items() {
                    match array_key {
                        ArrayKey::Int(_) => {
                            if !pending_call.named_items.is_empty() {
                                return Err(ThrownError::create_error(
                                    "Error",
                                    "Cannot use positional argument after named argument during unpacking",
                                )
                                .into());
                            }
                            pending_call
                                .positional_items
                                .push(element_value.resolve_reference());
                        }
                        ArrayKey::String(string_key) => {
                            pending_call.named_items.push((
                                string_key.get_byte_slice().into(),
                                element_value.resolve_reference(),
                            ));
                        }
                    }
                }
            }
            Instruction::DoCall { result_slot } => {
                let pending_call = current_frame
                    .pending_call_items
                    .pop()
                    .expect("a call is pending");
                self.flush_diagnostic_items(line_number);
                return self.perform_call(current_frame, pending_call, *result_slot, line_number);
            }
            Instruction::JumpIfArgumentPassed {
                parameter_index,
                target_index,
            } => {
                if current_frame
                    .passed_parameter_items
                    .get(*parameter_index as usize)
                    .copied()
                    .unwrap_or(false)
                {
                    return Ok(InstructionFlow::JumpTo(*target_index));
                }
            }
            Instruction::BindStatic {
                variable_slot,
                static_index,
                end_index,
            } => {
                let (script_key, function_key) = current_frame.function_handle.get_cache_key();
                if let Some(static_cell) =
                    self.static_cell_map
                        .get(&(script_key, function_key, *static_index))
                {
                    current_frame.variable_slot_items[*variable_slot as usize] =
                        Some(PhpValue::Reference(static_cell.clone()));
                    return Ok(InstructionFlow::JumpTo(*end_index));
                }
            }
            Instruction::InitializeStatic {
                variable_slot,
                static_index,
                value_operand,
            } => {
                let initial_value =
                    self.read_operand(compiled_function, current_frame, *value_operand);
                let static_cell = PhpReference::create_reference(initial_value);
                let (script_key, function_key) = current_frame.function_handle.get_cache_key();
                self.static_cell_map.insert(
                    (script_key, function_key, *static_index),
                    static_cell.clone(),
                );
                current_frame.variable_slot_items[*variable_slot as usize] =
                    Some(PhpValue::Reference(static_cell));
            }
            Instruction::BindGlobal {
                variable_slot,
                name_index,
            } => {
                // At the top level, `global $x` is `$x` itself.
                if !self.frame_items.is_empty() {
                    let variable_name = read_constant_name(compiled_function, *name_index);
                    let global_cell = self.find_global_cell(variable_name);
                    current_frame.variable_slot_items[*variable_slot as usize] =
                        Some(PhpValue::Reference(global_cell));
                }
            }
            Instruction::BeginSilence => self.silence_depth += 1,
            Instruction::EndSilence => self.silence_depth = self.silence_depth.saturating_sub(1),
            Instruction::Exit { value_operand } => {
                let exit_code = match value_operand {
                    None => 0,
                    Some(value_operand) => {
                        match self.read_operand(compiled_function, current_frame, *value_operand) {
                            PhpValue::Int(exit_status) => exit_status as u8,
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
                let return_value = match value_operand {
                    Some(value_operand) => {
                        self.read_operand(compiled_function, current_frame, *value_operand)
                    }
                    None => PhpValue::Null,
                };
                return Ok(InstructionFlow::Return(return_value));
            }
        }
        Ok(InstructionFlow::Next)
    }

    /// Makes the call `pending_call`: a new frame for a PHP function, or
    /// the built-in's work done right away.
    fn perform_call(
        &mut self,
        current_frame: &mut CallFrame,
        pending_call: PendingCall,
        result_slot: Option<u32>,
        call_line: u32,
    ) -> Result<InstructionFlow, RaisedError> {
        match pending_call.call_target.clone() {
            CallTarget::Builtin(builtin_function) => {
                let result_value =
                    self.call_builtin_function(builtin_function, &pending_call, call_line)?;
                match result_value {
                    Some(result_value) => {
                        if let Some(result_slot) = result_slot {
                            current_frame.temporary_slot_items[result_slot as usize] = result_value;
                        }
                        Ok(InstructionFlow::Next)
                    }
                    None => Ok(InstructionFlow::Stop(RunStop::OutputClosed)),
                }
            }
            CallTarget::User(function_handle) => {
                let trace_argument_items: Vec<TraceArgument> = pending_call
                    .positional_items
                    .iter()
                    .map(|argument_value| TraceArgument::create_positional(argument_value.clone()))
                    .collect();
                let mut callee_frame = self.create_frame(
                    function_handle.clone(),
                    result_slot,
                    call_line,
                    trace_argument_items,
                );
                let compiled_function = function_handle.get_function();
                let parameter_items = &compiled_function.parameter_items;
                let variadic_parameter = parameter_items
                    .last()
                    .filter(|parameter_info| parameter_info.is_variadic);
                let fixed_count = parameter_items.len() - usize::from(variadic_parameter.is_some());
                let mut variadic_array = PhpArray::create_empty();
                let passed_count = pending_call.positional_items.len();
                for (argument_index, argument_value) in
                    pending_call.positional_items.into_iter().enumerate()
                {
                    if argument_index < fixed_count {
                        let parameter_info = &parameter_items[argument_index];
                        callee_frame.variable_slot_items[parameter_info.variable_slot as usize] =
                            Some(prepare_parameter_value(parameter_info, argument_value));
                        callee_frame.passed_parameter_items[argument_index] = true;
                    } else if let Some(variadic_info) = variadic_parameter {
                        let _ = variadic_array
                            .push_value(prepare_parameter_value(variadic_info, argument_value));
                    }
                }
                let has_named_argument = !pending_call.named_items.is_empty();
                for (argument_name, argument_value) in pending_call.named_items {
                    let parameter_position =
                        parameter_items[..fixed_count]
                            .iter()
                            .position(|parameter_info| {
                                *parameter_info.parameter_name == *argument_name
                            });
                    match parameter_position {
                        Some(parameter_position) => {
                            if callee_frame.passed_parameter_items[parameter_position] {
                                return Err(ThrownError::create_error(
                                    "Error",
                                    format!(
                                        "Named parameter ${} overwrites previous argument",
                                        String::from_utf8_lossy(&argument_name)
                                    ),
                                )
                                .into());
                            }
                            let parameter_info = &parameter_items[parameter_position];
                            callee_frame.variable_slot_items
                                [parameter_info.variable_slot as usize] =
                                Some(prepare_parameter_value(parameter_info, argument_value));
                            callee_frame.passed_parameter_items[parameter_position] = true;
                        }
                        None => match variadic_parameter {
                            Some(variadic_info) => variadic_array.set_value(
                                ArrayKey::String(PhpString::from(&argument_name[..])),
                                prepare_parameter_value(variadic_info, argument_value),
                            ),
                            None => {
                                return Err(ThrownError::create_error(
                                    "Error",
                                    format!(
                                        "Unknown named parameter ${}",
                                        String::from_utf8_lossy(&argument_name)
                                    ),
                                )
                                .into());
                            }
                        },
                    }
                }
                if has_named_argument {
                    // With named arguments, traces list the arguments in
                    // parameter order, with NULL for skipped ones.
                    let last_passed = (0..fixed_count).rev().find(|parameter_position| {
                        callee_frame.passed_parameter_items[*parameter_position]
                    });
                    let mut ordered_argument_items: Vec<TraceArgument> = (0..last_passed
                        .map_or(0, |last_position| last_position + 1))
                        .map(|parameter_position| {
                            TraceArgument::create_positional(
                                callee_frame.variable_slot_items
                                    [parameter_items[parameter_position].variable_slot as usize]
                                    .clone()
                                    .unwrap_or_default(),
                            )
                        })
                        .collect();
                    ordered_argument_items.extend(variadic_array.iterate_entry_items().map(
                        |(array_key, element_value)| TraceArgument {
                            argument_name: match array_key {
                                ArrayKey::String(string_key) => {
                                    Some(string_key.get_byte_slice().to_vec())
                                }
                                ArrayKey::Int(_) => None,
                            },
                            argument_value: element_value.resolve_reference(),
                        },
                    ));
                    callee_frame.trace_argument_items = ordered_argument_items;
                }
                if let Some(variadic_info) = variadic_parameter {
                    callee_frame.variable_slot_items[variadic_info.variable_slot as usize] =
                        Some(PhpValue::Array(variadic_array));
                    callee_frame.passed_parameter_items[fixed_count] = true;
                }
                let missing_position = (0..fixed_count).find(|parameter_position| {
                    !callee_frame.passed_parameter_items[*parameter_position]
                        && !parameter_items[*parameter_position].is_optional
                });
                if let Some(missing_position) = missing_position {
                    let function_name =
                        String::from_utf8_lossy(&compiled_function.function_name).into_owned();
                    let error_message = if has_named_argument {
                        format!(
                            "{function_name}(): Argument #{} (${}) not passed",
                            missing_position + 1,
                            String::from_utf8_lossy(
                                &parameter_items[missing_position].parameter_name
                            )
                        )
                    } else {
                        let required_count = parameter_items
                            .iter()
                            .filter(|parameter_info| !parameter_info.is_optional)
                            .count();
                        let amount_word = if required_count == parameter_items.len() {
                            "exactly"
                        } else {
                            "at least"
                        };
                        format!(
                            "Too few arguments to function {function_name}(), {passed_count} passed in {} on line {call_line} and {amount_word} {required_count} expected",
                            self.script_path
                        )
                    };
                    let error_line = parameter_items[missing_position].line_number;
                    let raised_error = RaisedError::from(ThrownError::create_error(
                        "ArgumentCountError",
                        error_message,
                    ));
                    return Ok(InstructionFlow::EnterAndRaise(
                        Box::new(callee_frame),
                        raised_error,
                        error_line,
                    ));
                }
                Ok(InstructionFlow::Enter(Box::new(callee_frame)))
            }
        }
    }

    /// Runs a built-in function. Returns `None` when the output is gone.
    fn call_builtin_function(
        &mut self,
        builtin_function: BuiltinFunction,
        pending_call: &PendingCall,
        call_line: u32,
    ) -> Result<Option<PhpValue>, RaisedError> {
        let make_trace_entry = |runner: &Self| {
            format!(
                "{}({call_line}): {}({})",
                runner.script_path,
                String::from_utf8_lossy(&pending_call.display_name),
                runner.format_trace_argument_items(
                    &pending_call
                        .positional_items
                        .iter()
                        .map(|argument_value| TraceArgument::create_positional(
                            argument_value.clone()
                        ))
                        .collect::<Vec<_>>()
                )
            )
        };
        if let Some((argument_name, _)) = pending_call.named_items.first() {
            return Err(RaisedError {
                thrown_error: ThrownError::create_error(
                    "Error",
                    format!(
                        "Unknown named parameter ${}",
                        String::from_utf8_lossy(argument_name)
                    ),
                ),
                builtin_trace_entry: Some(make_trace_entry(self)),
            });
        }
        match builtin_function {
            BuiltinFunction::VarDump => {
                if pending_call.positional_items.is_empty() {
                    return Err(RaisedError {
                        thrown_error: ThrownError::create_error(
                            "ArgumentCountError",
                            "var_dump() expects at least 1 argument, 0 given",
                        ),
                        builtin_trace_entry: Some(make_trace_entry(self)),
                    });
                }
                let runtime_setting = self.vm_setting.runtime_setting;
                for argument_value in &pending_call.positional_items {
                    if !self.write_output_bytes(&format_var_dump(argument_value, &runtime_setting))
                    {
                        return Ok(None);
                    }
                }
                Ok(Some(PhpValue::Null))
            }
        }
    }

    /// The parameter an argument being sent goes to, with its position:
    /// by name, or the next position.
    fn find_send_parameter<'frame>(
        &self,
        compiled_function: &CompiledFunction,
        current_frame: &'frame CallFrame,
        name_index: Option<u32>,
    ) -> Option<(usize, &'frame ParameterInfo)> {
        let pending_call = current_frame.pending_call_items.last()?;
        let CallTarget::User(function_handle) = &pending_call.call_target else {
            return None;
        };
        let parameter_items = &function_handle.get_function().parameter_items;
        match name_index {
            Some(name_index) => {
                let argument_name = read_constant_name(compiled_function, name_index);
                parameter_items
                    .iter()
                    .enumerate()
                    .find(|(_, parameter_info)| *parameter_info.parameter_name == *argument_name)
            }
            None => {
                let argument_position = pending_call.positional_items.len();
                match parameter_items.get(argument_position) {
                    Some(parameter_info) => Some((argument_position, parameter_info)),
                    None => parameter_items
                        .last()
                        .filter(|parameter_info| parameter_info.is_variadic)
                        .map(|parameter_info| (argument_position, parameter_info)),
                }
            }
        }
    }

    fn push_argument_value(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        name_index: Option<u32>,
        php_value: PhpValue,
    ) -> Result<(), RaisedError> {
        let pending_call = current_frame
            .pending_call_items
            .last_mut()
            .expect("a call is pending");
        match name_index {
            Some(name_index) => {
                let argument_name = read_constant_name(compiled_function, name_index);
                if pending_call
                    .named_items
                    .iter()
                    .any(|(existing_name, _)| **existing_name == *argument_name)
                {
                    return Err(ThrownError::create_error(
                        "Error",
                        format!(
                            "Named parameter ${} overwrites previous argument",
                            String::from_utf8_lossy(argument_name)
                        ),
                    )
                    .into());
                }
                pending_call
                    .named_items
                    .push((argument_name.into(), php_value));
            }
            None => pending_call.positional_items.push(php_value),
        }
        Ok(())
    }

    fn get_target_name(&self, pending_call: &PendingCall) -> String {
        match &pending_call.call_target {
            CallTarget::User(function_handle) => {
                String::from_utf8_lossy(&function_handle.get_function().function_name).into_owned()
            }
            CallTarget::Builtin(_) => {
                String::from_utf8_lossy(&pending_call.display_name).into_owned()
            }
        }
    }

    fn create_frame(
        &mut self,
        function_handle: FunctionHandle,
        return_slot: Option<u32>,
        call_line: u32,
        trace_argument_items: Vec<TraceArgument>,
    ) -> CallFrame {
        let compiled_function = function_handle.get_function();
        let constant_value_items = self
            .constant_cache_map
            .entry(function_handle.get_cache_key())
            .or_insert_with(|| {
                Rc::new(
                    compiled_function
                        .constant_items
                        .iter()
                        .map(convert_constant_value)
                        .collect(),
                )
            })
            .clone();
        CallFrame {
            instruction_index: 0,
            variable_slot_items: vec![None; compiled_function.variable_name_items.len()],
            temporary_slot_items: vec![PhpValue::Null; compiled_function.temporary_count as usize],
            constant_value_items,
            pending_call_items: Vec::new(),
            return_slot,
            call_line,
            passed_parameter_items: vec![false; compiled_function.parameter_items.len()],
            trace_argument_items,
            function_handle,
        }
    }

    /// The reference cell of the global variable `variable_name`, created
    /// (as null) if needed. The top-level frame is the bottom of the stack.
    fn find_global_cell(&mut self, variable_name: &[u8]) -> PhpReference {
        let main_frame = &mut self.frame_items[0];
        let main_slot = main_frame
            .function_handle
            .get_function()
            .variable_name_items
            .iter()
            .position(|slot_name| **slot_name == *variable_name);
        match main_slot {
            Some(main_slot) => make_slot_reference(main_frame, main_slot as u32),
            None => self
                .extra_global_map
                .entry(variable_name.to_vec())
                .or_insert_with(|| PhpReference::create_reference(PhpValue::Null))
                .clone(),
        }
    }

    /// The value of an operand; an unset variable warns and reads as null.
    fn read_operand(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &CallFrame,
        operand: Operand,
    ) -> PhpValue {
        match operand {
            Operand::Variable(variable_slot) => {
                match &current_frame.variable_slot_items[variable_slot as usize] {
                    Some(php_value) => php_value.resolve_reference(),
                    None => {
                        let variable_name = String::from_utf8_lossy(
                            &compiled_function.variable_name_items[variable_slot as usize],
                        );
                        self.diagnostic_items
                            .push(RuntimeDiagnostic::create_warning(format!(
                                "Undefined variable ${variable_name}"
                            )));
                        PhpValue::Null
                    }
                }
            }
            Operand::Temporary(temporary_slot) => {
                current_frame.temporary_slot_items[temporary_slot as usize].clone()
            }
            Operand::Constant(constant_index) => {
                current_frame.constant_value_items[constant_index as usize].clone()
            }
        }
    }

    /// The text PHP prints for an uncaught exception, with the stack trace.
    fn format_uncaught_error(
        &self,
        raised_error: &RaisedError,
        top_frame: &CallFrame,
        error_line: u32,
    ) -> String {
        let trace_text =
            self.format_trace_text(raised_error.builtin_trace_entry.as_deref(), top_frame);
        format_uncaught_message(
            raised_error.thrown_error.class_name,
            &raised_error.thrown_error.error_message,
            self.script_path,
            error_line,
            &trace_text,
        )
    }

    /// The stack trace, from `#0` (the innermost call) to `#n {main}`.
    fn format_trace_text(
        &self,
        builtin_trace_entry: Option<&str>,
        top_frame: &CallFrame,
    ) -> String {
        let mut trace_entry_items = Vec::new();
        if let Some(builtin_trace_entry) = builtin_trace_entry {
            trace_entry_items.push(builtin_trace_entry.to_string());
        }
        let frame_chain = std::iter::once(top_frame).chain(self.frame_items.iter().rev());
        for call_frame in frame_chain {
            if call_frame.function_handle.function_index.is_none() {
                continue;
            }
            trace_entry_items.push(format!(
                "{}({}): {}({})",
                self.script_path,
                call_frame.call_line,
                String::from_utf8_lossy(&call_frame.function_handle.get_function().function_name),
                self.format_trace_argument_items(&call_frame.trace_argument_items)
            ));
        }
        let mut trace_text = String::new();
        for (entry_index, trace_entry) in trace_entry_items.iter().enumerate() {
            trace_text.push_str(&format!("#{entry_index} {trace_entry}\n"));
        }
        trace_text.push_str(&format!("#{} {{main}}", trace_entry_items.len()));
        trace_text
    }

    /// Arguments as stack traces show them: `1, 'a very long str...',
    /// 1.5, NULL, true, Array`.
    fn format_trace_argument_items(&self, argument_items: &[TraceArgument]) -> String {
        argument_items
            .iter()
            .map(|trace_argument| {
                let name_prefix = match &trace_argument.argument_name {
                    Some(argument_name) => format!("{}: ", String::from_utf8_lossy(argument_name)),
                    None => String::new(),
                };
                name_prefix + &self.format_trace_value(&trace_argument.argument_value)
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn format_trace_value(&self, trace_value: &PhpValue) -> String {
        match trace_value.resolve_reference() {
            PhpValue::Null => "NULL".to_string(),
            PhpValue::Bool(bool_value) => bool_value.to_string(),
            PhpValue::Int(int_value) => int_value.to_string(),
            PhpValue::Float(float_value) => format_float_with_zero_fraction(
                float_value,
                self.vm_setting.runtime_setting.precision,
            ),
            PhpValue::String(string_value) => {
                let string_byte_slice = string_value.get_byte_slice();
                if string_byte_slice.len() > 15 {
                    format!("'{}...'", String::from_utf8_lossy(&string_byte_slice[..15]))
                } else {
                    format!("'{}'", String::from_utf8_lossy(string_byte_slice))
                }
            }
            PhpValue::Array(_) => "Array".to_string(),
            PhpValue::Object(object_handle) => {
                format!(
                    "Object({})",
                    object_handle.get_class_name().convert_to_lossy_text()
                )
            }
            PhpValue::Reference(_) => unreachable!("resolved above"),
        }
    }

    fn report_diagnostic(
        &mut self,
        diagnostic_level: DiagnosticLevel,
        diagnostic_message: &str,
        line_number: u32,
    ) {
        if self.silence_depth > 0 || !self.vm_setting.is_level_reported(diagnostic_level) {
            return;
        }
        let message_text = format_diagnostic_message(
            diagnostic_level,
            diagnostic_message,
            self.script_path,
            line_number,
        );
        self.write_error_text(&message_text);
    }

    /// Shows the collected warnings, as PHP does: each one right after the
    /// operation that raised it.
    fn flush_diagnostic_items(&mut self, line_number: u32) {
        if self.diagnostic_items.is_empty() {
            return;
        }
        for runtime_diagnostic in std::mem::take(&mut self.diagnostic_items) {
            self.report_diagnostic(
                runtime_diagnostic.diagnostic_level,
                &runtime_diagnostic.diagnostic_message,
                line_number,
            );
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

/// Assigns to a variable; through the reference if it is bound to one.
fn assign_variable_slot(current_frame: &mut CallFrame, variable_slot: u32, php_value: PhpValue) {
    match &current_frame.variable_slot_items[variable_slot as usize] {
        Some(PhpValue::Reference(php_reference)) => php_reference.set_value(php_value),
        _ => current_frame.variable_slot_items[variable_slot as usize] = Some(php_value),
    }
}

/// The reference cell of a variable, turning the variable into a
/// reference first if needed (`f($x)` for `function f(&$p)`).
fn make_slot_reference(current_frame: &mut CallFrame, variable_slot: u32) -> PhpReference {
    let slot_value = &mut current_frame.variable_slot_items[variable_slot as usize];
    if let Some(PhpValue::Reference(php_reference)) = slot_value {
        return php_reference.clone();
    }
    let php_reference = PhpReference::create_reference(slot_value.take().unwrap_or_default());
    *slot_value = Some(PhpValue::Reference(php_reference.clone()));
    php_reference
}

/// An argument as the parameter receives it: a reference for `&$x`,
/// otherwise the value.
fn prepare_parameter_value(parameter_info: &ParameterInfo, argument_value: PhpValue) -> PhpValue {
    if parameter_info.is_by_reference {
        argument_value
    } else {
        argument_value.resolve_reference()
    }
}

/// Like reading the variable, but an unset variable is just null
/// (`isset()`, `??`).
fn read_variable_quietly(current_frame: &CallFrame, variable_slot: u32) -> PhpValue {
    current_frame.variable_slot_items[variable_slot as usize]
        .as_ref()
        .map(PhpValue::resolve_reference)
        .unwrap_or_default()
}

fn read_operand_quietly(current_frame: &CallFrame, operand: Operand) -> PhpValue {
    match operand {
        Operand::Variable(variable_slot) => read_variable_quietly(current_frame, variable_slot),
        Operand::Temporary(temporary_slot) => {
            current_frame.temporary_slot_items[temporary_slot as usize].clone()
        }
        Operand::Constant(constant_index) => {
            current_frame.constant_value_items[constant_index as usize].clone()
        }
    }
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
