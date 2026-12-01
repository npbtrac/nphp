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
    CastTarget, CompiledFunction, CompiledScript, ConstantValue, DimensionKey, ElementPath,
    FetchMode, Instruction, Operand, ParameterInfo, ReferenceSource, StepKind, StoreTarget,
    ValueSource,
};
use nphp_runtime::float_format::format_float_with_zero_fraction;
use nphp_runtime::value_conversion::{convert_to_bool, convert_to_float, convert_to_int};
use nphp_runtime::{
    ArrayKey, DiagnosticLevel, PhpArray, PhpReference, PhpString, PhpValue, RuntimeDiagnostic,
};

use crate::builtin_registry::{
    BuiltinFunction, count_array_elements, find_builtin_constant, find_builtin_function,
    format_var_dump,
};
use crate::element_access::{
    PathElement, PathKey, assign_string_offset, convert_to_array_key, fetch_dimension,
    make_undefined_key_warning, modify_path, unset_path,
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
    /// The function's `foreach` iterators.
    iterator_items: Vec<Option<ForeachIterator>>,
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

/// The state of a running `foreach`.
enum ForeachIterator {
    /// Over a snapshot of the array (copy-on-write makes it cheap).
    ByValue {
        array_value: PhpArray,
        next_position: usize,
    },
    /// Over the live array in a reference cell. While the loop runs, the
    /// array keeps element positions stable (see
    /// `PhpArray::begin_iteration`), so elements added during the loop
    /// are visited too.
    ByReference {
        container_cell: PhpReference,
        next_position: usize,
        /// The array being walked. If the variable now holds a different
        /// array, the loop continues on it from its internal pointer, as
        /// PHP's hash iterators do.
        storage_id: usize,
    },
}

/// The variable a path starts from; an unset variable starts as null.
fn get_root_value(current_frame: &mut CallFrame, variable_slot: u32) -> &mut PhpValue {
    current_frame.variable_slot_items[variable_slot as usize].get_or_insert(PhpValue::Null)
}

/// An exception being raised, with where it came from.
struct RaisedError {
    thrown_error: ThrownError,
    /// A fatal error that isn't an exception ("Cannot use [] for
    /// reading"): no "Uncaught", and nothing can catch it.
    is_fatal_error: bool,
    /// A built-in function's own line in the stack trace
    /// (`#0 /path(3): var_dump()`).
    builtin_trace_entry: Option<String>,
}

impl From<ThrownError> for RaisedError {
    fn from(thrown_error: ThrownError) -> Self {
        Self {
            thrown_error,
            is_fatal_error: false,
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
                Err(raised_error) if raised_error.is_fatal_error => {
                    let trace_text = self.format_trace_text(None, &current_frame);
                    return RunStop::Fatal(
                        raised_error.thrown_error.error_message,
                        line_number,
                        trace_text,
                    );
                }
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
            Instruction::SendSpread {
                value_operand,
                source_slot,
            } => {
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
                for (array_key, element_value) in spread_array.iterate_entry_items() {
                    match array_key {
                        ArrayKey::Int(int_key) => {
                            if !current_frame
                                .pending_call_items
                                .last()
                                .expect("a call is pending")
                                .named_items
                                .is_empty()
                            {
                                return Err(ThrownError::create_error(
                                    "Error",
                                    "Cannot use positional argument after named argument during unpacking",
                                )
                                .into());
                            }
                            // An element going to a `&$p` parameter is passed
                            // by reference when the array is a variable.
                            let is_by_reference = source_slot.is_some()
                                && self
                                    .find_send_parameter(compiled_function, current_frame, None)
                                    .is_some_and(|(_, parameter_info)| {
                                        parameter_info.is_by_reference
                                    });
                            let argument_value = match source_slot {
                                Some(source_slot) if is_by_reference => {
                                    let element_path = ElementPath {
                                        variable_slot: *source_slot,
                                        dimension_items: Vec::new(),
                                    };
                                    let path_key_items = vec![PathKey::Key(PhpValue::Int(int_key))];
                                    PhpValue::Reference(self.take_path_reference(
                                        current_frame,
                                        &element_path,
                                        &path_key_items,
                                    )?)
                                }
                                _ => element_value.resolve_reference(),
                            };
                            current_frame
                                .pending_call_items
                                .last_mut()
                                .expect("a call is pending")
                                .positional_items
                                .push(argument_value);
                        }
                        ArrayKey::String(string_key) => {
                            current_frame
                                .pending_call_items
                                .last_mut()
                                .expect("a call is pending")
                                .named_items
                                .push((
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
                let (script_key, function_key) = current_frame.function_handle.get_cache_key();
                // If the initializer called the function again and that
                // call initialized the variable first, its value wins.
                let static_cell = self
                    .static_cell_map
                    .entry((script_key, function_key, *static_index))
                    .or_insert_with(|| PhpReference::create_reference(initial_value))
                    .clone();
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
            Instruction::FetchDimension {
                container_operand,
                key_operand,
                fetch_mode,
                result_slot,
            } => {
                let container_value = if *fetch_mode == FetchMode::Quiet {
                    read_operand_quietly(current_frame, *container_operand)
                } else {
                    self.read_operand(compiled_function, current_frame, *container_operand)
                };
                let key_value = self.read_operand(compiled_function, current_frame, *key_operand);
                let result_value = fetch_dimension(
                    &container_value,
                    &key_value,
                    *fetch_mode,
                    &mut self.diagnostic_items,
                )?;
                current_frame.temporary_slot_items[*result_slot as usize] = result_value;
            }
            Instruction::IssetValue {
                value_operand,
                result_slot,
            } => {
                let is_set = !matches!(
                    read_operand_quietly(current_frame, *value_operand),
                    PhpValue::Null
                );
                current_frame.temporary_slot_items[*result_slot as usize] = PhpValue::Bool(is_set);
            }
            Instruction::AssignPath {
                element_path,
                value_operand,
                result_slot,
            } => {
                let path_key_items =
                    self.read_path_key_items(compiled_function, current_frame, element_path);
                let new_value = self.read_operand(compiled_function, current_frame, *value_operand);
                let result_value = modify_path(
                    get_root_value(current_frame, element_path.variable_slot),
                    &path_key_items,
                    false,
                    &mut self.diagnostic_items,
                    &mut |path_element, diagnostic_items| match path_element {
                        PathElement::Value { element_value, .. } => {
                            *element_value = new_value.clone();
                            Ok(new_value.clone())
                        }
                        PathElement::StringOffset {
                            string_value,
                            string_offset,
                        } => {
                            let new_text = convert_operand_to_string(
                                &new_value,
                                &runtime_setting,
                                diagnostic_items,
                            )?;
                            Ok(assign_string_offset(
                                string_value,
                                string_offset,
                                &new_text,
                                diagnostic_items,
                            )?
                            .map(PhpValue::String)
                            .unwrap_or_default())
                        }
                    },
                )?;
                if let Some(result_slot) = result_slot {
                    current_frame.temporary_slot_items[*result_slot as usize] = result_value;
                }
            }
            Instruction::CompoundAssignPath {
                binary_operator,
                element_path,
                value_operand,
                result_slot,
            } => {
                self.warn_undefined_root(
                    compiled_function,
                    current_frame,
                    element_path.variable_slot,
                );
                let path_key_items =
                    self.read_path_key_items(compiled_function, current_frame, element_path);
                let right_value =
                    self.read_operand(compiled_function, current_frame, *value_operand);
                let result_value = modify_path(
                    get_root_value(current_frame, element_path.variable_slot),
                    &path_key_items,
                    false,
                    &mut self.diagnostic_items,
                    &mut |path_element, diagnostic_items| match path_element {
                        PathElement::Value {
                            element_value,
                            missing_key,
                            ..
                        } => {
                            if let Some(missing_key) = &missing_key {
                                diagnostic_items.push(make_undefined_key_warning(missing_key));
                            }
                            let new_value = compute_binary_operation(
                                *binary_operator,
                                &element_value.resolve_reference(),
                                &right_value,
                                &runtime_setting,
                                diagnostic_items,
                            )?;
                            *element_value = new_value.clone();
                            Ok(new_value)
                        }
                        PathElement::StringOffset { .. } => Err(ThrownError::create_error(
                            "Error",
                            "Cannot use assign-op operators with string offsets",
                        )),
                    },
                )?;
                if let Some(result_slot) = result_slot {
                    current_frame.temporary_slot_items[*result_slot as usize] = result_value;
                }
            }
            Instruction::StepPath {
                step_kind,
                element_path,
                result_slot,
            } => {
                self.warn_undefined_root(
                    compiled_function,
                    current_frame,
                    element_path.variable_slot,
                );
                let path_key_items =
                    self.read_path_key_items(compiled_function, current_frame, element_path);
                let is_prefix =
                    matches!(step_kind, StepKind::PreIncrement | StepKind::PreDecrement);
                let result_value = modify_path(
                    get_root_value(current_frame, element_path.variable_slot),
                    &path_key_items,
                    false,
                    &mut self.diagnostic_items,
                    &mut |path_element, diagnostic_items| match path_element {
                        PathElement::Value {
                            element_value,
                            missing_key,
                            ..
                        } => {
                            if let Some(missing_key) = &missing_key {
                                diagnostic_items.push(make_undefined_key_warning(missing_key));
                            }
                            let old_value = element_value.resolve_reference();
                            let new_value = step_value(*step_kind, &old_value, diagnostic_items)?;
                            *element_value = new_value.clone();
                            Ok(if is_prefix { new_value } else { old_value })
                        }
                        PathElement::StringOffset { .. } => Err(ThrownError::create_error(
                            "Error",
                            "Cannot increment/decrement string offsets",
                        )),
                    },
                )?;
                if let Some(result_slot) = result_slot {
                    current_frame.temporary_slot_items[*result_slot as usize] = result_value;
                }
            }
            Instruction::UnsetPath { element_path } => {
                let path_key_items =
                    self.read_path_key_items(compiled_function, current_frame, element_path);
                if let Some(root_value) =
                    &mut current_frame.variable_slot_items[element_path.variable_slot as usize]
                {
                    unset_path(root_value, &path_key_items, &mut self.diagnostic_items)?;
                }
            }
            Instruction::AssignReference {
                store_target,
                reference_source,
            } => {
                let php_reference =
                    self.take_reference(compiled_function, current_frame, reference_source)?;
                self.bind_reference(
                    compiled_function,
                    current_frame,
                    store_target,
                    php_reference,
                )?;
            }
            Instruction::SendPath {
                element_path,
                name_index,
            } => {
                let is_by_reference = self
                    .find_send_parameter(compiled_function, current_frame, *name_index)
                    .is_some_and(|(_, parameter_info)| parameter_info.is_by_reference);
                let php_value = if is_by_reference {
                    PhpValue::Reference(self.take_reference(
                        compiled_function,
                        current_frame,
                        &ReferenceSource::Path(element_path.clone()),
                    )?)
                } else {
                    self.read_path_value(compiled_function, current_frame, element_path)?
                };
                self.push_argument_value(compiled_function, current_frame, *name_index, php_value)?;
            }
            Instruction::InitArray { result_slot } => {
                current_frame.temporary_slot_items[*result_slot as usize] =
                    PhpValue::Array(PhpArray::create_empty());
            }
            Instruction::AddArrayElement {
                array_slot,
                key_operand,
                value_operand,
            } => {
                let key_value = key_operand.map(|key_operand| {
                    self.read_operand(compiled_function, current_frame, key_operand)
                });
                let element_value =
                    self.read_operand(compiled_function, current_frame, *value_operand);
                self.add_array_element(current_frame, *array_slot, key_value, element_value)?;
            }
            Instruction::AddArrayReference {
                array_slot,
                key_operand,
                reference_source,
            } => {
                let key_value = key_operand.map(|key_operand| {
                    self.read_operand(compiled_function, current_frame, key_operand)
                });
                let php_reference =
                    self.take_reference(compiled_function, current_frame, reference_source)?;
                self.add_array_element(
                    current_frame,
                    *array_slot,
                    key_value,
                    PhpValue::Reference(php_reference),
                )?;
            }
            Instruction::AddArraySpread {
                array_slot,
                value_operand,
            } => {
                let spread_value =
                    self.read_operand(compiled_function, current_frame, *value_operand);
                let PhpValue::Array(spread_array) = spread_value else {
                    return Err(ThrownError::create_error(
                        "Error",
                        format!(
                            "Only arrays and Traversables can be unpacked, {} given",
                            spread_value.get_type_name()
                        ),
                    )
                    .into());
                };
                for (array_key, element_value) in spread_array.iterate_entry_items() {
                    let key_value = match array_key {
                        ArrayKey::Int(_) => None,
                        ArrayKey::String(string_key) => Some(PhpValue::String(string_key)),
                    };
                    self.add_array_element(
                        current_frame,
                        *array_slot,
                        key_value,
                        element_value.resolve_reference(),
                    )?;
                }
            }
            Instruction::ForeachStart {
                value_operand,
                iterator_index,
                end_index,
            } => {
                let subject_value =
                    self.read_operand(compiled_function, current_frame, *value_operand);
                let PhpValue::Array(array_value) = subject_value else {
                    self.report_foreach_type(&subject_value)?;
                    return Ok(InstructionFlow::JumpTo(*end_index));
                };
                current_frame.iterator_items[*iterator_index as usize] =
                    Some(ForeachIterator::ByValue {
                        array_value,
                        next_position: 0,
                    });
            }
            Instruction::ForeachStartReference {
                reference_source,
                iterator_index,
                end_index,
            } => {
                let container_cell =
                    self.take_reference(compiled_function, current_frame, reference_source)?;
                let storage_id =
                    container_cell.update_value(|container_value| match container_value {
                        PhpValue::Array(array_value) => {
                            array_value.begin_iteration();
                            Some(array_value.get_storage_id())
                        }
                        _ => None,
                    });
                let Some(storage_id) = storage_id else {
                    self.report_foreach_type(&container_cell.get_value())?;
                    return Ok(InstructionFlow::JumpTo(*end_index));
                };
                current_frame.iterator_items[*iterator_index as usize] =
                    Some(ForeachIterator::ByReference {
                        container_cell,
                        next_position: 0,
                        storage_id,
                    });
            }
            Instruction::ForeachNext {
                iterator_index,
                value_slot,
                key_slot,
                end_index,
            } => {
                let iterator_slot = &mut current_frame.iterator_items[*iterator_index as usize];
                let next_entry = match iterator_slot {
                    Some(ForeachIterator::ByValue {
                        array_value,
                        next_position,
                    }) => {
                        array_value
                            .find_next_position(*next_position)
                            .and_then(|entry_position| {
                                *next_position = entry_position + 1;
                                array_value.get_entry_at_position(entry_position).map(
                                    |(array_key, element_value)| {
                                        (array_key, element_value.resolve_reference())
                                    },
                                )
                            })
                    }
                    Some(ForeachIterator::ByReference {
                        container_cell,
                        next_position,
                        storage_id,
                    }) => {
                        let fetch_result = container_cell.update_value(|container_value| {
                            let PhpValue::Array(array_value) = container_value else {
                                return Err(container_value.clone());
                            };
                            if array_value.get_storage_id() != *storage_id {
                                // A copy of the walked array (copy-on-write)
                                // keeps the position; a different array
                                // starts at its internal pointer.
                                if !array_value.is_copy_of(*storage_id) {
                                    array_value.begin_iteration();
                                    *next_position = array_value.get_pointer_position();
                                }
                                *storage_id = array_value.get_storage_id();
                            }
                            let Some(entry_position) =
                                array_value.find_next_position(*next_position)
                            else {
                                array_value.end_iteration();
                                return Ok(None);
                            };
                            let Some((array_key, _)) =
                                array_value.get_entry_at_position(entry_position)
                            else {
                                return Ok(None);
                            };
                            let element_value = array_value
                                .get_value_mut_at_position(entry_position)
                                .expect("the position was just found");
                            let element_reference = match element_value {
                                PhpValue::Reference(element_reference) => element_reference.clone(),
                                plain_value => {
                                    let element_reference =
                                        PhpReference::create_reference(std::mem::take(plain_value));
                                    *plain_value = PhpValue::Reference(element_reference.clone());
                                    element_reference
                                }
                            };
                            *next_position = entry_position + 1;
                            Ok(Some((array_key, PhpValue::Reference(element_reference))))
                        });
                        match fetch_result {
                            Ok(next_entry) => next_entry,
                            // The variable no longer holds an array.
                            Err(other_value) => {
                                *iterator_slot = None;
                                self.report_foreach_type(&other_value)?;
                                return Ok(InstructionFlow::JumpTo(*end_index));
                            }
                        }
                    }
                    None => None,
                };
                let Some((array_key, element_value)) = next_entry else {
                    current_frame.iterator_items[*iterator_index as usize] = None;
                    return Ok(InstructionFlow::JumpTo(*end_index));
                };
                current_frame.temporary_slot_items[*value_slot as usize] = element_value;
                if let Some(key_slot) = key_slot {
                    current_frame.temporary_slot_items[*key_slot as usize] = match array_key {
                        ArrayKey::Int(int_key) => PhpValue::Int(int_key),
                        ArrayKey::String(string_key) => PhpValue::String(string_key),
                    };
                }
            }
            Instruction::FetchUnitPath {
                is_directory,
                result_slot,
            } => {
                let unit_path = self.get_unit_path(&current_frame.function_handle);
                let path_text = if *is_directory {
                    std::path::Path::new(unit_path)
                        .parent()
                        .map(|parent_path| parent_path.to_string_lossy().into_owned())
                        .unwrap_or_default()
                } else {
                    unit_path.to_string()
                };
                current_frame.temporary_slot_items[*result_slot as usize] =
                    PhpValue::from(path_text.as_str());
            }
            Instruction::BuildString {
                part_items,
                result_slot,
            } => {
                let mut joined_string = PhpString::create_empty();
                for part_operand in part_items {
                    let part_value =
                        self.read_operand(compiled_function, current_frame, *part_operand);
                    let part_string = convert_operand_to_string(
                        &part_value,
                        &runtime_setting,
                        &mut self.diagnostic_items,
                    )?;
                    joined_string.append_byte_slice(part_string.get_byte_slice());
                }
                current_frame.temporary_slot_items[*result_slot as usize] =
                    PhpValue::String(joined_string);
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

    /// The path a compiled unit was loaded from (`__FILE__`). Only the
    /// main script exists so far; `include` adds more units.
    fn get_unit_path(&self, function_handle: &FunctionHandle) -> &str {
        let _ = function_handle;
        self.script_path
    }

    /// "Undefined variable $a" for `$a[...] op= ...` and `$a[...]++` when
    /// `$a` is unset (a plain assignment creates it silently).
    fn warn_undefined_root(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &CallFrame,
        variable_slot: u32,
    ) {
        if current_frame.variable_slot_items[variable_slot as usize].is_none() {
            let variable_name = String::from_utf8_lossy(
                &compiled_function.variable_name_items[variable_slot as usize],
            );
            self.diagnostic_items
                .push(RuntimeDiagnostic::create_warning(format!(
                    "Undefined variable ${variable_name}"
                )));
        }
    }

    /// The keys of an element path, read from their operands.
    fn read_path_key_items(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &CallFrame,
        element_path: &ElementPath,
    ) -> Vec<PathKey> {
        element_path
            .dimension_items
            .iter()
            .map(|dimension_key| match dimension_key {
                DimensionKey::Append => PathKey::Append,
                DimensionKey::Key(key_operand) => {
                    PathKey::Key(self.read_operand(compiled_function, current_frame, *key_operand))
                }
            })
            .collect()
    }

    /// Reads `$a[k1][k2]` as an expression would.
    fn read_path_value(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &CallFrame,
        element_path: &ElementPath,
    ) -> Result<PhpValue, RaisedError> {
        if element_path
            .dimension_items
            .iter()
            .any(|dimension_key| matches!(dimension_key, DimensionKey::Append))
        {
            return Err(RaisedError {
                thrown_error: ThrownError::create_error("Error", "Cannot use [] for reading"),
                is_fatal_error: true,
                builtin_trace_entry: None,
            });
        }
        let path_key_items =
            self.read_path_key_items(compiled_function, current_frame, element_path);
        let mut current_value = self.read_operand(
            compiled_function,
            current_frame,
            Operand::Variable(element_path.variable_slot),
        );
        for path_key in &path_key_items {
            let PathKey::Key(key_value) = path_key else {
                return Err(ThrownError::create_error("Error", "Cannot use [] for reading").into());
            };
            current_value = fetch_dimension(
                &current_value,
                key_value,
                FetchMode::Read,
                &mut self.diagnostic_items,
            )?;
        }
        Ok(current_value)
    }

    /// The reference cell of a source, making the variable or element a
    /// reference first if needed.
    fn take_reference(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        reference_source: &ReferenceSource,
    ) -> Result<PhpReference, RaisedError> {
        Ok(match reference_source {
            ReferenceSource::Variable(variable_slot) => {
                make_slot_reference(current_frame, *variable_slot)
            }
            ReferenceSource::Temporary(temporary_slot) => {
                match std::mem::take(
                    &mut current_frame.temporary_slot_items[*temporary_slot as usize],
                ) {
                    PhpValue::Reference(php_reference) => php_reference,
                    plain_value => PhpReference::create_reference(plain_value),
                }
            }
            ReferenceSource::Path(element_path) => {
                let path_key_items =
                    self.read_path_key_items(compiled_function, current_frame, element_path);
                self.take_path_reference(current_frame, element_path, &path_key_items)?
            }
        })
    }

    /// The reference cell of an element, making the element a reference
    /// first if needed.
    fn take_path_reference(
        &mut self,
        current_frame: &mut CallFrame,
        element_path: &ElementPath,
        path_key_items: &[PathKey],
    ) -> Result<PhpReference, RaisedError> {
        Ok(modify_path(
            get_root_value(current_frame, element_path.variable_slot),
            path_key_items,
            true,
            &mut self.diagnostic_items,
            &mut |path_element, _| match path_element {
                PathElement::Value { element_value, .. } => Ok(match element_value {
                    PhpValue::Reference(php_reference) => php_reference.clone(),
                    plain_value => {
                        let php_reference =
                            PhpReference::create_reference(std::mem::take(plain_value));
                        *plain_value = PhpValue::Reference(php_reference.clone());
                        php_reference
                    }
                }),
                PathElement::StringOffset { .. } => Err(ThrownError::create_error(
                    "Error",
                    "Cannot create references to/from string offsets",
                )),
            },
        )?)
    }

    /// Binds a variable or element to a reference cell (`target = &...`).
    fn bind_reference(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        store_target: &StoreTarget,
        php_reference: PhpReference,
    ) -> Result<(), RaisedError> {
        match store_target {
            StoreTarget::Variable(variable_slot) => {
                current_frame.variable_slot_items[*variable_slot as usize] =
                    Some(PhpValue::Reference(php_reference));
            }
            StoreTarget::Path(element_path) => {
                let path_key_items =
                    self.read_path_key_items(compiled_function, current_frame, element_path);
                modify_path(
                    get_root_value(current_frame, element_path.variable_slot),
                    &path_key_items,
                    true,
                    &mut self.diagnostic_items,
                    &mut |path_element, _| match path_element {
                        PathElement::Value { element_value, .. } => {
                            *element_value = PhpValue::Reference(php_reference.clone());
                            Ok(())
                        }
                        PathElement::StringOffset { .. } => Err(ThrownError::create_error(
                            "Error",
                            "Cannot create references to/from string offsets",
                        )),
                    },
                )?;
            }
        }
        Ok(())
    }

    /// Adds an element to the array literal being built in a temporary.
    fn add_array_element(
        &mut self,
        current_frame: &mut CallFrame,
        array_slot: u32,
        key_value: Option<PhpValue>,
        element_value: PhpValue,
    ) -> Result<(), RaisedError> {
        let PhpValue::Array(mut array_value) =
            std::mem::take(&mut current_frame.temporary_slot_items[array_slot as usize])
        else {
            unreachable!("InitArray put an array here");
        };
        let add_result = match key_value {
            Some(key_value) => {
                match convert_to_array_key(&key_value, "array", &mut self.diagnostic_items) {
                    Ok(array_key) => {
                        array_value.set_value(array_key, element_value);
                        Ok(())
                    }
                    Err(thrown_error) => Err(thrown_error),
                }
            }
            None => array_value
                .push_value(element_value)
                .map(|_| ())
                .map_err(|_| {
                    ThrownError::create_error(
                        "Error",
                        "Cannot add element to the array as the next element is already occupied",
                    )
                }),
        };
        current_frame.temporary_slot_items[array_slot as usize] = PhpValue::Array(array_value);
        Ok(add_result?)
    }

    /// The warning for `foreach` over something that isn't an array
    /// ("..., true given", "..., int given").
    fn report_foreach_type(&mut self, subject_value: &PhpValue) -> Result<(), RaisedError> {
        let type_word = match subject_value {
            PhpValue::Object(_) => {
                return Err(ThrownError::create_error(
                    "Error",
                    "foreach over objects is not supported by nphp yet",
                )
                .into());
            }
            PhpValue::Bool(true) => "true".to_string(),
            PhpValue::Bool(false) => "false".to_string(),
            other_value => other_value.get_type_name(),
        };
        self.diagnostic_items
            .push(RuntimeDiagnostic::create_warning(format!(
                "foreach() argument must be of type array|object, {type_word} given"
            )));
        Ok(())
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
                is_fatal_error: false,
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
                        is_fatal_error: false,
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
            BuiltinFunction::Count => {
                let argument_count = pending_call.positional_items.len();
                if !(1..=2).contains(&argument_count) {
                    let expected_text = if argument_count == 0 {
                        "at least 1 argument"
                    } else {
                        "at most 2 arguments"
                    };
                    return Err(RaisedError {
                        is_fatal_error: false,
                        thrown_error: ThrownError::create_error(
                            "ArgumentCountError",
                            format!("count() expects {expected_text}, {argument_count} given"),
                        ),
                        builtin_trace_entry: Some(make_trace_entry(self)),
                    });
                }
                let is_recursive = pending_call
                    .positional_items
                    .get(1)
                    .is_some_and(|mode_value| {
                        matches!(mode_value.resolve_reference(), PhpValue::Int(1))
                    });
                match count_array_elements(
                    &pending_call.positional_items[0],
                    is_recursive,
                    &mut self.diagnostic_items,
                ) {
                    Some(element_count) => Ok(Some(PhpValue::Int(element_count))),
                    None => Err(RaisedError {
                        is_fatal_error: false,
                        thrown_error: ThrownError::create_error(
                            "TypeError",
                            format!(
                                "count(): Argument #1 ($value) must be of type Countable|array, {} given",
                                pending_call.positional_items[0].get_type_name()
                            ),
                        ),
                        // PHP compiles count() to its own instruction, so
                        // this error has no call line in the trace.
                        builtin_trace_entry: None,
                    }),
                }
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
            iterator_items: (0..compiled_function.iterator_count)
                .map(|_| None)
                .collect(),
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
