//! Closures and calls through values.
//!
//! A `Closure` object carries a [`ClosureData`] payload: what it calls (a
//! compiled function, or the method or function a first-class callable
//! names), the object and class scope it is bound to, and the variables
//! it captured. Calling it, through `$closure(...)`, `__invoke` or
//! `call()`, makes a pending call from that data.
//!
//! `$callable(...)` also accepts PHP's other callables: a function name,
//! `'Class::method'`, `[$object, 'method']`, `['Class', 'method']` and an
//! object with `__invoke`.

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use nphp_compiler::bytecode::{CaptureInfo, CompiledFunction};
use nphp_runtime::php_object::ObjectPayload;
use nphp_runtime::{ArrayKey, ObjectHandle, PhpArray, PhpString, PhpValue, RuntimeDiagnostic};

use super::class_registry::RuntimeClass;
use super::object_operation::describe_value_type;
use super::{
    CallFrame, CallTarget, FunctionHandle, MethodContext, PendingCall, RaisedError, ScriptRunner,
    TraceArgument, TraceEntry, make_slot_reference,
};
use crate::builtin_registry::BuiltinFunction;
use crate::value_operation::ThrownError;

/// What a `Closure` object holds.
pub(super) struct ClosureData {
    pub(super) call_target: CallTarget,
    pub(super) bound_this: Option<ObjectHandle>,
    /// The class scope (`self`, private access); none for a closure
    /// written outside any class.
    pub(super) scope_class: Option<Rc<RuntimeClass>>,
    /// The class `static` means.
    pub(super) called_class: Option<Rc<RuntimeClass>>,
    /// The captured variables, by the closure's variable slot.
    pub(super) captured_items: RefCell<Vec<(u32, PhpValue)>>,
    /// Whose `static $x` variables the closure uses: its own.
    pub(super) static_scope_id: u32,
    pub(super) is_static: bool,
    /// `{closure:/path/file.php:3}`, or for a first-class callable the
    /// function's name (`strlen`, `A::m`).
    pub(super) function_label: Rc<str>,
    /// A first-class callable that goes to `__call`: the method name.
    pub(super) magic_name: Option<PhpString>,
    /// Made by `f(...)` or `Closure::fromCallable()`, not written as a
    /// closure.
    pub(super) is_from_callable: bool,
    /// Where it was written (`var_dump` shows them).
    pub(super) unit_path: Rc<str>,
}

impl ObjectPayload for ClosureData {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        self.captured_items
            .take()
            .into_iter()
            .map(|(_, captured_value)| captured_value)
            .collect()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    /// The bound object and the captured variables (php-src's
    /// `zend_closure_get_gc`).
    fn visit_held_values(
        &self,
        value_visitor: &mut dyn FnMut(nphp_runtime::php_object::HeldValue<'_>),
    ) -> bool {
        let Ok(captured_items) = self.captured_items.try_borrow() else {
            return false;
        };
        if let Some(bound_this) = &self.bound_this {
            value_visitor(nphp_runtime::php_object::HeldValue::Object(bound_this));
        }
        for (_, captured_value) in captured_items.iter() {
            value_visitor(nphp_runtime::php_object::HeldValue::Value(captured_value));
        }
        true
    }
}

impl ClosureData {
    /// A copy bound to another object and scope (`bindTo()`).
    fn rebind(
        &self,
        bound_this: Option<ObjectHandle>,
        scope_class: Option<Rc<RuntimeClass>>,
        called_class: Option<Rc<RuntimeClass>>,
        static_scope_id: u32,
    ) -> Self {
        Self {
            call_target: self.call_target.clone(),
            bound_this,
            scope_class,
            called_class,
            captured_items: RefCell::new(self.captured_items.borrow().clone()),
            static_scope_id,
            is_static: self.is_static,
            function_label: self.function_label.clone(),
            magic_name: self.magic_name.clone(),
            is_from_callable: self.is_from_callable,
            unit_path: self.unit_path.clone(),
        }
    }

    fn get_compiled_function(&self) -> Option<&CompiledFunction> {
        match &self.call_target {
            CallTarget::User(function_handle) => Some(function_handle.get_function()),
            _ => None,
        }
    }
}

/// The closure data of a `Closure` object.
pub(super) fn read_closure_data(object_handle: &ObjectHandle) -> Option<Rc<dyn ObjectPayload>> {
    let native_payload = object_handle.get_native_payload()?;
    native_payload
        .as_any()
        .is::<ClosureData>()
        .then_some(native_payload)
}

pub(super) fn downcast_closure(native_payload: &Rc<dyn ObjectPayload>) -> &ClosureData {
    native_payload
        .as_any()
        .downcast_ref::<ClosureData>()
        .expect("checked by read_closure_data")
}

impl ScriptRunner<'_> {
    /// `function () use (...) {}` or `fn () => ...`.
    pub(super) fn make_closure(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        function_index: u32,
        capture_item_slice: &[CaptureInfo],
        is_static: bool,
        is_arrow: bool,
    ) -> PhpValue {
        let function_handle = FunctionHandle {
            compiled_script: current_frame.function_handle.compiled_script.clone(),
            function_index: Some(function_index),
            unit_path: current_frame.function_handle.unit_path.clone(),
        };
        let closure_function = function_handle.get_function();
        let scope_text = match &closure_function.closure_scope_label {
            Some(scope_label) => String::from_utf8_lossy(scope_label).into_owned(),
            None => match &current_frame.closure_label {
                Some(enclosing_label) => enclosing_label.to_string(),
                None => current_frame.function_handle.unit_path.to_string(),
            },
        };
        let function_label: Rc<str> = Rc::from(format!(
            "{{closure:{scope_text}:{}}}",
            closure_function.declared_line
        ));
        let mut captured_items = Vec::new();
        for capture_info in capture_item_slice {
            if capture_info.is_by_reference {
                captured_items.push((
                    capture_info.target_slot,
                    PhpValue::Reference(make_slot_reference(
                        current_frame,
                        capture_info.source_slot,
                    )),
                ));
                continue;
            }
            match current_frame.get_slot(capture_info.source_slot) {
                Some(captured_value) => captured_items
                    .push((capture_info.target_slot, captured_value.resolve_reference())),
                // An arrow function just leaves it undefined.
                None if is_arrow => {}
                None => {
                    self.diagnostic_items
                        .push(RuntimeDiagnostic::create_warning(format!(
                            "Undefined variable ${}",
                            String::from_utf8_lossy(
                                &compiled_function.variable_name_items
                                    [capture_info.source_slot as usize]
                            )
                        )));
                    captured_items.push((capture_info.target_slot, PhpValue::Null));
                }
            }
        }
        let closure_data = ClosureData {
            call_target: CallTarget::User(function_handle),
            bound_this: if is_static {
                None
            } else {
                current_frame.this_object.clone()
            },
            scope_class: current_frame.scope_class.clone(),
            called_class: current_frame.static_class.clone(),
            captured_items: RefCell::new(captured_items),
            static_scope_id: self.allocate_closure_scope(),
            is_static,
            function_label,
            magic_name: None,
            is_from_callable: false,
            unit_path: current_frame.function_handle.unit_path.clone(),
        };
        PhpValue::Object(self.create_closure_object(closure_data))
    }

    /// `f(...)`: a closure for the call that was being prepared.
    pub(super) fn make_callable_closure(&mut self, pending_call: PendingCall) -> PhpValue {
        let function_label: Rc<str> = Rc::from(super::get_call_label(&pending_call).as_str());
        let (bound_this, scope_class, called_class, static_scope_id) =
            match pending_call.method_context {
                Some(method_context) => (
                    method_context.this_object,
                    Some(method_context.scope_class),
                    Some(method_context.static_class),
                    method_context.static_scope_id,
                ),
                None => (None, None, None, u32::MAX),
            };
        // Only a static method gives a static closure.
        let is_static = bound_this.is_none() && scope_class.is_some();
        let closure_data = ClosureData {
            call_target: pending_call.call_target,
            is_static,
            bound_this,
            scope_class,
            called_class,
            captured_items: RefCell::new(pending_call.captured_items),
            static_scope_id,
            function_label: pending_call.function_label.unwrap_or(function_label),
            magic_name: pending_call.magic_name,
            is_from_callable: true,
            unit_path: self.active_unit_path.clone(),
        };
        PhpValue::Object(self.create_closure_object(closure_data))
    }

    /// The pending call for `$callable(...)`.
    /// Autoloads the class a callable names (`'A::m'`, `['A', 'm']`), as
    /// php-src's `zend_is_callable_ex()` does, so
    /// [`Self::resolve_callable`] finds it.
    pub(super) fn autoload_callable_class(
        &mut self,
        running_frame: Option<&mut CallFrame>,
        callable_value: &PhpValue,
    ) -> Result<(), RaisedError> {
        let class_name = match callable_value.resolve_reference() {
            PhpValue::String(callable_name) => {
                let name_bytes = callable_name.get_byte_slice();
                match name_bytes
                    .windows(2)
                    .position(|name_pair| name_pair == b"::")
                {
                    Some(split_index) => name_bytes[..split_index].to_vec(),
                    None => return Ok(()),
                }
            }
            PhpValue::Array(callable_array) if callable_array.get_length() == 2 => {
                match callable_array
                    .get_value(&ArrayKey::Int(0))
                    .map(PhpValue::resolve_reference)
                {
                    Some(PhpValue::String(class_name)) => class_name.get_byte_slice().to_vec(),
                    _ => return Ok(()),
                }
            }
            _ => return Ok(()),
        };
        if self.find_class(&class_name).is_none() {
            self.find_or_autoload_class(running_frame, &class_name)?;
        }
        Ok(())
    }

    pub(super) fn resolve_callable(
        &mut self,
        current_frame: &CallFrame,
        callee_value: &PhpValue,
    ) -> Result<PendingCall, RaisedError> {
        let make_error = |error_message: String| -> RaisedError {
            ThrownError::create_error("Error", error_message).into()
        };
        match callee_value.resolve_reference() {
            PhpValue::Object(object_handle) => {
                if let Some(closure_payload) = read_closure_data(&object_handle) {
                    return Ok(self.make_closure_call(downcast_closure(&closure_payload)));
                }
                let object_class = self.get_object_class(&object_handle);
                match object_class.method_map.get(&b"__invoke"[..]).cloned() {
                    Some(invoke_method) => Ok(self.make_method_call(
                        &invoke_method,
                        Some(object_handle),
                        object_class,
                        Vec::new(),
                    )),
                    None => Err(make_error(format!(
                        "Object of type {} is not callable",
                        object_class.get_name_text()
                    ))),
                }
            }
            PhpValue::String(callable_name) => {
                let name_bytes = callable_name.get_byte_slice();
                if let Some(split_index) = name_bytes
                    .windows(2)
                    .position(|name_pair| name_pair == b"::")
                {
                    let class_name = &name_bytes[..split_index];
                    let method_name = PhpString::from(&name_bytes[split_index + 2..]);
                    let runtime_class = self.find_class(class_name).ok_or_else(|| {
                        make_error(format!(
                            "Class \"{}\" not found",
                            String::from_utf8_lossy(class_name)
                        ))
                    })?;
                    return self.find_static_method_call(
                        current_frame,
                        runtime_class,
                        &method_name,
                        false,
                    );
                }
                let function_name = name_bytes.strip_prefix(b"\\").unwrap_or(name_bytes);
                let Some(call_target) = self.find_call_target(function_name) else {
                    return Err(make_error(format!(
                        "Call to undefined function {}()",
                        String::from_utf8_lossy(function_name)
                    )));
                };
                Ok(PendingCall {
                    call_target,
                    display_name: function_name.to_vec(),
                    positional_items: Vec::new(),
                    named_items: Vec::new(),
                    method_context: None,
                    magic_name: None,
                    captured_items: Vec::new(),
                    function_label: None,
                })
            }
            PhpValue::Array(callable_array) => {
                if callable_array.get_length() != 2 {
                    return Err(make_error(
                        "Array callback must have exactly two elements".to_string(),
                    ));
                }
                let (Some(target_value), Some(method_value)) = (
                    callable_array.get_value(&ArrayKey::Int(0)).cloned(),
                    callable_array.get_value(&ArrayKey::Int(1)).cloned(),
                ) else {
                    return Err(make_error(
                        "Array callback has to contain indices 0 and 1".to_string(),
                    ));
                };
                let PhpValue::String(method_name) = method_value.resolve_reference() else {
                    return Err(make_error("Method name must be a string".to_string()));
                };
                match target_value.resolve_reference() {
                    PhpValue::Object(object_handle) => {
                        self.find_instance_method_call(current_frame, object_handle, &method_name)
                    }
                    PhpValue::String(class_name) => {
                        let runtime_class = self
                            .find_class(class_name.get_byte_slice())
                            .ok_or_else(|| {
                                make_error(format!(
                                    "Class \"{}\" not found",
                                    class_name.convert_to_lossy_text()
                                ))
                            })?;
                        self.find_static_method_call(
                            current_frame,
                            runtime_class,
                            &method_name,
                            false,
                        )
                    }
                    _ => Err(make_error(
                        "First array member is not a valid class name or object".to_string(),
                    )),
                }
            }
            other_value => Err(make_error(format!(
                "Value of type {} is not callable",
                describe_value_type(&other_value)
            ))),
        }
    }

    /// The pending call of a closure.
    pub(super) fn make_closure_call(&self, closure_data: &ClosureData) -> PendingCall {
        let method_context = match (&closure_data.bound_this, &closure_data.scope_class) {
            (None, None) => None,
            (bound_this, scope_class) => {
                let scope_class = scope_class.clone().unwrap_or_else(|| {
                    self.find_class(b"Closure")
                        .expect("Closure is a built-in class")
                });
                Some(MethodContext {
                    this_object: bound_this.clone(),
                    static_class: closure_data
                        .called_class
                        .clone()
                        .unwrap_or_else(|| scope_class.clone()),
                    scope_class,
                    static_scope_id: closure_data.static_scope_id,
                    hook_property_name: None,
                })
            }
        };
        PendingCall {
            call_target: closure_data.call_target.clone(),
            display_name: closure_data.function_label.as_bytes().to_vec(),
            positional_items: Vec::new(),
            named_items: Vec::new(),
            method_context,
            magic_name: closure_data.magic_name.clone(),
            captured_items: closure_data.captured_items.borrow().clone(),
            function_label: (!closure_data.is_from_callable)
                .then(|| closure_data.function_label.clone()),
        }
    }

    /// `Closure::bind()`, `bindTo()` and `call()`'s binding: a copy of the
    /// closure with another `$this` and scope, or null (with PHP's
    /// warning) when that isn't allowed.
    pub(super) fn bind_closure(
        &mut self,
        running_frame: Option<&mut CallFrame>,
        closure_object: &ObjectHandle,
        new_this: Option<ObjectHandle>,
        scope_value: Option<&PhpValue>,
    ) -> Result<PhpValue, RaisedError> {
        let Some(closure_payload) = read_closure_data(closure_object) else {
            return Ok(PhpValue::Null);
        };
        let closure_data = downcast_closure(&closure_payload);
        if closure_data.is_static && new_this.is_some() {
            self.diagnostic_items
                .push(RuntimeDiagnostic::create_warning(
                    "Cannot bind an instance to a static closure, this will be an error in PHP 9",
                ));
            return Ok(PhpValue::Null);
        }
        let uses_this = closure_data
            .get_compiled_function()
            .is_some_and(|compiled_function| compiled_function.uses_this);
        if new_this.is_none() && closure_data.bound_this.is_some() && uses_this {
            self.diagnostic_items
                .push(RuntimeDiagnostic::create_warning(
                    "Cannot unbind $this of closure using $this, this will be an error in PHP 9",
                ));
            return Ok(PhpValue::Null);
        }
        if closure_data.is_from_callable
            && let (Some(new_this), Some(method_scope)) = (&new_this, &closure_data.scope_class)
            && !self.get_object_class(new_this).is_subclass_of(method_scope)
        {
            self.diagnostic_items
                .push(RuntimeDiagnostic::create_warning(format!(
                    "Cannot bind method {}() to object of class {}, this will be an error in PHP 9",
                    closure_data.function_label,
                    self.get_object_class(new_this).get_name_text()
                )));
            return Ok(PhpValue::Null);
        }
        let scope_class = match scope_value.map(PhpValue::resolve_reference) {
            None => closure_data.scope_class.clone(),
            Some(PhpValue::Object(scope_object)) => Some(self.get_object_class(&scope_object)),
            Some(PhpValue::String(scope_name)) if scope_name.get_byte_slice() == b"static" => {
                closure_data.scope_class.clone()
            }
            // A class name is autoloaded, as php-src's `zend_lookup_class()`
            // does.
            Some(PhpValue::String(scope_name)) => {
                match self.find_or_autoload_class(running_frame, scope_name.get_byte_slice())? {
                    Some(scope_class) => Some(scope_class),
                    None => {
                        self.diagnostic_items
                            .push(RuntimeDiagnostic::create_warning(format!(
                                "Class \"{}\" not found",
                                scope_name.convert_to_lossy_text()
                            )));
                        return Ok(PhpValue::Null);
                    }
                }
            }
            Some(PhpValue::Null) => None,
            Some(_) => closure_data.scope_class.clone(),
        };
        if let Some(scope_class) = &scope_class
            && scope_class.declared_line == 0
            && scope_class.lower_name != b"closure"
            && closure_data
                .scope_class
                .as_ref()
                .is_none_or(|old_scope| old_scope.class_id != scope_class.class_id)
        {
            self.diagnostic_items
                .push(RuntimeDiagnostic::create_warning(format!(
                    "Cannot bind closure to scope of internal class {}, this will be an error in PHP 9",
                    scope_class.get_name_text()
                )));
            return Ok(PhpValue::Null);
        }
        let called_class = match &new_this {
            Some(new_this) => Some(self.get_object_class(new_this)),
            None => scope_class.clone(),
        };
        let static_scope_id = self.allocate_closure_scope();
        let bound_data = closure_data.rebind(new_this, scope_class, called_class, static_scope_id);
        Ok(PhpValue::Object(self.create_closure_object(bound_data)))
    }

    /// `var_dump()`'s view of a closure: its name, file, line, captured
    /// variables, `$this` and parameters.
    pub(super) fn describe_closure(&self, object_handle: &ObjectHandle) -> Option<PhpArray> {
        let closure_payload = read_closure_data(object_handle)?;
        let closure_data = downcast_closure(&closure_payload);
        let mut debug_array = PhpArray::create_empty();
        let mut set_entry = |entry_name: &str, entry_value: PhpValue| {
            debug_array.set_value(ArrayKey::String(PhpString::from(entry_name)), entry_value);
        };
        let compiled_function = closure_data.get_compiled_function();
        if closure_data.is_from_callable {
            set_entry(
                "function",
                PhpValue::String(PhpString::from(&*closure_data.function_label)),
            );
        } else {
            set_entry(
                "name",
                PhpValue::String(PhpString::from(&*closure_data.function_label)),
            );
            set_entry(
                "file",
                PhpValue::String(PhpString::from(&*closure_data.unit_path)),
            );
            set_entry(
                "line",
                PhpValue::Int(i64::from(
                    compiled_function
                        .map_or(0, |compiled_function| compiled_function.declared_line),
                )),
            );
            let captured_items = closure_data.captured_items.borrow();
            if !captured_items.is_empty()
                && let Some(compiled_function) = compiled_function
            {
                let mut static_array = PhpArray::create_empty();
                for (target_slot, captured_value) in captured_items.iter() {
                    static_array.set_value(
                        ArrayKey::String(PhpString::from(
                            &compiled_function.variable_name_items[*target_slot as usize][..],
                        )),
                        captured_value.clone(),
                    );
                }
                set_entry("static", PhpValue::Array(static_array));
            }
        }
        if let Some(bound_this) = &closure_data.bound_this {
            set_entry("this", PhpValue::Object(bound_this.clone()));
        }
        if let Some(compiled_function) = compiled_function
            && !compiled_function.parameter_items.is_empty()
        {
            let mut parameter_array = PhpArray::create_empty();
            for parameter_info in &compiled_function.parameter_items {
                let parameter_label = format!(
                    "{}${}",
                    if parameter_info.is_by_reference {
                        "&"
                    } else {
                        ""
                    },
                    String::from_utf8_lossy(&parameter_info.parameter_name)
                );
                parameter_array.set_value(
                    ArrayKey::String(PhpString::from(parameter_label.as_str())),
                    PhpValue::String(PhpString::from(if parameter_info.is_optional {
                        "<optional>"
                    } else {
                        "<required>"
                    })),
                );
            }
            set_entry("parameter", PhpValue::Array(parameter_array));
        }
        Some(debug_array)
    }

    /// The closure bound to a pending `call()` or `__invoke()` on a
    /// `Closure`, as the call it stands for.
    pub(super) fn redirect_closure_call(
        &mut self,
        pending_call: PendingCall,
    ) -> Result<PendingCall, RaisedError> {
        let CallTarget::Builtin(builtin_function) = pending_call.call_target else {
            return Ok(pending_call);
        };
        let closure_object = pending_call
            .method_context
            .as_ref()
            .and_then(|method_context| method_context.this_object.clone())
            .expect("call() and __invoke() run on a closure");
        let mut positional_items = pending_call.positional_items;
        let closure_value = match builtin_function {
            BuiltinFunction::ClosureCall => {
                if positional_items.is_empty() {
                    return Err(ThrownError::create_error(
                        "ArgumentCountError",
                        "Closure::call() expects at least 1 argument, 0 given",
                    )
                    .into());
                }
                let new_this_value = positional_items.remove(0).resolve_reference();
                let PhpValue::Object(new_this) = new_this_value else {
                    return Err(ThrownError::create_error(
                        "TypeError",
                        format!(
                            "Closure::call(): Argument #1 ($newThis) must be of type object, {} given",
                            new_this_value.get_type_name()
                        ),
                    )
                    .into());
                };
                let scope_value = PhpValue::Object(new_this.clone());
                self.bind_closure(None, &closure_object, Some(new_this), Some(&scope_value))?
            }
            _ => PhpValue::Object(closure_object),
        };
        let PhpValue::Object(bound_object) = closure_value else {
            // The binding failed (with a warning): the call gives null.
            return Ok(PendingCall {
                call_target: CallTarget::Discard,
                display_name: Vec::new(),
                positional_items: Vec::new(),
                named_items: Vec::new(),
                method_context: None,
                magic_name: None,
                captured_items: Vec::new(),
                function_label: None,
            });
        };
        let closure_payload = read_closure_data(&bound_object).expect("a closure");
        let mut redirected_call = self.make_closure_call(downcast_closure(&closure_payload));
        redirected_call.positional_items = positional_items;
        redirected_call.named_items = pending_call.named_items;
        Ok(redirected_call)
    }

    /// `clone $closure`: a closure with the same bindings and captured
    /// variables. `None` when the object isn't a closure.
    pub(super) fn clone_closure(&mut self, object_handle: &ObjectHandle) -> Option<ObjectHandle> {
        let closure_payload = read_closure_data(object_handle)?;
        let closure_data = downcast_closure(&closure_payload);
        let static_scope_id = self.allocate_closure_scope();
        let copied_data = closure_data.rebind(
            closure_data.bound_this.clone(),
            closure_data.scope_class.clone(),
            closure_data.called_class.clone(),
            static_scope_id,
        );
        Some(self.create_closure_object(copied_data))
    }

    /// The error of `Closure::fromCallable()` with a value that isn't
    /// callable: "Failed to create closure from callable: ...".
    pub(super) fn make_from_callable_error(
        &self,
        raised_error: RaisedError,
        callable_value: &PhpValue,
        line_number: u32,
    ) -> RaisedError {
        if raised_error.stop_reason.is_some() {
            return raised_error;
        }
        let error_message = raised_error.thrown_error.error_message;
        let reason_text = if let Some(function_rest) =
            error_message.strip_prefix("Call to undefined function ")
        {
            format!(
                "function \"{}\" not found or invalid function name",
                function_rest.trim_end_matches("()")
            )
        } else if let Some(method_rest) = error_message.strip_prefix("Call to undefined method ") {
            let method_rest = method_rest.trim_end_matches("()");
            match method_rest.split_once("::") {
                Some((class_text, method_text)) => {
                    format!("class {class_text} does not have a method \"{method_text}\"")
                }
                None => method_rest.to_string(),
            }
        } else {
            let mut message_chars = error_message.chars();
            match message_chars.next() {
                Some(first_char) => first_char.to_lowercase().chain(message_chars).collect(),
                None => String::new(),
            }
        };
        RaisedError {
            thrown_error: ThrownError::create_error(
                "TypeError",
                format!("Failed to create closure from callable: {reason_text}"),
            ),
            is_fatal_error: false,
            builtin_trace_entry: Some(Box::new(TraceEntry::create_builtin(
                self.active_unit_path.clone(),
                line_number,
                "Closure::fromCallable",
                vec![TraceArgument::create_positional(callable_value.clone())],
            ))),
            stop_reason: None,
            thrown_object: None,
        }
    }

    /// A `Closure` object holding `closure_data`.
    pub(super) fn create_closure_object(&mut self, closure_data: ClosureData) -> ObjectHandle {
        let closure_object = ObjectHandle::create_object(PhpString::from("Closure"), false);
        closure_object.set_native_payload(Rc::new(closure_data));
        closure_object
    }

    /// A fresh set of `static $x` variables for a new closure.
    fn allocate_closure_scope(&mut self) -> u32 {
        self.closure_count += 1;
        0x8000_0000 | self.closure_count
    }
}
