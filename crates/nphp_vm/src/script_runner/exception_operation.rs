//! Exceptions.
//!
//! Every error the VM raises becomes a real exception object of PHP's
//! classes (`Error`, `TypeError`, `DivisionByZeroError`, ...), so PHP
//! code can catch it. An exception records where it was created: its
//! file, line and stack trace (`getTrace()`), as php-src's
//! `zend_default_exception_new` does.
//!
//! When an exception is thrown, [`ScriptRunner::unwind_exception`] looks
//! for a handler in the function's `try` regions: a `catch` that may
//! match, or a `finally` block to run first. Without one the function is
//! left and the search goes on in its caller. With no caller left, the
//! exception is uncaught: PHP prints its `__toString()`.

use std::rc::Rc;

use nphp_compiler::bytecode::{
    ClassFlavor, CompiledClass, CompiledFunction, Instruction, MemberVisibility,
};
use nphp_runtime::{ArrayKey, ObjectHandle, PhpArray, PhpString, PhpValue};

use super::class_registry::{
    ClassLinkInput, MethodBody, RuntimeClass, add_builtin_method, add_builtin_property, link_class,
};
use super::{
    CallFrame, InstructionFlow, PendingCall, RaisedError, RunStop, ScriptRunner, TraceArgument,
    assign_variable_slot, read_constant_name,
};
use crate::builtin_registry::BuiltinFunction;
use crate::value_operation::ThrownError;

/// What a `finally` block does when it ends.
pub(super) enum PendingAction {
    /// Throw this exception on.
    Throw(ObjectHandle),
    /// Return this value from the function.
    Return(PhpValue),
    /// Go to this instruction.
    Jump(u32),
}

/// One call in a stack trace.
#[derive(Clone)]
pub(super) struct TraceEntry {
    /// The file and line of the call; none for a call the engine made.
    pub(super) file_path: Option<Rc<str>>,
    pub(super) line_number: u32,
    pub(super) function_name: String,
    /// For a method: its class and `->` or `::`.
    pub(super) class_name: Option<String>,
    pub(super) call_type: Option<&'static str>,
    pub(super) argument_items: Vec<TraceArgument>,
    /// The object of a method call (`debug_backtrace()`'s `object`).
    pub(super) this_object: Option<ObjectHandle>,
}

impl TraceEntry {
    /// The entry of a built-in function (or method, `Class::method`) that
    /// raised an error.
    pub(super) fn create_builtin(
        file_path: Rc<str>,
        line_number: u32,
        function_label: &str,
        argument_items: Vec<TraceArgument>,
    ) -> Self {
        let (class_name, call_type, function_name) = match function_label.split_once("::") {
            Some((class_text, method_text)) => (
                Some(class_text.to_string()),
                Some("::"),
                method_text.to_string(),
            ),
            None => (None, None, function_label.to_string()),
        };
        Self {
            file_path: Some(file_path),
            line_number,
            function_name,
            class_name,
            call_type,
            argument_items,
            this_object: None,
        }
    }
}

/// PHP's built-in exception classes: (name, parent, interfaces).
const THROWABLE_CLASS_ITEMS: &[(&str, Option<&str>, &[&str])] = &[
    ("Throwable", None, &["Stringable"]),
    ("Exception", None, &["Throwable"]),
    ("Error", None, &["Throwable"]),
    ("ErrorException", Some("Exception"), &[]),
    ("CompileError", Some("Error"), &[]),
    ("ParseError", Some("CompileError"), &[]),
    ("TypeError", Some("Error"), &[]),
    ("ArgumentCountError", Some("TypeError"), &[]),
    ("ValueError", Some("Error"), &[]),
    ("ArithmeticError", Some("Error"), &[]),
    ("DivisionByZeroError", Some("ArithmeticError"), &[]),
    ("UnhandledMatchError", Some("Error"), &[]),
    ("FiberError", Some("Error"), &[]),
    ("LogicException", Some("Exception"), &[]),
    ("BadFunctionCallException", Some("LogicException"), &[]),
    (
        "BadMethodCallException",
        Some("BadFunctionCallException"),
        &[],
    ),
    ("DomainException", Some("LogicException"), &[]),
    ("InvalidArgumentException", Some("LogicException"), &[]),
    ("LengthException", Some("LogicException"), &[]),
    ("OutOfRangeException", Some("LogicException"), &[]),
    ("RuntimeException", Some("Exception"), &[]),
    ("OutOfBoundsException", Some("RuntimeException"), &[]),
    ("OverflowException", Some("RuntimeException"), &[]),
    ("RangeException", Some("RuntimeException"), &[]),
    ("UnderflowException", Some("RuntimeException"), &[]),
    ("UnexpectedValueException", Some("RuntimeException"), &[]),
];

/// `E_ERROR`, the default severity of an `ErrorException`.
const DEFAULT_SEVERITY: i64 = 1;

impl ScriptRunner<'_> {
    /// Declares `Throwable`, `Exception`, `Error` and the classes below
    /// them.
    pub(super) fn register_throwable_classes(&mut self) {
        for (class_name, parent_name, interface_name_items) in THROWABLE_CLASS_ITEMS {
            let is_interface = *class_name == "Throwable";
            let compiled_class = CompiledClass {
                class_name: class_name.as_bytes().into(),
                declared_line: 0,
                class_flavor: if is_interface {
                    ClassFlavor::Interface
                } else {
                    ClassFlavor::Class
                },
                // `Exception` and `Error` get their methods (`__toString()`,
                // `Stringable`'s) after they are linked.
                is_abstract: matches!(*class_name, "Exception" | "Error"),
                is_final: false,
                allows_dynamic_properties: false,
                parent_name: parent_name.map(|parent_name| parent_name.as_bytes().into()),
                interface_name_items: interface_name_items
                    .iter()
                    .map(|interface_name| interface_name.as_bytes().into())
                    .collect(),
                constant_items: Vec::new(),
                property_items: Vec::new(),
                method_items: Vec::new(),
                trait_use_items: Vec::new(),
                enum_backing: None,
                is_anonymous: false,
                is_readonly: false,
                end_line: 0,
                doc_comment: None,
                attribute_items: Vec::new(),
            };
            let class_id = self.class_items.len() as u32;
            let parent_class =
                parent_name.and_then(|parent_name| self.find_class(parent_name.as_bytes()));
            let interface_items = interface_name_items
                .iter()
                .filter_map(|interface_name| self.find_class(interface_name.as_bytes()))
                .collect();
            let make_function_handle =
                |_: u32| -> super::FunctionHandle { unreachable!("built-in classes have no code") };
            let find_class_name = |_: &[u8]| None;
            let Ok(mut runtime_class) = link_class(ClassLinkInput {
                class_id,
                compiled_class: &compiled_class,
                make_function_handle: &make_function_handle,
                source_key: (0, u32::MAX - class_id),
                declared_path: Rc::from(""),
                parent_class,
                interface_items,
                trait_items: Vec::new(),
                find_class_name: &find_class_name,
            }) else {
                unreachable!("the built-in exception classes link");
            };
            match *class_name {
                "Exception" | "Error" => {
                    self.add_throwable_members(&mut runtime_class);
                    runtime_class.is_abstract = false;
                    // PHP gives a built-in class with `__toString` the
                    // `Stringable` interface before the ones it declares.
                    runtime_class.interface_name_items =
                        vec![PhpString::from("Stringable"), PhpString::from("Throwable")];
                }
                "ErrorException" => {
                    let mut default_table = runtime_class
                        .parent_class
                        .as_ref()
                        .and_then(|parent_class| parent_class.default_table.borrow().clone())
                        .unwrap_or_else(PhpArray::create_empty);
                    add_builtin_property(
                        &mut runtime_class,
                        &mut default_table,
                        "severity",
                        MemberVisibility::Protected,
                        PhpValue::Int(DEFAULT_SEVERITY),
                    );
                    *runtime_class.default_table.borrow_mut() = Some(default_table);
                    runtime_class.is_initialized.set(true);
                    add_builtin_method(
                        &mut runtime_class,
                        "__construct",
                        BuiltinFunction::ErrorExceptionConstruct,
                        false,
                        false,
                    );
                    add_builtin_method(
                        &mut runtime_class,
                        "getSeverity",
                        BuiltinFunction::ErrorExceptionGetSeverity,
                        false,
                        true,
                    );
                    runtime_class.magic_method_set.constructor_method =
                        runtime_class.method_map.get(&b"__construct"[..]).cloned();
                }
                _ => {}
            }
            let runtime_class = Rc::new(runtime_class);
            self.class_map
                .insert(runtime_class.lower_name.clone(), class_id);
            self.exact_class_map
                .insert(runtime_class.class_name.get_byte_slice().to_vec(), class_id);
            self.class_items.push(runtime_class);
        }
    }

    /// `Exception` and `Error`'s properties (in PHP's order) and methods.
    fn add_throwable_members(&self, runtime_class: &mut RuntimeClass) {
        let mut default_table = PhpArray::create_empty();
        for (property_name, visibility, default_value) in [
            ("message", MemberVisibility::Protected, PhpValue::from("")),
            ("string", MemberVisibility::Private, PhpValue::from("")),
            ("code", MemberVisibility::Protected, PhpValue::Int(0)),
            ("file", MemberVisibility::Protected, PhpValue::from("")),
            ("line", MemberVisibility::Protected, PhpValue::Int(0)),
            (
                "trace",
                MemberVisibility::Private,
                PhpValue::Array(PhpArray::create_empty()),
            ),
            ("previous", MemberVisibility::Private, PhpValue::Null),
        ] {
            add_builtin_property(
                runtime_class,
                &mut default_table,
                property_name,
                visibility,
                default_value,
            );
        }
        *runtime_class.default_table.borrow_mut() = Some(default_table);
        runtime_class.is_initialized.set(true);
        // In php-src's order (`ReflectionClass::getMethods()`), with
        // `Stringable::__toString()` last.
        runtime_class
            .method_order_items
            .retain(|lower_method| lower_method != b"__tostring");
        runtime_class.method_map.remove(&b"__tostring"[..]);
        for (method_name, builtin_function, is_final) in [
            ("__clone", BuiltinFunction::ThrowableClone, false),
            ("__construct", BuiltinFunction::ThrowableConstruct, false),
            ("__wakeup", BuiltinFunction::ThrowableWakeup, false),
            ("getMessage", BuiltinFunction::ThrowableGetMessage, true),
            ("getCode", BuiltinFunction::ThrowableGetCode, true),
            ("getFile", BuiltinFunction::ThrowableGetFile, true),
            ("getLine", BuiltinFunction::ThrowableGetLine, true),
            ("getTrace", BuiltinFunction::ThrowableGetTrace, true),
            ("getPrevious", BuiltinFunction::ThrowableGetPrevious, true),
            (
                "getTraceAsString",
                BuiltinFunction::ThrowableGetTraceAsString,
                true,
            ),
            ("__toString", BuiltinFunction::ThrowableToString, false),
        ] {
            add_builtin_method(
                runtime_class,
                method_name,
                builtin_function,
                false,
                is_final,
            );
        }
        if let Some(clone_method) = runtime_class.method_map.get_mut(&b"__clone"[..])
            && let Some(clone_method) = Rc::get_mut(clone_method)
        {
            clone_method.visibility = MemberVisibility::Private;
        }
        runtime_class.magic_method_set.constructor_method =
            runtime_class.method_map.get(&b"__construct"[..]).cloned();
        runtime_class.magic_method_set.to_string_method =
            runtime_class.method_map.get(&b"__tostring"[..]).cloned();
    }

    /// The instructions of `throw`, `catch` and `finally`.
    pub(super) fn run_exception_instruction(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        instruction: &Instruction,
    ) -> Result<InstructionFlow, RaisedError> {
        match instruction {
            Instruction::Throw { value_operand } => {
                let thrown_value =
                    self.read_operand(compiled_function, current_frame, *value_operand);
                let PhpValue::Object(thrown_object) = thrown_value.resolve_reference() else {
                    return Err(ThrownError::create_error("Error", "Can only throw objects").into());
                };
                if !self.is_throwable_object(&thrown_object) {
                    return Err(ThrownError::create_error(
                        "Error",
                        "Cannot throw objects that do not implement Throwable",
                    )
                    .into());
                }
                Err(RaisedError::from_object(thrown_object))
            }
            Instruction::CatchException {
                class_name_index_items,
                variable_slot,
                next_index,
            } => {
                let caught_exception = current_frame
                    .caught_exception
                    .clone()
                    .expect("a catch runs with an exception");
                let exception_class = self.get_object_class(&caught_exception);
                // A destroyed fiber's unwinding is never caught.
                let is_graceful_exit =
                    self.graceful_exit_id == Some(caught_exception.get_object_id());
                let is_match = !is_graceful_exit
                    && class_name_index_items.iter().any(|name_index| {
                        self.find_class(read_constant_name(compiled_function, *name_index))
                            .is_some_and(|catch_class| exception_class.is_subclass_of(&catch_class))
                    });
                if !is_match {
                    return Ok(InstructionFlow::JumpTo(*next_index));
                }
                current_frame.caught_exception = None;
                if let Some(variable_slot) = variable_slot {
                    assign_variable_slot(
                        current_frame,
                        *variable_slot,
                        PhpValue::Object(caught_exception),
                    );
                }
                Ok(InstructionFlow::Next)
            }
            Instruction::Rethrow => {
                let caught_exception = current_frame
                    .caught_exception
                    .take()
                    .expect("a catch runs with an exception");
                Err(RaisedError::from_object(caught_exception))
            }
            Instruction::JumpViaFinally {
                region_index,
                target_index,
            } => Ok(self.enter_finally(
                current_frame,
                *region_index,
                PendingAction::Jump(*target_index),
            )),
            Instruction::ReturnViaFinally {
                region_index,
                value_operand,
            } => {
                let return_value = value_operand.map(|value_operand| {
                    self.take_operand(compiled_function, current_frame, value_operand)
                });
                let return_value = self.check_return_type(current_frame, return_value)?;
                Ok(self.enter_finally(
                    current_frame,
                    *region_index,
                    PendingAction::Return(return_value),
                ))
            }
            Instruction::FinallyEnd { region_index } => {
                let pending_action = current_frame
                    .pending_action_items
                    .get_mut(*region_index as usize)
                    .and_then(Option::take);
                let current_index = current_frame.instruction_index as u32;
                match pending_action {
                    None => Ok(InstructionFlow::Next),
                    Some(PendingAction::Throw(thrown_object)) => {
                        Err(RaisedError::from_object(thrown_object))
                    }
                    Some(PendingAction::Return(return_value)) => {
                        // An outer `finally` runs first.
                        match find_outer_finally(
                            compiled_function,
                            *region_index,
                            current_index,
                            None,
                        ) {
                            Some(outer_index) => Ok(self.enter_finally(
                                current_frame,
                                outer_index,
                                PendingAction::Return(return_value),
                            )),
                            None => Ok(InstructionFlow::Return(return_value)),
                        }
                    }
                    Some(PendingAction::Jump(target_index)) => {
                        match find_outer_finally(
                            compiled_function,
                            *region_index,
                            current_index,
                            Some(target_index),
                        ) {
                            Some(outer_index) => Ok(self.enter_finally(
                                current_frame,
                                outer_index,
                                PendingAction::Jump(target_index),
                            )),
                            None => Ok(InstructionFlow::JumpTo(target_index)),
                        }
                    }
                }
            }
            other_instruction => {
                unreachable!("not an exception instruction: {other_instruction:?}")
            }
        }
    }

    /// Records what to do after a `finally` block and goes to it.
    fn enter_finally(
        &mut self,
        current_frame: &mut CallFrame,
        region_index: u32,
        pending_action: PendingAction,
    ) -> InstructionFlow {
        let try_region = current_frame
            .function_handle
            .get_function()
            .try_region_items[region_index as usize];
        set_pending_action(current_frame, region_index, pending_action);
        InstructionFlow::JumpTo(try_region.finally_start.expect("a region with finally"))
    }

    /// Hands an exception to a handler: in `current_frame` (thrown at
    /// `instruction_index`), or in its callers. Returns `None` when a
    /// handler was found (the frame with it is back on the stack), else
    /// how the run stops (uncaught, or out of a nested call).
    pub(super) fn unwind_exception(
        &mut self,
        mut current_frame: Box<CallFrame>,
        mut thrown_object: ObjectHandle,
        mut instruction_index: usize,
    ) -> Option<RunStop> {
        loop {
            if !current_frame.pending_call_items.is_empty()
                || !current_frame.constructing_slot_items.is_empty()
            {
                abandon_unfinished_calls(&mut current_frame);
                thrown_object = self.destroy_released_objects(&mut current_frame, thrown_object);
            }
            if let Some(handler_index) =
                self.find_exception_handler(&mut current_frame, instruction_index, &thrown_object)
            {
                current_frame.instruction_index = handler_index;
                // `@` expressions the exception left are over.
                let silence_base = current_frame.silence_base;
                if let Some(saved_reporting) =
                    self.engine_state.silence_stack.get(silence_base).copied()
                {
                    self.engine_state.error_reporting = saved_reporting;
                    self.engine_state.silence_stack.truncate(silence_base);
                }
                self.frame_items.push(current_frame);
                return None;
            }
            if current_frame.is_call_boundary {
                drop(current_frame);
                return Some(RunStop::BoundaryThrown(thrown_object));
            }
            let Some(mut caller_frame) = self.frame_items.pop() else {
                // The locals of the functions left are destroyed first; the
                // globals stay for the shutdown destructors.
                self.frame_items.push(current_frame);
                if let Some(run_stop) = self.run_pending_destructors() {
                    return Some(run_stop);
                }
                return Some(self.make_uncaught_stop(&thrown_object));
            };
            // An included file hands the includer's variables back.
            if current_frame.slot_translation.is_some() {
                caller_frame.variable_slot_items =
                    std::mem::take(&mut current_frame.variable_slot_items);
                caller_frame.slot_name_items = current_frame.slot_name_items.take();
            }
            drop(current_frame);
            // The caller is at the instruction after its call.
            instruction_index = caller_frame.instruction_index.saturating_sub(1);
            current_frame = caller_frame;
        }
    }

    /// Where an exception thrown at `instruction_index` goes in this
    /// frame: a `catch` of the innermost `try` around it, or a `finally`
    /// block to run first.
    fn find_exception_handler(
        &self,
        current_frame: &mut CallFrame,
        instruction_index: usize,
        thrown_object: &ObjectHandle,
    ) -> Option<usize> {
        let function_handle = current_frame.function_handle.clone();
        let compiled_function = function_handle.get_function();
        let instruction_index = instruction_index as u32;
        let mut found_target = None;
        for (region_index, try_region) in
            compiled_function.try_region_items.iter().enumerate().rev()
        {
            let is_in_try =
                try_region.try_start <= instruction_index && instruction_index < try_region.try_end;
            let is_in_catch =
                try_region.try_end <= instruction_index && instruction_index < try_region.catch_end;
            if is_in_try && let Some(catch_start) = try_region.catch_start {
                found_target = Some((region_index, catch_start, true));
                break;
            }
            if (is_in_try || is_in_catch)
                && let Some(finally_start) = try_region.finally_start
            {
                found_target = Some((region_index, finally_start, false));
                break;
            }
        }
        // Thrown in a `finally` block that the exception leaves: what the
        // block was going to do is dropped, and an exception it was going
        // to throw on becomes the new one's previous exception. A handler
        // inside the `finally` block keeps it (php-src's
        // `zend_dispatch_try_catch_finally_helper()` only walks out to the
        // handler).
        let handler_start = found_target.map(|(handler_region, _, _)| {
            compiled_function.try_region_items[handler_region].try_start
        });
        for (region_index, try_region) in compiled_function.try_region_items.iter().enumerate() {
            let (Some(finally_start), Some(finally_end)) =
                (try_region.finally_start, try_region.finally_end)
            else {
                continue;
            };
            let is_in_finally =
                finally_start <= instruction_index && instruction_index <= finally_end;
            let is_handled_inside = handler_start.is_some_and(|handler_start| {
                finally_start <= handler_start && handler_start <= finally_end
            });
            if !is_in_finally || is_handled_inside {
                continue;
            }
            if let Some(PendingAction::Throw(pending_object)) = current_frame
                .pending_action_items
                .get_mut(region_index)
                .and_then(Option::take)
            {
                self.chain_previous_exception(thrown_object, pending_object);
            }
        }
        let (region_index, target_index, is_catch) = found_target?;
        if is_catch {
            current_frame.caught_exception = Some(thrown_object.clone());
        } else {
            set_pending_action(
                current_frame,
                region_index as u32,
                PendingAction::Throw(thrown_object.clone()),
            );
        }
        Some(target_index as usize)
    }

    /// Runs the destructors of objects released while an exception is
    /// being raised in `current_frame`. An exception a destructor throws
    /// replaces it, with it as its previous exception.
    pub(super) fn destroy_released_objects(
        &mut self,
        current_frame: &mut CallFrame,
        mut thrown_object: ObjectHandle,
    ) -> ObjectHandle {
        loop {
            let released_items = nphp_runtime::php_object::take_pending_destructor_items();
            if released_items.is_empty() {
                return thrown_object;
            }
            // The frame goes on the stack so the destructors see it.
            let placeholder_frame = self.create_placeholder_frame(current_frame);
            let saved_frame = std::mem::replace(current_frame, placeholder_frame);
            self.frame_items.push(Box::new(saved_frame));
            for released_object in released_items {
                if let Err(raised_error) = self.call_destructor(&released_object) {
                    if raised_error.stop_reason.is_some() {
                        continue;
                    }
                    let new_object = match raised_error.thrown_object {
                        Some(new_object) => new_object,
                        None => {
                            let line_number = self.find_current_line();
                            let top_frame = self.frame_items.pop().expect("pushed above");
                            let new_object = self.create_error_object(
                                &raised_error.thrown_error,
                                raised_error
                                    .builtin_trace_entry
                                    .map(|trace_entry| *trace_entry),
                                &top_frame,
                                line_number,
                            );
                            self.frame_items.push(top_frame);
                            new_object
                        }
                    };
                    self.chain_previous_exception(&new_object, thrown_object);
                    thrown_object = new_object;
                }
            }
            *current_frame = *self.frame_items.pop().expect("pushed above");
        }
    }

    /// Makes `previous_object` the previous exception at the end of
    /// `exception_object`'s chain (php-src's `zend_exception_set_previous`).
    pub(super) fn chain_previous_exception(
        &self,
        exception_object: &ObjectHandle,
        previous_object: ObjectHandle,
    ) {
        if exception_object.is_same_object(&previous_object) {
            return;
        }
        let mut current_object = exception_object.clone();
        loop {
            let previous_key =
                make_private_key(self.get_throwable_root(&current_object), "previous");
            match current_object
                .read_property(&previous_key)
                .map(|previous_value| previous_value.resolve_reference())
            {
                Some(PhpValue::Object(next_object)) => {
                    // Already in the chain.
                    if next_object.is_same_object(&previous_object) {
                        return;
                    }
                    current_object = next_object;
                }
                _ => {
                    current_object.write_property(previous_key, PhpValue::Object(previous_object));
                    return;
                }
            }
        }
    }

    /// An exception object for an error the VM raised: `Error`,
    /// `TypeError`, ... with the message, where it happened, and the
    /// stack trace (starting with the built-in function that raised it,
    /// if any).
    pub(super) fn create_error_object(
        &mut self,
        thrown_error: &ThrownError,
        builtin_trace_entry: Option<TraceEntry>,
        current_frame: &CallFrame,
        line_number: u32,
    ) -> ObjectHandle {
        let error_class = self
            .find_class(thrown_error.class_name.as_bytes())
            .or_else(|| self.find_class(b"Error"))
            .expect("Error is built in");
        let error_object = ObjectHandle::create_object(error_class.class_name.clone(), false);
        let default_table = self.find_default_table(&error_class);
        error_object.update_property_table(|property_table| *property_table = default_table);
        self.fill_exception_origin(
            &error_object,
            current_frame,
            line_number,
            builtin_trace_entry,
        );
        error_object.write_property(
            PhpString::from("\0*\0message"),
            PhpValue::String(PhpString::from(thrown_error.error_message.as_str())),
        );
        error_object
    }

    /// Sets a new exception's file, line and trace: where it is created.
    pub(super) fn fill_exception_origin(
        &self,
        exception_object: &ObjectHandle,
        current_frame: &CallFrame,
        line_number: u32,
        builtin_trace_entry: Option<TraceEntry>,
    ) {
        let trace_entry_items = self.collect_trace_entries(builtin_trace_entry, current_frame);
        let root_name = self.get_throwable_root(exception_object);
        // An exception made inside a built-in function comes from the line
        // of PHP code that called it, through any built-in functions that
        // called each other (`unserialize()` calling a built-in
        // `__unserialize()`), as php-src's `zend_get_executed_filename()`.
        let is_internal_frame = |call_frame: &CallFrame| {
            call_frame.function_handle.function_index.is_some()
                && call_frame.function_handle.get_function().is_internal
        };
        let (origin_path, origin_line) = if is_internal_frame(current_frame) {
            let mut origin_item = (&current_frame.call_path, current_frame.call_line);
            for caller_frame in self.frame_items.iter().rev() {
                if !is_internal_frame(caller_frame) {
                    break;
                }
                origin_item = (&caller_frame.call_path, caller_frame.call_line);
            }
            origin_item
        } else {
            (&current_frame.function_handle.unit_path, line_number)
        };
        exception_object.write_property(
            PhpString::from("\0*\0file"),
            PhpValue::String(PhpString::from(&**origin_path)),
        );
        exception_object.write_property(
            PhpString::from("\0*\0line"),
            PhpValue::Int(i64::from(origin_line)),
        );
        exception_object.write_property(
            make_private_key(root_name, "trace"),
            // `zend.exception_ignore_args` leaves the arguments out, as
            // php-src's `DEBUG_BACKTRACE_IGNORE_ARGS`.
            PhpValue::Array(if self.is_ini_flag_on("zend.exception_ignore_args") {
                self.convert_backtrace_entries(&trace_entry_items, false, true)
            } else {
                self.convert_trace_entries(&trace_entry_items)
            }),
        );
    }

    /// Whether an object is an exception (implements `Throwable`).
    pub(super) fn is_throwable_object(&self, object_handle: &ObjectHandle) -> bool {
        self.get_object_class(object_handle)
            .ancestor_name_set
            .contains(&b"throwable"[..])
    }

    /// The calls on the stack, innermost first, as stack traces list them.
    pub(super) fn collect_trace_entries(
        &self,
        builtin_trace_entry: Option<TraceEntry>,
        top_frame: &CallFrame,
    ) -> Vec<TraceEntry> {
        let mut trace_entry_items: Vec<TraceEntry> = builtin_trace_entry.into_iter().collect();
        let frame_chain: Vec<&CallFrame> = std::iter::once(top_frame)
            .chain(
                self.frame_items
                    .iter()
                    .rev()
                    .map(|boxed_frame| &**boxed_frame),
            )
            .collect();
        for (chain_index, call_frame) in frame_chain.iter().copied().enumerate() {
            // A call made by a built-in function (`array_map`'s callback)
            // shows as `[internal function]`.
            let is_called_internally =
                frame_chain
                    .get(chain_index + 1)
                    .is_some_and(|caller_frame| {
                        caller_frame.function_handle.function_index.is_some()
                            && caller_frame.function_handle.get_function().is_internal
                    });
            if let Some((include_keyword, include_path_value)) = &call_frame.include_label {
                // PHP leaves the path out when the error is in the
                // included file's own code.
                let argument_items = if trace_entry_items.is_empty() || *include_keyword == "eval" {
                    Vec::new()
                } else {
                    vec![TraceArgument::create_positional(include_path_value.clone())]
                };
                trace_entry_items.push(TraceEntry {
                    file_path: Some(call_frame.call_path.clone()),
                    line_number: call_frame.call_line,
                    function_name: include_keyword.to_string(),
                    class_name: None,
                    call_type: None,
                    argument_items,
                    this_object: None,
                });
                continue;
            }
            if call_frame.function_handle.function_index.is_none()
                || call_frame.function_handle.get_function().is_initializer
            {
                continue;
            }
            let function_name = match &call_frame.closure_label {
                Some(closure_label) => closure_label.to_string(),
                None => String::from_utf8_lossy(
                    &call_frame.function_handle.get_function().function_name,
                )
                .into_owned(),
            };
            let (class_name, call_type) = match &call_frame.scope_class {
                Some(scope_class) => (
                    Some(scope_class.get_name_text()),
                    Some(if call_frame.this_object.is_some() {
                        "->"
                    } else {
                        "::"
                    }),
                ),
                None => (None, None),
            };
            let resume_trace_entry = call_frame.resume_trace_entry.clone();
            trace_entry_items.push(TraceEntry {
                file_path: if resume_trace_entry.is_some() || is_called_internally {
                    None
                } else {
                    Some(call_frame.call_path.clone())
                },
                line_number: call_frame.call_line,
                function_name,
                class_name,
                call_type,
                argument_items: call_frame
                    .read_trace_argument_items()
                    .into_iter()
                    .map(|trace_argument| TraceArgument {
                        argument_value: if trace_argument.is_sensitive {
                            wrap_sensitive_value(trace_argument.argument_value)
                        } else {
                            trace_argument.argument_value
                        },
                        argument_name: trace_argument.argument_name,
                        parameter_slot: None,
                        is_sensitive: false,
                    })
                    .collect(),
                this_object: call_frame.this_object.clone(),
            });
            if let Some(resume_trace_entry) = resume_trace_entry {
                trace_entry_items.push(resume_trace_entry);
            }
        }
        trace_entry_items
    }

    /// The calls on the stack as php-fpm's slow log lists them
    /// (`fpm_php_trace_dump()`): innermost first, each with the file and
    /// line it was called from, an included file as `[INCLUDE_OR_EVAL]`,
    /// a call made by a built-in function at the line that called the
    /// built-in function; the top-level code isn't listed.
    pub(super) fn collect_slow_trace_frames(
        &self,
        top_frame: &CallFrame,
    ) -> Vec<crate::slow_trace::SlowTraceFrame> {
        let trace_entry_items = self.collect_trace_entries(None, top_frame);
        // The frames that make entries, for their addresses (an entry the
        // engine adds for a generator's resumption shares its frame's).
        let mut address_items = Vec::new();
        for call_frame in std::iter::once(top_frame).chain(
            self.frame_items
                .iter()
                .rev()
                .map(|boxed_frame| &**boxed_frame),
        ) {
            let frame_address = call_frame as *const CallFrame as usize;
            if call_frame.include_label.is_some() {
                address_items.push(frame_address);
                continue;
            }
            if call_frame.function_handle.function_index.is_none()
                || call_frame.function_handle.get_function().is_initializer
            {
                continue;
            }
            address_items.push(frame_address);
            if call_frame.resume_trace_entry.is_some() {
                address_items.push(frame_address);
            }
        }
        let mut slow_frame_items = Vec::with_capacity(trace_entry_items.len());
        for (entry_index, trace_entry) in trace_entry_items.iter().enumerate() {
            let location_entry = trace_entry_items[entry_index..]
                .iter()
                .find(|later_entry| later_entry.file_path.is_some());
            let function_name = if matches!(
                trace_entry.function_name.as_str(),
                "include" | "include_once" | "require" | "require_once" | "eval"
            ) && trace_entry.class_name.is_none()
            {
                "[INCLUDE_OR_EVAL]".to_string()
            } else {
                trace_entry.function_name.clone()
            };
            slow_frame_items.push(crate::slow_trace::SlowTraceFrame {
                frame_address: address_items.get(entry_index).copied().unwrap_or(0),
                function_name,
                file_path: location_entry
                    .and_then(|later_entry| later_entry.file_path.as_deref())
                    .unwrap_or("unknown")
                    .to_string(),
                line_number: location_entry.map_or(0, |later_entry| later_entry.line_number),
            });
        }
        slow_frame_items
    }

    /// `#0 /path/file.php(3): f(1)` lines, then `#n {main}`.
    pub(super) fn format_trace_entries(&self, trace_entry_items: &[TraceEntry]) -> String {
        let mut trace_text = String::new();
        for (entry_index, trace_entry) in trace_entry_items.iter().enumerate() {
            let location_text = match &trace_entry.file_path {
                Some(file_path) => format!("{file_path}({})", trace_entry.line_number),
                None => "[internal function]".to_string(),
            };
            trace_text.push_str(&format!(
                "#{entry_index} {location_text}: {}{}{}({})\n",
                trace_entry.class_name.as_deref().unwrap_or_default(),
                trace_entry.call_type.unwrap_or_default(),
                trace_entry.function_name,
                self.format_trace_argument_items(&trace_entry.argument_items)
            ));
        }
        trace_text.push_str(&format!("#{} {{main}}", trace_entry_items.len()));
        trace_text
    }

    /// The trace as `debug_backtrace()` returns it (php-src's
    /// `zend_fetch_debug_backtrace()`): an exception's trace, with the
    /// method call's `object` when `is_object_shown`, and no `args` when
    /// `is_args_hidden`.
    pub(super) fn convert_backtrace_entries(
        &self,
        trace_entry_items: &[TraceEntry],
        is_object_shown: bool,
        is_args_hidden: bool,
    ) -> PhpArray {
        let trace_array = self.convert_trace_entries(trace_entry_items);
        let mut backtrace_array = PhpArray::create_empty();
        for (trace_entry, (_, entry_value)) in trace_entry_items
            .iter()
            .zip(trace_array.iterate_entry_items())
        {
            let PhpValue::Array(entry_array) = entry_value else {
                continue;
            };
            let mut frame_array = PhpArray::create_empty();
            for (entry_key, entry_value) in entry_array.iterate_entry_items() {
                let key_text = match &entry_key {
                    ArrayKey::String(key_text) => key_text.get_byte_slice().to_vec(),
                    ArrayKey::Int(_) => Vec::new(),
                };
                if key_text == b"args" && is_args_hidden {
                    continue;
                }
                if key_text == b"type"
                    && is_object_shown
                    && let Some(this_object) = &trace_entry.this_object
                {
                    frame_array.set_value(
                        ArrayKey::String(PhpString::from("object")),
                        PhpValue::Object(this_object.clone()),
                    );
                }
                frame_array.set_value(entry_key, entry_value.clone());
            }
            let _ = backtrace_array.push_value(PhpValue::Array(frame_array));
        }
        backtrace_array
    }

    /// The trace as `getTrace()` returns it.
    fn convert_trace_entries(&self, trace_entry_items: &[TraceEntry]) -> PhpArray {
        let mut trace_array = PhpArray::create_empty();
        for trace_entry in trace_entry_items {
            let mut entry_array = PhpArray::create_empty();
            let mut set_entry = |entry_name: &str, entry_value: PhpValue| {
                entry_array.set_value(ArrayKey::String(PhpString::from(entry_name)), entry_value);
            };
            if let Some(file_path) = &trace_entry.file_path {
                set_entry("file", PhpValue::String(PhpString::from(&**file_path)));
                set_entry("line", PhpValue::Int(i64::from(trace_entry.line_number)));
            }
            let function_value =
                PhpValue::String(PhpString::from(trace_entry.function_name.as_str()));
            // An include's entry has its path (if any) before its name.
            let is_include = trace_entry.class_name.is_none()
                && matches!(
                    trace_entry.function_name.as_str(),
                    "include" | "include_once" | "require" | "require_once"
                );
            if is_include {
                if let Some(trace_argument) = trace_entry.argument_items.first() {
                    set_entry(
                        "args",
                        PhpValue::Array(PhpArray::create_list(vec![
                            trace_argument.argument_value.clone(),
                        ])),
                    );
                }
                set_entry("function", function_value);
                let _ = trace_array.push_value(PhpValue::Array(entry_array));
                continue;
            }
            set_entry("function", function_value);
            if let (Some(class_name), Some(call_type)) =
                (&trace_entry.class_name, trace_entry.call_type)
            {
                set_entry(
                    "class",
                    PhpValue::String(PhpString::from(class_name.as_str())),
                );
                set_entry("type", PhpValue::String(PhpString::from(call_type)));
            }
            let mut argument_array = PhpArray::create_empty();
            for trace_argument in &trace_entry.argument_items {
                match &trace_argument.argument_name {
                    Some(argument_name) => argument_array.set_value(
                        ArrayKey::String(PhpString::from(&argument_name[..])),
                        trace_argument.argument_value.clone(),
                    ),
                    None => {
                        let _ = argument_array.push_value(trace_argument.argument_value.clone());
                    }
                }
            }
            set_entry("args", PhpValue::Array(argument_array));
            let _ = trace_array.push_value(PhpValue::Array(entry_array));
        }
        trace_array
    }

    /// `getTraceAsString()`: the trace array back as text.
    fn format_trace_array(&self, trace_array: &PhpArray) -> String {
        let read_text = |entry_array: &PhpArray, entry_name: &str| {
            entry_array
                .get_value(&ArrayKey::String(PhpString::from(entry_name)))
                .map(|entry_value| match entry_value.resolve_reference() {
                    PhpValue::String(entry_text) => entry_text.convert_to_lossy_text(),
                    PhpValue::Int(entry_int) => entry_int.to_string(),
                    _ => String::new(),
                })
        };
        let trace_entry_items: Vec<TraceEntry> = trace_array
            .iterate_entry_items()
            .filter_map(|(_, entry_value)| match entry_value.resolve_reference() {
                PhpValue::Array(entry_array) => Some(entry_array),
                _ => None,
            })
            .map(|entry_array| TraceEntry {
                file_path: read_text(&entry_array, "file").map(Rc::from),
                line_number: read_text(&entry_array, "line")
                    .and_then(|line_text| line_text.parse().ok())
                    .unwrap_or(0),
                function_name: read_text(&entry_array, "function").unwrap_or_default(),
                class_name: read_text(&entry_array, "class"),
                call_type: read_text(&entry_array, "type")
                    .map(|type_text| if type_text == "->" { "->" } else { "::" }),
                argument_items: match entry_array
                    .get_value(&ArrayKey::String(PhpString::from("args")))
                    .map(PhpValue::resolve_reference)
                {
                    Some(PhpValue::Array(argument_array)) => argument_array
                        .iterate_entry_items()
                        .map(|(argument_key, argument_value)| TraceArgument {
                            argument_name: match argument_key {
                                ArrayKey::String(argument_name) => {
                                    Some(argument_name.get_byte_slice().to_vec())
                                }
                                ArrayKey::Int(_) => None,
                            },
                            argument_value: argument_value.resolve_reference(),
                            parameter_slot: None,
                            is_sensitive: false,
                        })
                        .collect(),
                    _ => Vec::new(),
                },
                this_object: None,
            })
            .collect();
        self.format_trace_entries(&trace_entry_items)
    }

    /// The default `__toString()` of an exception: each exception of the
    /// `previous` chain (the first one last thrown... the innermost
    /// first), with `Next` between them.
    pub(super) fn format_exception_text(&self, exception_object: &ObjectHandle) -> String {
        let mut exception_text = String::new();
        let mut current_exception = Some(exception_object.clone());
        let mut seen_id_items = Vec::new();
        while let Some(exception_object) = current_exception {
            if seen_id_items.contains(&exception_object.get_object_id()) {
                break;
            }
            seen_id_items.push(exception_object.get_object_id());
            let root_name = self.get_throwable_root(&exception_object);
            let mut message_text = read_text_property(&exception_object, "\0*\0message");
            // php-src's `Exception::__toString()`: a TypeError or
            // ArgumentCountError (not a subclass) about a call names both
            // places.
            if matches!(
                exception_object.get_display_class_name().as_str(),
                "TypeError" | "ArgumentCountError"
            ) && message_text.contains(", called in ")
            {
                message_text.push_str(" and defined");
            }
            let file_text = read_text_property(&exception_object, "\0*\0file");
            let line_text = read_text_property(&exception_object, "\0*\0line");
            let trace_text = match exception_object
                .read_property(&make_private_key(root_name, "trace"))
                .map(|trace_value| trace_value.resolve_reference())
            {
                Some(PhpValue::Array(trace_array)) => self.format_trace_array(&trace_array),
                _ => "#0 {main}".to_string(),
            };
            let class_text = exception_object.get_display_class_name();
            let head_text = if message_text.is_empty() {
                class_text
            } else {
                format!("{class_text}: {message_text}")
            };
            let entry_text =
                format!("{head_text} in {file_text}:{line_text}\nStack trace:\n{trace_text}");
            exception_text = if exception_text.is_empty() {
                entry_text
            } else {
                format!("{entry_text}\n\nNext {exception_text}")
            };
            current_exception = match exception_object
                .read_property(&make_private_key(root_name, "previous"))
                .map(|previous_value| previous_value.resolve_reference())
            {
                Some(PhpValue::Object(previous_object)) => Some(previous_object),
                _ => None,
            };
        }
        exception_text
    }

    /// How the script stops for an uncaught exception: PHP prints its
    /// `__toString()` (the object's own when its class overrides it).
    pub(super) fn make_uncaught_stop(&mut self, exception_object: &ObjectHandle) -> RunStop {
        // `set_exception_handler()`: the handler gets it instead, and the
        // script ends.
        if let Some(handler_value) = self.take_exception_handler() {
            let call_line = self.find_current_line();
            return match self.call_callable_value(
                None,
                &handler_value,
                vec![PhpValue::Object(exception_object.clone())],
                call_line,
            ) {
                Ok(_) => RunStop::Exited(0),
                Err(raised_error) => match (raised_error.stop_reason, raised_error.thrown_object) {
                    (Some(run_stop), _) => *run_stop,
                    (None, Some(thrown_object)) => self.make_uncaught_stop(&thrown_object),
                    (None, None) => RunStop::Exited(255),
                },
            };
        }
        // php-src's `zend_exception_error()`: an uncaught `ParseError` or
        // `CompileError` (the exact class) is shown as the error it stands
        // for, without "Uncaught" and the trace.
        let class_name = exception_object.get_class_name();
        let compile_level = if class_name.get_byte_slice() == b"ParseError" {
            Some(("Parse error", 4))
        } else if class_name.get_byte_slice() == b"CompileError" {
            Some(("Fatal error", super::engine_function::E_COMPILE_ERROR))
        } else {
            None
        };
        if let Some((level_label, error_type)) = compile_level {
            let file_path: Rc<str> =
                Rc::from(read_text_property(exception_object, "\0*\0file").as_str());
            let line_number = read_text_property(exception_object, "\0*\0line")
                .parse()
                .unwrap_or(0);
            let error_message = read_text_property(exception_object, "\0*\0message");
            self.show_compile_exception(
                level_label,
                error_type,
                error_message,
                file_path,
                line_number,
            );
            return RunStop::Exited(255);
        }
        let exception_class = self.get_object_class(exception_object);
        let mut body_text = None;
        if let Some(to_string_method) = exception_class.magic_method_set.to_string_method.clone()
            && matches!(to_string_method.method_body, MethodBody::Compiled(_))
        {
            let pending_call = self.make_method_call(
                &to_string_method,
                Some(exception_object.clone()),
                exception_class.clone(),
                Vec::new(),
            );
            if let Ok(PhpValue::String(custom_text)) = self.run_nested_call(None, pending_call, 0) {
                body_text = Some(custom_text.convert_to_lossy_text());
            }
        }
        let body_text = body_text.unwrap_or_else(|| self.format_exception_text(exception_object));
        RunStop::Thrown(format!(
            "\nFatal error: Uncaught {body_text}\n  thrown in {} on line {}\n",
            read_text_property(exception_object, "\0*\0file"),
            read_text_property(exception_object, "\0*\0line")
        ))
    }

    /// `Exception`'s and `Error`'s built-in methods.
    pub(super) fn call_throwable_builtin(
        &mut self,
        builtin_function: BuiltinFunction,
        pending_call: &PendingCall,
        trace_entry: TraceEntry,
    ) -> Result<PhpValue, RaisedError> {
        let this_object = pending_call
            .method_context
            .as_ref()
            .and_then(|method_context| method_context.this_object.clone())
            .expect("an exception method runs on an exception");
        let root_name = self.get_throwable_root(&this_object);
        let function_label =
            String::from_utf8_lossy(pending_call.display_name.get_byte_slice()).into_owned();
        let make_error = |class_name: &'static str, error_message: String| RaisedError {
            thrown_error: ThrownError::create_error(class_name, error_message),
            is_fatal_error: false,
            builtin_trace_entry: Some(Box::new(trace_entry.clone())),
            stop_reason: None,
            thrown_object: None,
        };
        let is_constructor = matches!(
            builtin_function,
            BuiltinFunction::ThrowableConstruct | BuiltinFunction::ErrorExceptionConstruct
        );
        if !is_constructor
            && (!pending_call.positional_items.is_empty() || !pending_call.named_items.is_empty())
        {
            return Err(make_error(
                "ArgumentCountError",
                format!(
                    "{function_label}() expects exactly 0 arguments, {} given",
                    pending_call.positional_items.len() + pending_call.named_items.len()
                ),
            ));
        }
        let read_property = |property_key: PhpString| {
            this_object
                .read_property(&property_key)
                .map(|property_value| property_value.resolve_reference())
                .unwrap_or_default()
        };
        Ok(match builtin_function {
            BuiltinFunction::ThrowableGetMessage => read_property(PhpString::from("\0*\0message")),
            BuiltinFunction::ThrowableGetCode => read_property(PhpString::from("\0*\0code")),
            BuiltinFunction::ThrowableGetFile => read_property(PhpString::from("\0*\0file")),
            BuiltinFunction::ThrowableGetLine => read_property(PhpString::from("\0*\0line")),
            BuiltinFunction::ErrorExceptionGetSeverity => {
                read_property(PhpString::from("\0*\0severity"))
            }
            BuiltinFunction::ThrowableGetPrevious => {
                read_property(make_private_key(root_name, "previous"))
            }
            BuiltinFunction::ThrowableGetTrace => {
                read_property(make_private_key(root_name, "trace"))
            }
            BuiltinFunction::ThrowableGetTraceAsString => {
                match read_property(make_private_key(root_name, "trace")) {
                    PhpValue::Array(trace_array) => {
                        PhpValue::from(self.format_trace_array(&trace_array).as_str())
                    }
                    _ => PhpValue::from("#0 {main}"),
                }
            }
            BuiltinFunction::ThrowableToString => {
                let exception_text = self.format_exception_text(&this_object);
                this_object.write_property(
                    make_private_key(root_name, "string"),
                    PhpValue::from(exception_text.as_str()),
                );
                PhpValue::from(exception_text.as_str())
            }
            BuiltinFunction::ThrowableClone | BuiltinFunction::ThrowableWakeup => PhpValue::Null,
            BuiltinFunction::ThrowableConstruct | BuiltinFunction::ErrorExceptionConstruct => {
                let parameter_name_items: &[&str] =
                    if builtin_function == BuiltinFunction::ThrowableConstruct {
                        &["message", "code", "previous"]
                    } else {
                        &[
                            "message", "code", "severity", "filename", "line", "previous",
                        ]
                    };
                let mut argument_items: Vec<Option<PhpValue>> =
                    vec![None; parameter_name_items.len()];
                if pending_call.positional_items.len() > parameter_name_items.len() {
                    return Err(make_error(
                        "ArgumentCountError",
                        format!(
                            "{function_label}() expects at most {} arguments, {} given",
                            parameter_name_items.len(),
                            pending_call.positional_items.len()
                        ),
                    ));
                }
                for (argument_position, argument_value) in
                    pending_call.positional_items.iter().enumerate()
                {
                    argument_items[argument_position] = Some(argument_value.resolve_reference());
                }
                for (argument_name, argument_value) in &pending_call.named_items {
                    let Some(argument_position) = parameter_name_items
                        .iter()
                        .position(|parameter_name| parameter_name.as_bytes() == &argument_name[..])
                    else {
                        return Err(make_error(
                            "Error",
                            format!(
                                "Unknown named parameter ${}",
                                String::from_utf8_lossy(argument_name)
                            ),
                        ));
                    };
                    argument_items[argument_position] = Some(argument_value.resolve_reference());
                }
                for (argument_position, argument_value) in argument_items.into_iter().enumerate() {
                    let Some(argument_value) = argument_value else {
                        continue;
                    };
                    let parameter_name = parameter_name_items[argument_position];
                    let make_type_error = |type_text: &str| {
                        make_error(
                            "TypeError",
                            format!(
                                "{function_label}(): Argument #{} (${parameter_name}) must be of type {type_text}, {} given",
                                argument_position + 1,
                                argument_value.get_type_name()
                            ),
                        )
                    };
                    let (property_key, stored_value) = match parameter_name {
                        "message" => (
                            PhpString::from("\0*\0message"),
                            match &argument_value {
                                PhpValue::String(_) => argument_value.clone(),
                                PhpValue::Int(_) | PhpValue::Float(_) | PhpValue::Bool(_) => {
                                    PhpValue::String(
                                        crate::value_operation::convert_operand_to_string(
                                            &argument_value,
                                            &self.vm_setting.runtime_setting,
                                            &mut self.diagnostic_items,
                                        )?,
                                    )
                                }
                                _ => return Err(make_type_error("string")),
                            },
                        ),
                        "code" | "severity" | "line" => (
                            PhpString::from(format!("\0*\0{parameter_name}").as_str()),
                            match &argument_value {
                                PhpValue::Int(_) => argument_value.clone(),
                                PhpValue::Bool(bool_value) => PhpValue::Int(i64::from(*bool_value)),
                                PhpValue::Float(float_value) if float_value.fract() == 0.0 => {
                                    PhpValue::Int(*float_value as i64)
                                }
                                PhpValue::Null if parameter_name == "line" => continue,
                                _ => {
                                    return Err(make_type_error(if parameter_name == "line" {
                                        "?int"
                                    } else {
                                        "int"
                                    }));
                                }
                            },
                        ),
                        "filename" => (
                            PhpString::from("\0*\0file"),
                            match &argument_value {
                                PhpValue::Null => continue,
                                PhpValue::String(_) => argument_value.clone(),
                                _ => return Err(make_type_error("?string")),
                            },
                        ),
                        _ => (
                            make_private_key(root_name, "previous"),
                            match &argument_value {
                                PhpValue::Null => PhpValue::Null,
                                PhpValue::Object(previous_object)
                                    if self.is_throwable_object(previous_object) =>
                                {
                                    argument_value.clone()
                                }
                                _ => return Err(make_type_error("?Throwable")),
                            },
                        ),
                    };
                    this_object.write_property(property_key, stored_value);
                }
                PhpValue::Null
            }
            other_function => unreachable!("not an exception method: {other_function:?}"),
        })
    }

    /// `Exception` or `Error`: which of the two an exception extends (its
    /// private properties are named after it).
    fn get_throwable_root(&self, exception_object: &ObjectHandle) -> &'static str {
        if self
            .get_object_class(exception_object)
            .ancestor_name_set
            .contains(&b"exception"[..])
        {
            "Exception"
        } else {
            "Error"
        }
    }

    /// The default property values of a class (computed when needed).
    fn find_default_table(&self, runtime_class: &RuntimeClass) -> PhpArray {
        let mut current_class = Some(runtime_class);
        while let Some(candidate_class) = current_class {
            if let Some(default_table) = candidate_class.default_table.borrow().as_ref() {
                return default_table.clone();
            }
            current_class = candidate_class.parent_class.as_deref();
        }
        PhpArray::create_empty()
    }
}

/// Stores a frame's pending action for one of its `try` regions.
fn set_pending_action(
    current_frame: &mut CallFrame,
    region_index: u32,
    pending_action: PendingAction,
) {
    let region_count = current_frame
        .function_handle
        .get_function()
        .try_region_items
        .len();
    if current_frame.pending_action_items.len() < region_count {
        current_frame
            .pending_action_items
            .resize_with(region_count, || None);
    }
    current_frame.pending_action_items[region_index as usize] = Some(pending_action);
}

/// The next `finally` block out from region `region_index` that a
/// `return` (or a jump to `target_index`) from `current_index` passes
/// through: one of a `try` around it whose `try` or `catch` part holds
/// `current_index` (and not the jump's target).
fn find_outer_finally(
    compiled_function: &CompiledFunction,
    region_index: u32,
    current_index: u32,
    target_index: Option<u32>,
) -> Option<u32> {
    compiled_function.try_region_items[..region_index as usize]
        .iter()
        .enumerate()
        .rev()
        .find(|(_, try_region)| {
            let holds_index = |instruction_index: u32| {
                try_region.try_start <= instruction_index
                    && instruction_index < try_region.catch_end
            };
            try_region.finally_start.is_some()
                && holds_index(current_index)
                && target_index.is_none_or(|target_index| !holds_index(target_index))
        })
        .map(|(outer_index, _)| outer_index as u32)
}

/// A `SensitiveParameterValue` holding a hidden argument, made when the
/// trace is taken (as php-src does).
pub(super) fn wrap_sensitive_value(argument_value: PhpValue) -> PhpValue {
    let value_object =
        ObjectHandle::create_object(PhpString::from("SensitiveParameterValue"), false);
    value_object.write_property(
        make_private_key("SensitiveParameterValue", "value"),
        argument_value,
    );
    PhpValue::Object(value_object)
}

/// The table key of `Exception`'s or `Error`'s private property.
fn make_private_key(root_name: &str, property_name: &str) -> PhpString {
    PhpString::from(format!("\0{root_name}\0{property_name}").as_str())
}

fn read_text_property(object_handle: &ObjectHandle, property_key: &str) -> String {
    match object_handle
        .read_property(&PhpString::from(property_key))
        .map(|property_value| property_value.resolve_reference())
    {
        Some(PhpValue::String(property_text)) => property_text.convert_to_lossy_text(),
        Some(PhpValue::Int(property_int)) => property_int.to_string(),
        _ => String::new(),
    }
}

/// What an exception leaving (or caught in) a frame drops there, as
/// php-src's `cleanup_unfinished_calls()` and `cleanup_live_vars()` do:
/// the calls whose arguments were being prepared, then the objects of
/// `new` expressions whose constructor didn't return, which are freed
/// without their destructor (`zend_object_store_ctor_failed()`).
fn abandon_unfinished_calls(current_frame: &mut CallFrame) {
    let abandoned_call_items = std::mem::take(&mut current_frame.pending_call_items);
    for abandoned_call in abandoned_call_items.into_iter().rev() {
        drop(abandoned_call);
    }
    let constructing_slot_items = std::mem::take(&mut current_frame.constructing_slot_items);
    for (temporary_slot, _) in constructing_slot_items.into_iter().rev() {
        let Some(slot_value) = current_frame
            .temporary_slot_items
            .get_mut(temporary_slot as usize)
        else {
            continue;
        };
        let failed_value = std::mem::take(slot_value);
        if let PhpValue::Object(failed_object) = &failed_value {
            failed_object.mark_destructed();
        }
        drop(failed_value);
    }
}
