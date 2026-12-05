//! The engine's own functions for dynamic code (php-src's
//! `zend_builtin_functions.c` and SPL's autoloading): `compact()`,
//! `extract()`, `func_get_args()`, `call_user_func()`, `class_exists()`,
//! `define()`, `spl_autoload_register()`, ...
//!
//! When code uses a class that isn't declared, the autoloaders registered
//! with `spl_autoload_register()` run, in order, until one declares it.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use nphp_compiler::bytecode::{ClassFlavor, MemberVisibility};
use nphp_runtime::{ArrayKey, PhpArray, PhpString, PhpValue, RuntimeDiagnostic};

use super::class_registry::RuntimeClass;
use super::exception_operation::TraceEntry;
use super::{
    CallFrame, PendingCall, RaisedError, RegisteredAutoloader, ScriptRunner, TraceArgument,
    make_index_reference,
};
use crate::builtin_registry::BuiltinFunction;
use crate::value_operation::ThrownError;

/// The parameters of a built-in function, for reading its arguments.
struct ArgumentSpec {
    name_items: &'static [&'static str],
    minimum_count: usize,
    /// Extra arguments go into the last parameter's list.
    is_variadic: bool,
}

impl ScriptRunner<'_> {
    /// The class with this name, declared by an autoloader if needed.
    pub(super) fn find_or_autoload_class(
        &mut self,
        mut running_frame: Option<&mut CallFrame>,
        class_name: &[u8],
    ) -> Result<Option<Rc<RuntimeClass>>, RaisedError> {
        if let Some(runtime_class) = self.find_class(class_name) {
            return Ok(Some(runtime_class));
        }
        let class_name = class_name.strip_prefix(b"\\").unwrap_or(class_name);
        let lower_name = class_name.to_ascii_lowercase();
        if self.autoloader_items.is_empty()
            || self.autoloading_name_set.contains(&lower_name)
            || !is_valid_class_name(class_name)
        {
            return Ok(None);
        }
        self.autoloading_name_set.insert(lower_name.clone());
        let autoloader_items = self.autoloader_items.clone();
        let call_line = self.find_current_line();
        let mut load_result = Ok(None);
        for registered_autoloader in autoloader_items {
            if let Err(raised_error) = self.call_callable_in_scope(
                running_frame.as_deref_mut(),
                &registered_autoloader.callable_value,
                vec![PhpValue::String(PhpString::from(class_name))],
                call_line,
                Some(registered_autoloader.scope_class),
            ) {
                load_result = Err(raised_error);
                break;
            }
            if let Some(runtime_class) = self.find_class(class_name) {
                load_result = Ok(Some(runtime_class));
                break;
            }
        }
        self.autoloading_name_set.remove(&lower_name);
        load_result
    }

    /// The dynamic-code built-ins.
    pub(super) fn call_introspection_function(
        &mut self,
        builtin_function: BuiltinFunction,
        pending_call: &PendingCall,
        mut caller_frame: Option<&mut CallFrame>,
        call_line: u32,
    ) -> Result<PhpValue, RaisedError> {
        // A call written `call_user_func()` in a namespace is resolved
        // when it runs: its name as written has the namespace, and PHP
        // runs it as a function, with a frame of its own.
        let is_namespace_fallback = pending_call.display_name.get_byte_slice().contains(&b'\\');
        let short_name = match pending_call
            .display_name
            .get_byte_slice()
            .iter()
            .rposition(|name_byte| *name_byte == b'\\')
        {
            Some(separator_index) => {
                &pending_call.display_name.get_byte_slice()[separator_index + 1..]
            }
            None => pending_call.display_name.get_byte_slice(),
        };
        let function_name = String::from_utf8_lossy(short_name).into_owned();
        // The function's stack trace entry, made only when it is needed
        // (an error, a nested call that shows it, the collector).
        let trace_path = self.active_unit_path.clone();
        let make_trace_entry = || {
            TraceEntry::create_builtin(
                trace_path.clone(),
                call_line,
                &function_name,
                pending_call
                    .positional_items
                    .iter()
                    .map(|argument_value| TraceArgument::create_positional(argument_value.clone()))
                    .collect(),
            )
        };
        // PHP compiles `call_user_func()` and `call_user_func_array()` to an
        // instruction of their own: their errors have no line for them in
        // the stack trace.
        let is_inline_call = matches!(
            builtin_function,
            BuiltinFunction::CallUserFunc | BuiltinFunction::CallUserFuncArray
        ) && !is_namespace_fallback;
        let make_error = |class_name: &'static str, error_message: String| RaisedError {
            thrown_error: ThrownError::create_error(class_name, error_message),
            is_fatal_error: false,
            builtin_trace_entry: (!is_inline_call).then(|| Box::new(make_trace_entry())),
            stop_reason: None,
            thrown_object: None,
        };
        let argument_spec = get_argument_spec(builtin_function);
        let (argument_items, extra_items) =
            read_call_arguments(&function_name, pending_call, &argument_spec, &make_error)?;
        let read_text = |argument_value: &Option<PhpValue>| -> String {
            match argument_value {
                Some(PhpValue::String(text_value)) => text_value.convert_to_lossy_text(),
                Some(PhpValue::Int(int_value)) => int_value.to_string(),
                _ => String::new(),
            }
        };
        let read_flag =
            |argument_value: &Option<PhpValue>, default_value: bool| match argument_value {
                Some(argument_value) => {
                    nphp_runtime::value_conversion::convert_to_bool(argument_value, &mut Vec::new())
                }
                None => default_value,
            };
        let scope_class = caller_frame
            .as_deref()
            .and_then(|caller_frame| caller_frame.scope_class.clone());
        Ok(match builtin_function {
            BuiltinFunction::Compact => {
                let Some(caller_frame) = caller_frame else {
                    return Ok(PhpValue::Array(PhpArray::create_empty()));
                };
                let mut name_items = Vec::new();
                for argument_value in argument_items.iter().flatten().chain(extra_items.iter()) {
                    collect_compact_names(argument_value, &mut name_items);
                }
                let mut result_array = PhpArray::create_empty();
                for variable_name in name_items {
                    let slot_index = caller_frame
                        .get_slot_name_items()
                        .iter()
                        .position(|slot_name| **slot_name == *variable_name.get_byte_slice());
                    match slot_index
                        .and_then(|slot_index| caller_frame.variable_slot_items[slot_index].clone())
                    {
                        Some(variable_value) => result_array.set_value(
                            ArrayKey::String(variable_name),
                            variable_value.resolve_reference(),
                        ),
                        None if variable_name.get_byte_slice() == b"this"
                            && caller_frame.this_object.is_some() =>
                        {
                            result_array.set_value(
                                ArrayKey::String(variable_name),
                                PhpValue::Object(
                                    caller_frame.this_object.clone().expect("checked"),
                                ),
                            );
                        }
                        None => self
                            .diagnostic_items
                            .push(RuntimeDiagnostic::create_warning(format!(
                                "{function_name}(): Undefined variable ${}",
                                variable_name.convert_to_lossy_text()
                            ))),
                    }
                }
                PhpValue::Array(result_array)
            }
            BuiltinFunction::Extract => {
                let Some(PhpValue::Array(source_array)) = &argument_items[0] else {
                    return Err(make_error(
                        "TypeError",
                        format!(
                            "{function_name}(): Argument #1 ($array) must be of type array, {} given",
                            super::object_operation::describe_value_type(
                                &argument_items[0].clone().unwrap_or_default()
                            )
                        ),
                    ));
                };
                let extract_flags = match &argument_items[1] {
                    Some(PhpValue::Int(flag_value)) => *flag_value,
                    _ => 0,
                };
                let prefix_text = read_text(&argument_items[2]);
                let Some(caller_frame) = caller_frame else {
                    return Ok(PhpValue::Int(0));
                };
                let is_reference = extract_flags & 256 != 0;
                let extract_mode = extract_flags & 255;
                let mut extracted_count = 0;
                for (array_key, element_value) in source_array.iterate_entry_items() {
                    let key_text = match &array_key {
                        ArrayKey::String(key_text) => key_text.convert_to_lossy_text(),
                        ArrayKey::Int(int_key) if matches!(extract_mode, 2 | 3) => {
                            int_key.to_string()
                        }
                        ArrayKey::Int(_) => continue,
                    };
                    let exists = caller_frame
                        .get_slot_name_items()
                        .iter()
                        .position(|slot_name| **slot_name == *key_text.as_bytes())
                        .is_some_and(|slot_index| {
                            caller_frame.variable_slot_items[slot_index].is_some()
                        });
                    // EXTR_OVERWRITE, EXTR_SKIP, EXTR_PREFIX_SAME,
                    // EXTR_PREFIX_ALL, EXTR_PREFIX_INVALID, EXTR_IF_EXISTS,
                    // EXTR_PREFIX_IF_EXISTS.
                    let variable_name = match extract_mode {
                        1 if exists => continue,
                        2 if exists => format!("{prefix_text}_{key_text}"),
                        3 => format!("{prefix_text}_{key_text}"),
                        4 if !is_valid_variable_name(&key_text) => {
                            format!("{prefix_text}_{key_text}")
                        }
                        6 if !exists => continue,
                        5 if !exists => continue,
                        5 => format!("{prefix_text}_{key_text}"),
                        _ => key_text,
                    };
                    if !is_valid_variable_name(&variable_name) {
                        continue;
                    }
                    if variable_name == "this" {
                        return Err(make_error("Error", "Cannot re-assign $this".to_string()));
                    }
                    let slot_index = caller_frame.find_or_add_variable(variable_name.as_bytes());
                    if is_reference {
                        let _ = make_index_reference(caller_frame, slot_index);
                    }
                    match &mut caller_frame.variable_slot_items[slot_index] {
                        Some(PhpValue::Reference(variable_reference)) => {
                            variable_reference.set_value(element_value.resolve_reference());
                        }
                        variable_slot => *variable_slot = Some(element_value.resolve_reference()),
                    }
                    extracted_count += 1;
                }
                PhpValue::Int(extracted_count)
            }
            BuiltinFunction::GetDefinedVars => {
                let mut result_array = PhpArray::create_empty();
                if let Some(caller_frame) = caller_frame {
                    let name_items = caller_frame.get_slot_name_items().clone();
                    let is_global_scope = caller_frame.is_global_scope;
                    for (slot_index, variable_name) in name_items.iter().enumerate() {
                        if variable_name.first() == Some(&0) {
                            continue;
                        }
                        // A function's auto-globals are the global ones,
                        // not its own variables.
                        if !is_global_scope
                            && super::request_variable::is_superglobal_name(variable_name)
                        {
                            continue;
                        }
                        if let Some(variable_value) = &caller_frame.variable_slot_items[slot_index]
                        {
                            result_array.set_value(
                                ArrayKey::String(PhpString::from(&variable_name[..])),
                                variable_value.resolve_reference(),
                            );
                        }
                    }
                }
                PhpValue::Array(result_array)
            }
            BuiltinFunction::FuncGetArgs
            | BuiltinFunction::FuncNumArgs
            | BuiltinFunction::FuncGetArg => {
                let Some(caller_frame) = caller_frame.filter(|caller_frame| {
                    caller_frame.function_handle.function_index.is_some()
                        && caller_frame.include_label.is_none()
                }) else {
                    return Err(make_error(
                        "Error",
                        format!("{function_name}() cannot be called from the global scope"),
                    ));
                };
                let argument_values = collect_frame_arguments(caller_frame);
                match builtin_function {
                    BuiltinFunction::FuncNumArgs => PhpValue::Int(argument_values.len() as i64),
                    BuiltinFunction::FuncGetArgs => {
                        PhpValue::Array(PhpArray::create_list(argument_values))
                    }
                    _ => {
                        let position = match &argument_items[0] {
                            Some(PhpValue::Int(position)) => *position,
                            _ => 0,
                        };
                        if position < 0 {
                            return Err(make_error(
                                "ValueError",
                                format!(
                                    "{function_name}(): Argument #1 ($position) must be greater than or equal to 0"
                                ),
                            ));
                        }
                        match argument_values.get(position as usize) {
                            Some(argument_value) => argument_value.clone(),
                            None => {
                                return Err(make_error(
                                    "ValueError",
                                    format!(
                                        "{function_name}(): Argument #1 ($position) must be less than the number of the arguments passed to the currently executed function"
                                    ),
                                ));
                            }
                        }
                    }
                }
            }
            BuiltinFunction::CallUserFunc | BuiltinFunction::CallUserFuncArray => {
                let callable_value = argument_items[0].clone().unwrap_or_default();
                self.autoload_callable_class(caller_frame.as_deref_mut(), &callable_value)?;
                if !self.check_callable_value(&callable_value) {
                    return Err(make_error(
                        "TypeError",
                        format!(
                            "{function_name}(): Argument #1 ($callback) must be a valid callback, {}",
                            describe_bad_callback(&callable_value)
                        ),
                    ));
                }
                let scope_frame = match caller_frame.as_deref() {
                    Some(caller_frame) => self.create_scope_frame(caller_frame),
                    None => match self.frame_items.last() {
                        Some(top_frame) => self.create_scope_frame(top_frame),
                        None => return Ok(PhpValue::Null),
                    },
                };
                let mut pending_call = self.resolve_callable(&scope_frame, &callable_value)?;
                if builtin_function == BuiltinFunction::CallUserFunc {
                    pending_call.positional_items = extra_items;
                } else {
                    let Some(PhpValue::Array(argument_array)) = &argument_items[1] else {
                        return Err(make_error(
                            "TypeError",
                            format!(
                                "{function_name}(): Argument #2 ($args) must be of type array, {} given",
                                super::object_operation::describe_value_type(
                                    &argument_items[1].clone().unwrap_or_default()
                                )
                            ),
                        ));
                    };
                    for (array_key, element_value) in argument_array.iterate_entry_items() {
                        match array_key {
                            ArrayKey::Int(_) => {
                                if !pending_call.named_items.is_empty() {
                                    return Err(make_error(
                                        "Error",
                                        "Cannot use positional argument after named argument during unpacking".to_string(),
                                    ));
                                }
                                pending_call.positional_items.push(element_value.clone());
                            }
                            ArrayKey::String(argument_name) => pending_call.named_items.push((
                                argument_name.get_byte_slice().into(),
                                element_value.clone(),
                            )),
                        }
                    }
                }
                if !is_inline_call {
                    self.nested_resume_entry = Some(make_trace_entry());
                }
                self.run_nested_call(caller_frame, pending_call, call_line)?
            }
            BuiltinFunction::IsCallable => {
                let callable_value = argument_items[0].clone().unwrap_or_default();
                // `$syntax_only`: any string, or a pair of a class or
                // object and a method name (php-src's
                // `IS_CALLABLE_CHECK_SYNTAX_ONLY`).
                if read_flag(&argument_items[1], false) {
                    let is_callable_syntax = match callable_value.resolve_reference() {
                        PhpValue::String(_) => Some(true),
                        PhpValue::Array(pair_array) => Some(
                            pair_array.get_length() == 2
                                && matches!(
                                    pair_array
                                        .get_value(&ArrayKey::Int(0))
                                        .map(PhpValue::resolve_reference),
                                    Some(PhpValue::String(_) | PhpValue::Object(_))
                                )
                                && matches!(
                                    pair_array
                                        .get_value(&ArrayKey::Int(1))
                                        .map(PhpValue::resolve_reference),
                                    Some(PhpValue::String(_))
                                ),
                        ),
                        _ => None,
                    };
                    if let Some(is_callable_syntax) = is_callable_syntax {
                        return Ok(PhpValue::Bool(is_callable_syntax));
                    }
                }
                self.autoload_callable_class(caller_frame.as_deref_mut(), &callable_value)?;
                PhpValue::Bool(self.check_callable_in_scope(&callable_value, scope_class.as_ref()))
            }
            BuiltinFunction::FunctionExists => {
                let function_text = read_text(&argument_items[0]);
                let function_text = function_text.strip_prefix('\\').unwrap_or(&function_text);
                PhpValue::Bool(self.find_call_target(function_text.as_bytes()).is_some())
            }
            BuiltinFunction::ClassExists
            | BuiltinFunction::InterfaceExists
            | BuiltinFunction::TraitExists
            | BuiltinFunction::EnumExists => {
                let class_text = read_text(&argument_items[0]);
                let runtime_class = if read_flag(&argument_items[1], true) {
                    self.find_or_autoload_class(caller_frame, class_text.as_bytes())?
                } else {
                    self.find_class(class_text.as_bytes())
                };
                PhpValue::Bool(
                    runtime_class.is_some_and(|runtime_class| match builtin_function {
                        BuiltinFunction::ClassExists => matches!(
                            runtime_class.class_flavor,
                            ClassFlavor::Class | ClassFlavor::Enum
                        ),
                        BuiltinFunction::InterfaceExists => {
                            runtime_class.class_flavor == ClassFlavor::Interface
                        }
                        BuiltinFunction::TraitExists => {
                            runtime_class.class_flavor == ClassFlavor::Trait
                        }
                        _ => runtime_class.class_flavor == ClassFlavor::Enum,
                    }),
                )
            }
            BuiltinFunction::MethodExists | BuiltinFunction::PropertyExists => {
                let subject_value = argument_items[0].clone().unwrap_or_default();
                let member_name = read_text(&argument_items[1]);
                let runtime_class = match &subject_value {
                    PhpValue::Object(object_handle) => Some(self.get_object_class(object_handle)),
                    PhpValue::String(class_name) => {
                        self.find_or_autoload_class(caller_frame, class_name.get_byte_slice())?
                    }
                    other_value => {
                        let parameter_name = "object_or_class";
                        return Err(make_error(
                            "TypeError",
                            format!(
                                "{function_name}(): Argument #1 (${parameter_name}) must be of type object|string, {} given",
                                super::object_operation::describe_value_type(other_value)
                            ),
                        ));
                    }
                };
                let Some(runtime_class) = runtime_class else {
                    return Ok(PhpValue::Bool(false));
                };
                // A parent's private members aren't the class's.
                if builtin_function == BuiltinFunction::MethodExists {
                    let lower_member = member_name.to_ascii_lowercase().into_bytes();
                    let class_method = runtime_class.method_map.get(&lower_member);
                    // Then the object's own `get_method` (a PDO driver's
                    // methods), unless `__call()` answers first.
                    let is_driver_method = class_method.is_none()
                        && runtime_class.magic_method_set.call_method.is_none()
                        && matches!(&subject_value, PhpValue::Object(object_handle)
                            if super::native_extension::has_driver_method(object_handle, &lower_member));
                    PhpValue::Bool(
                        is_driver_method
                            || class_method.is_some_and(|runtime_method| {
                                runtime_method.visibility != MemberVisibility::Private
                                    || runtime_method.declaring_class_id == runtime_class.class_id
                            }),
                    )
                } else {
                    let is_declared = runtime_class
                        .property_map
                        .get(member_name.as_bytes())
                        .is_some_and(|runtime_property| {
                            runtime_property.visibility != MemberVisibility::Private
                                || runtime_property.declaring_class_id == runtime_class.class_id
                        })
                        || runtime_class
                            .static_property_map
                            .contains_key(member_name.as_bytes());
                    let is_dynamic = match &subject_value {
                        PhpValue::Object(object_handle) => object_handle
                            .read_property(&PhpString::from(member_name.as_str()))
                            .is_some(),
                        _ => false,
                    };
                    PhpValue::Bool(is_declared || is_dynamic)
                }
            }
            BuiltinFunction::GetClass => match &argument_items[0] {
                Some(PhpValue::Object(object_handle)) => {
                    PhpValue::String(self.get_object_class(object_handle).class_name.clone())
                }
                Some(other_value) => {
                    return Err(make_error(
                        "TypeError",
                        format!(
                            "{function_name}(): Argument #1 ($object) must be of type object, {} given",
                            super::object_operation::describe_value_type(other_value)
                        ),
                    ));
                }
                None => match &scope_class {
                    Some(scope_class) => {
                        self.diagnostic_items
                            .push(RuntimeDiagnostic::create_deprecation(
                                "Calling get_class() without arguments is deprecated",
                            ));
                        PhpValue::String(scope_class.class_name.clone())
                    }
                    None => {
                        return Err(make_error(
                            "Error",
                            "get_class() without arguments must be called from within a class"
                                .to_string(),
                        ));
                    }
                },
            },
            BuiltinFunction::GetParentClass => {
                let runtime_class = match &argument_items[0] {
                    Some(PhpValue::Object(object_handle)) => {
                        Some(self.get_object_class(object_handle))
                    }
                    Some(PhpValue::String(class_name)) => {
                        self.find_or_autoload_class(caller_frame, class_name.get_byte_slice())?
                    }
                    _ => scope_class.clone(),
                };
                match runtime_class.and_then(|runtime_class| runtime_class.parent_class.clone()) {
                    Some(parent_class) => PhpValue::String(parent_class.class_name.clone()),
                    None => PhpValue::Bool(false),
                }
            }
            BuiltinFunction::GetCalledClass => match caller_frame
                .as_deref()
                .and_then(|caller_frame| caller_frame.static_class.clone())
            {
                Some(static_class) => PhpValue::String(static_class.class_name.clone()),
                None => {
                    return Err(make_error(
                        "Error",
                        "get_called_class() must be called from within a class".to_string(),
                    ));
                }
            },
            BuiltinFunction::IsA | BuiltinFunction::IsSubclassOf => {
                let allows_string = read_flag(
                    &argument_items[2],
                    builtin_function == BuiltinFunction::IsSubclassOf,
                );
                let subject_class = match &argument_items[0] {
                    Some(PhpValue::Object(object_handle)) => {
                        Some(self.get_object_class(object_handle))
                    }
                    Some(PhpValue::String(class_name)) if allows_string => self
                        .find_or_autoload_class(
                            caller_frame.as_deref_mut(),
                            class_name.get_byte_slice(),
                        )?,
                    _ => None,
                };
                let target_text = read_text(&argument_items[1]);
                let target_class = self.find_class(target_text.as_bytes());
                PhpValue::Bool(match (subject_class, target_class) {
                    (Some(subject_class), Some(target_class)) => {
                        subject_class.is_subclass_of(&target_class)
                            && (builtin_function == BuiltinFunction::IsA
                                || subject_class.class_id != target_class.class_id)
                    }
                    _ => false,
                })
            }
            BuiltinFunction::GetObjectVars => {
                let Some(PhpValue::Object(object_handle)) = &argument_items[0] else {
                    return Err(make_error(
                        "TypeError",
                        format!(
                            "{function_name}(): Argument #1 ($object) must be of type object, {} given",
                            super::object_operation::describe_value_type(
                                &argument_items[0].clone().unwrap_or_default()
                            )
                        ),
                    ));
                };
                // A class's own `get_properties` (SimpleXML).
                if let Some(property_table) =
                    self.collect_handler_properties(caller_frame.as_deref_mut(), object_handle)?
                {
                    return Ok(PhpValue::Array(property_table));
                }
                let Some(caller_frame) = caller_frame else {
                    // Called back by a built-in function (array_map()):
                    // the properties the global scope sees.
                    let object_handle = self.initialize_lazy_object(None, object_handle)?;
                    return Ok(PhpValue::Array(
                        self.collect_scoped_properties(&object_handle, None),
                    ));
                };
                let object_handle =
                    self.initialize_lazy_object(Some(&mut *caller_frame), object_handle)?;
                PhpValue::Array(self.collect_visible_properties(&object_handle, caller_frame))
            }
            BuiltinFunction::GetClassVars => {
                let runtime_class = match &argument_items[0] {
                    Some(PhpValue::String(class_name)) => self.find_or_autoload_class(
                        caller_frame.as_deref_mut(),
                        class_name.get_byte_slice(),
                    )?,
                    _ => None,
                };
                let Some(runtime_class) = runtime_class else {
                    return Err(make_error(
                        "TypeError",
                        format!(
                            "{function_name}(): Argument #1 ($class) must be a valid class name, {} given",
                            read_text(&argument_items[0])
                        ),
                    ));
                };
                let Some(caller_frame) = caller_frame else {
                    return Ok(PhpValue::Array(PhpArray::create_empty()));
                };
                let call_line = self.find_current_line();
                PhpValue::Array(self.collect_class_vars(
                    caller_frame,
                    &runtime_class,
                    scope_class.as_ref(),
                    call_line,
                )?)
            }
            BuiltinFunction::GetClassMethods => {
                let runtime_class = match &argument_items[0] {
                    Some(PhpValue::Object(object_handle)) => {
                        Some(self.get_object_class(object_handle))
                    }
                    Some(PhpValue::String(class_name)) => {
                        self.find_or_autoload_class(caller_frame, class_name.get_byte_slice())?
                    }
                    _ => None,
                };
                let Some(runtime_class) = runtime_class else {
                    return Err(make_error(
                        "TypeError",
                        format!(
                            "{function_name}(): Argument #1 ($object_or_class) must be an object or a valid class name, {} given",
                            super::object_operation::describe_value_type(
                                &argument_items[0].clone().unwrap_or_default()
                            )
                        ),
                    ));
                };
                let method_names = self.collect_method_names(&runtime_class, scope_class.as_ref());
                PhpValue::Array(PhpArray::create_list(method_names))
            }
            BuiltinFunction::ClassAlias => {
                let original_text = read_text(&argument_items[0]);
                let alias_text = read_text(&argument_items[1]);
                let original_class = if read_flag(&argument_items[2], true) {
                    self.find_or_autoload_class(caller_frame, original_text.as_bytes())?
                } else {
                    self.find_class(original_text.as_bytes())
                };
                let Some(original_class) = original_class else {
                    self.diagnostic_items
                        .push(RuntimeDiagnostic::create_warning(format!(
                            "Class \"{original_text}\" not found"
                        )));
                    return Ok(PhpValue::Bool(false));
                };
                let alias_text = alias_text
                    .strip_prefix('\\')
                    .unwrap_or(&alias_text)
                    .to_string();
                let lower_alias = alias_text.to_ascii_lowercase().into_bytes();
                if let Some(existing_id) = self.class_map.get(&lower_alias) {
                    let existing_class = &self.class_items[*existing_id as usize];
                    self.diagnostic_items
                        .push(RuntimeDiagnostic::create_warning(format!(
                            "Cannot declare {} {alias_text}, because the name is already in use",
                            super::object_operation::get_flavor_word(existing_class.class_flavor)
                        )));
                    return Ok(PhpValue::Bool(false));
                }
                self.class_map
                    .insert(lower_alias.clone(), original_class.class_id);
                self.class_alias_items.push((
                    self.class_items.len(),
                    PhpString::from(lower_alias),
                    original_class.class_id,
                ));
                PhpValue::Bool(true)
            }
            BuiltinFunction::Define => {
                let constant_text = read_text(&argument_items[0]);
                if constant_text.contains("::") {
                    return Err(make_error(
                        "ValueError",
                        format!(
                            "{function_name}(): Argument #1 ($constant_name) cannot be a class constant"
                        ),
                    ));
                }
                let constant_value = argument_items[1].clone().unwrap_or_default();
                if self.find_constant(constant_text.as_bytes()).is_some() {
                    self.diagnostic_items.push(RuntimeDiagnostic::create_warning(format!(
                        "Constant {constant_text} already defined, this will be an error in PHP 9"
                    )));
                    return Ok(PhpValue::Bool(false));
                }
                let normalized_name = super::normalize_constant_name(constant_text.as_bytes());
                self.constant_origin_map.insert(
                    normalized_name.clone(),
                    super::ConstantOrigin {
                        declared_name: PhpString::from(constant_text.as_str()),
                        declaration_index: self.constant_origin_map.len(),
                        file_path: Some(self.active_unit_path.clone()),
                        extension_name: None,
                        attribute_source: None,
                    },
                );
                self.constant_map.insert(normalized_name, constant_value);
                PhpValue::Bool(true)
            }
            BuiltinFunction::Defined => {
                let constant_text = read_text(&argument_items[0]);
                if let Some((class_text, member_text)) = constant_text.split_once("::") {
                    // A class constant (or enum case) visible from here: the
                    // class is autoloaded, as php-src's
                    // `zend_get_class_constant_ex()` with
                    // `ZEND_FETCH_CLASS_SILENT` does.
                    let Some(runtime_class) = self.find_or_autoload_class(
                        caller_frame.as_deref_mut(),
                        class_text.as_bytes(),
                    )?
                    else {
                        return Ok(PhpValue::Bool(false));
                    };
                    let Some(runtime_constant) = runtime_class
                        .constant_map
                        .get(member_text.as_bytes())
                        .cloned()
                    else {
                        return Ok(PhpValue::Bool(false));
                    };
                    let Some(running_frame) = caller_frame else {
                        return Ok(PhpValue::Bool(false));
                    };
                    if runtime_class.class_flavor == nphp_compiler::bytecode::ClassFlavor::Trait
                        || !self.is_member_visible(
                            runtime_constant.visibility,
                            runtime_constant.declaring_class_id,
                            running_frame.scope_class.as_ref(),
                        )
                    {
                        return Ok(PhpValue::Bool(false));
                    }
                    self.read_class_constant(
                        running_frame,
                        &runtime_class,
                        member_text.as_bytes(),
                        class_text,
                        call_line,
                    )?;
                    return Ok(PhpValue::Bool(true));
                }
                PhpValue::Bool(self.find_constant(constant_text.as_bytes()).is_some())
            }
            BuiltinFunction::DebugBacktrace | BuiltinFunction::DebugPrintBacktrace => {
                let read_int_argument =
                    |argument_value: &Option<PhpValue>, default_int: i64| match argument_value
                        .as_ref()
                        .map(PhpValue::resolve_reference)
                    {
                        Some(PhpValue::Int(int_value)) => int_value,
                        Some(PhpValue::Bool(bool_value)) => i64::from(bool_value),
                        Some(PhpValue::Float(float_value)) => float_value as i64,
                        Some(PhpValue::String(string_value)) => string_value
                            .convert_to_lossy_text()
                            .trim()
                            .parse()
                            .unwrap_or(0),
                        _ => default_int,
                    };
                let is_print = builtin_function == BuiltinFunction::DebugPrintBacktrace;
                let option_bits =
                    read_int_argument(&argument_items[0], if is_print { 0 } else { 1 });
                let frame_limit = read_int_argument(&argument_items[1], 0);
                let Some(running_frame) = caller_frame else {
                    return Ok(PhpValue::Array(PhpArray::create_empty()));
                };
                let mut trace_entry_items = self.collect_trace_entries(None, running_frame);
                if frame_limit > 0 {
                    trace_entry_items.truncate(frame_limit as usize);
                }
                // DEBUG_BACKTRACE_PROVIDE_OBJECT and _IGNORE_ARGS.
                let is_args_hidden = option_bits & 2 != 0;
                if is_print {
                    // The lines of an exception's trace, without `{main}`.
                    if is_args_hidden {
                        for trace_entry in &mut trace_entry_items {
                            trace_entry.argument_items.clear();
                        }
                    }
                    let mut trace_text = String::new();
                    if !trace_entry_items.is_empty() {
                        let full_text = self.format_trace_entries(&trace_entry_items);
                        let line_end = full_text.rfind('\n').unwrap_or(0);
                        trace_text.push_str(&full_text[..line_end]);
                        trace_text.push('\n');
                    }
                    self.write_output_bytes(trace_text.as_bytes());
                    return Ok(PhpValue::Null);
                }
                PhpValue::Array(self.convert_backtrace_entries(
                    &trace_entry_items,
                    option_bits & 1 != 0,
                    is_args_hidden,
                ))
            }
            BuiltinFunction::Constant => {
                let constant_text = read_text(&argument_items[0]);
                if let Some((class_text, member_text)) = constant_text.split_once("::") {
                    let Some(runtime_class) = self.find_or_autoload_class(
                        caller_frame.as_deref_mut(),
                        class_text.as_bytes(),
                    )?
                    else {
                        return Err(make_error(
                            "Error",
                            format!("Class \"{class_text}\" not found"),
                        ));
                    };
                    let Some(running_frame) = caller_frame else {
                        return Ok(PhpValue::Null);
                    };
                    return self.read_class_constant(
                        running_frame,
                        &runtime_class,
                        member_text.as_bytes(),
                        class_text,
                        call_line,
                    );
                }
                match self.find_constant(constant_text.as_bytes()) {
                    Some(constant_value) => constant_value,
                    None => {
                        return Err(make_error(
                            "Error",
                            format!("Undefined constant \"{constant_text}\""),
                        ));
                    }
                }
            }
            BuiltinFunction::GetType | BuiltinFunction::GetDebugType => {
                let subject_value = argument_items[0].clone().unwrap_or_default();
                let type_text = if builtin_function == BuiltinFunction::GetType {
                    match subject_value {
                        PhpValue::Null | PhpValue::Uninitialized => "NULL".to_string(),
                        PhpValue::Bool(_) => "boolean".to_string(),
                        PhpValue::Int(_) => "integer".to_string(),
                        PhpValue::Float(_) => "double".to_string(),
                        PhpValue::String(_) => "string".to_string(),
                        PhpValue::Array(_) => "array".to_string(),
                        PhpValue::Object(_) => "object".to_string(),
                        PhpValue::Resource(resource_handle) if resource_handle.is_closed() => {
                            "resource (closed)".to_string()
                        }
                        PhpValue::Resource(_) => "resource".to_string(),
                        PhpValue::Reference(_) => unreachable!("arguments are resolved"),
                    }
                } else {
                    match &subject_value {
                        PhpValue::Bool(_) => "bool".to_string(),
                        PhpValue::Resource(resource_handle) if resource_handle.is_closed() => {
                            "resource (closed)".to_string()
                        }
                        PhpValue::Resource(resource_handle) => {
                            format!("resource ({})", resource_handle.get_type_name())
                        }
                        PhpValue::Object(object_handle) => object_handle.get_display_class_name(),
                        other_value => other_value.get_type_name(),
                    }
                };
                PhpValue::from(type_text.as_str())
            }
            BuiltinFunction::GcCollectCycles => {
                let (collected_count, pending_error) =
                    self.run_parked_collection(caller_frame.as_deref_mut(), &make_trace_entry());
                if let Some(raised_error) = pending_error {
                    return Err(raised_error);
                }
                PhpValue::Int(i64::from(collected_count))
            }
            BuiltinFunction::GcEnabled => {
                PhpValue::Bool(nphp_runtime::cycle_collector::is_collector_enabled())
            }
            BuiltinFunction::GcEnable | BuiltinFunction::GcDisable => {
                let new_value = if matches!(builtin_function, BuiltinFunction::GcEnable) {
                    "1"
                } else {
                    "0"
                };
                self.write_any_ini_value("zend.enable_gc", &PhpString::from(new_value));
                PhpValue::Null
            }
            BuiltinFunction::SplAutoloadRegister => {
                let autoloader_value = argument_items[0].clone().unwrap_or_default();
                if matches!(autoloader_value, PhpValue::Null) {
                    return Ok(PhpValue::Bool(true));
                }
                if !self.check_callable_value(&autoloader_value) {
                    return Err(make_error(
                        "TypeError",
                        format!(
                            "{function_name}(): Argument #1 ($callback) must be a valid callback or null, {}",
                            describe_bad_callback(&autoloader_value)
                        ),
                    ));
                }
                let is_registered = self.autoloader_items.iter().any(|registered_autoloader| {
                    is_same_callable(&registered_autoloader.callable_value, &autoloader_value)
                });
                if !is_registered {
                    // The scope of the code that called spl_autoload_register(),
                    // past any built-in calling it (call_user_func_array()).
                    let scope_class = caller_frame
                        .as_deref()
                        .or(self.frame_items.last().map(|boxed_frame| &**boxed_frame))
                        .and_then(|scope_frame| scope_frame.scope_class.clone());
                    let registered_autoloader = RegisteredAutoloader {
                        callable_value: autoloader_value,
                        scope_class,
                    };
                    if read_flag(&argument_items[2], false) {
                        self.autoloader_items.insert(0, registered_autoloader);
                    } else {
                        self.autoloader_items.push(registered_autoloader);
                    }
                }
                PhpValue::Bool(true)
            }
            BuiltinFunction::SplAutoloadUnregister => {
                let autoloader_value = argument_items[0].clone().unwrap_or_default();
                let old_count = self.autoloader_items.len();
                self.autoloader_items.retain(|registered_autoloader| {
                    !is_same_callable(&registered_autoloader.callable_value, &autoloader_value)
                });
                PhpValue::Bool(self.autoloader_items.len() != old_count)
            }
            BuiltinFunction::SplAutoloadFunctions => PhpValue::Array(PhpArray::create_list(
                self.autoloader_items
                    .iter()
                    .map(|registered_autoloader| registered_autoloader.callable_value.clone())
                    .collect(),
            )),
            BuiltinFunction::SplAutoloadCall => {
                let class_text = read_text(&argument_items[0]);
                self.find_or_autoload_class(caller_frame, class_text.as_bytes())?;
                PhpValue::Null
            }
            BuiltinFunction::GetDeclaredClasses
            | BuiltinFunction::GetDeclaredInterfaces
            | BuiltinFunction::GetDeclaredTraits => PhpValue::Array(PhpArray::create_list(
                self.collect_declared_names(builtin_function),
            )),
            BuiltinFunction::GetDefinedFunctions => {
                PhpValue::Array(self.collect_defined_functions())
            }
            BuiltinFunction::GetDefinedConstants => PhpValue::Array(
                self.collect_defined_constants(read_flag(&argument_items[0], false)),
            ),
            other_function => unreachable!("not an introspection function: {other_function:?}"),
        })
    }

    /// `get_declared_classes()`, `get_declared_interfaces()` and
    /// `get_declared_traits()`: the names in the order they were declared,
    /// with each `class_alias()` (its lowercase name) where it was made,
    /// as php-src's class table keeps them.
    fn collect_declared_names(&self, builtin_function: BuiltinFunction) -> Vec<PhpValue> {
        let is_wanted_flavor = |class_flavor: ClassFlavor| match builtin_function {
            BuiltinFunction::GetDeclaredInterfaces => class_flavor == ClassFlavor::Interface,
            BuiltinFunction::GetDeclaredTraits => class_flavor == ClassFlavor::Trait,
            _ => matches!(class_flavor, ClassFlavor::Class | ClassFlavor::Enum),
        };
        let mut name_items = Vec::new();
        let mut alias_position = 0;
        for (class_index, runtime_class) in self.class_items.iter().enumerate() {
            while let Some((declared_count, lower_alias, class_id)) =
                self.class_alias_items.get(alias_position)
                && *declared_count <= class_index
            {
                if is_wanted_flavor(self.class_items[*class_id as usize].class_flavor) {
                    name_items.push(PhpValue::String(lower_alias.clone()));
                }
                alias_position += 1;
            }
            // A class whose name another declaration took over (a failed
            // declaration) isn't in the class table.
            if is_wanted_flavor(runtime_class.class_flavor)
                && self.class_map.get(&runtime_class.lower_name) == Some(&runtime_class.class_id)
            {
                name_items.push(PhpValue::String(runtime_class.class_name.clone()));
            }
        }
        for (_, lower_alias, class_id) in &self.class_alias_items[alias_position..] {
            if is_wanted_flavor(self.class_items[*class_id as usize].class_flavor) {
                name_items.push(PhpValue::String(lower_alias.clone()));
            }
        }
        name_items
    }

    /// `get_defined_functions()`: `internal` lists the extensions'
    /// functions in the order the extensions load, `user` the script's
    /// own in the order they were declared (lowercase names).
    fn collect_defined_functions(&self) -> PhpArray {
        let mut internal_name_items = Vec::new();
        for compiled_script in &self.loaded_unit_items {
            if !self
                .extension_registry
                .stub_module_map
                .contains_key(&(Arc::as_ptr(compiled_script) as usize))
            {
                continue;
            }
            for function_index in &compiled_script.early_function_items {
                let Some(compiled_function) =
                    compiled_script.function_items.get(*function_index as usize)
                else {
                    continue;
                };
                let lower_name = compiled_function.function_name.to_ascii_lowercase();
                if self.find_call_target(&lower_name).is_some() {
                    internal_name_items.push(PhpValue::String(PhpString::from(lower_name)));
                }
            }
        }
        let unit_position_map: HashMap<usize, usize> = self
            .loaded_unit_items
            .iter()
            .enumerate()
            .map(|(unit_position, compiled_script)| {
                (Arc::as_ptr(compiled_script) as usize, unit_position)
            })
            .collect();
        let mut user_function_items: Vec<((usize, u32), &Vec<u8>)> = self
            .function_map
            .iter()
            .filter(|(_, function_handle)| !function_handle.get_function().is_internal)
            .map(|(lower_name, function_handle)| {
                let unit_position = unit_position_map
                    .get(&(Arc::as_ptr(&function_handle.compiled_script) as usize))
                    .copied()
                    .unwrap_or(usize::MAX);
                (
                    (
                        unit_position,
                        function_handle.function_index.unwrap_or(u32::MAX),
                    ),
                    lower_name,
                )
            })
            .collect();
        user_function_items.sort();
        let mut function_array = PhpArray::create_empty();
        function_array.set_value(
            ArrayKey::String(PhpString::from("internal")),
            PhpValue::Array(PhpArray::create_list(internal_name_items)),
        );
        function_array.set_value(
            ArrayKey::String(PhpString::from("user")),
            PhpValue::Array(PhpArray::create_list(
                user_function_items
                    .into_iter()
                    .map(|(_, lower_name)| PhpValue::String(PhpString::from(&lower_name[..])))
                    .collect(),
            )),
        );
        function_array
    }

    /// `get_defined_constants()`: every constant in the order it was
    /// declared; with `$categorize`, grouped by the extension that
    /// declares it (`user` for the script's own), the groups in the order
    /// their first constant was declared.
    fn collect_defined_constants(&self, is_categorized: bool) -> PhpArray {
        let mut origin_items: Vec<(&Vec<u8>, &super::ConstantOrigin)> =
            self.constant_origin_map.iter().collect();
        origin_items.sort_by_key(|(_, constant_origin)| constant_origin.declaration_index);
        let mut constant_items: Vec<(&str, PhpString, PhpValue)> = Vec::new();
        for (normalized_name, constant_origin) in origin_items {
            let Some(constant_value) = self.constant_map.get(normalized_name) else {
                continue;
            };
            let category_name = match (&constant_origin.file_path, constant_origin.extension_name) {
                (Some(_), _) => "user",
                (None, Some(extension_name)) => extension_name,
                (None, None) => super::reflection_support::CORE_EXTENSION_NAME,
            };
            constant_items.push((
                category_name,
                constant_origin.declared_name.clone(),
                constant_value.clone(),
            ));
        }
        // The constants the engine makes itself (`STDIN`, ...).
        let mut engine_name_items: Vec<&Vec<u8>> = self
            .constant_map
            .keys()
            .filter(|normalized_name| !self.constant_origin_map.contains_key(*normalized_name))
            .collect();
        engine_name_items.sort();
        for normalized_name in engine_name_items {
            constant_items.push((
                super::reflection_support::CORE_EXTENSION_NAME,
                PhpString::from(&normalized_name[..]),
                self.constant_map[normalized_name].clone(),
            ));
        }
        let mut constant_array = PhpArray::create_empty();
        if !is_categorized {
            for (_, declared_name, constant_value) in constant_items {
                constant_array.set_value(ArrayKey::String(declared_name), constant_value);
            }
            return constant_array;
        }
        let mut category_name_items: Vec<&str> = Vec::new();
        let mut category_array_map: HashMap<&str, PhpArray> = HashMap::new();
        for (category_name, declared_name, constant_value) in constant_items {
            let category_array = category_array_map.entry(category_name).or_insert_with(|| {
                category_name_items.push(category_name);
                PhpArray::create_empty()
            });
            category_array.set_value(ArrayKey::String(declared_name), constant_value);
        }
        for category_name in category_name_items {
            if let Some(category_array) = category_array_map.remove(category_name) {
                constant_array.set_value(
                    ArrayKey::String(PhpString::from(category_name)),
                    PhpValue::Array(category_array),
                );
            }
        }
        constant_array
    }

    /// The methods `get_class_methods()` lists: those the scope can see,
    /// the class's own first.
    fn collect_method_names(
        &self,
        runtime_class: &Rc<RuntimeClass>,
        scope_class: Option<&Rc<RuntimeClass>>,
    ) -> Vec<PhpValue> {
        let mut name_items = Vec::new();
        // The class's own methods come first, then the inherited ones.
        let mut ordered_name_items: Vec<&Vec<u8>> = runtime_class
            .method_order_items
            .iter()
            .filter(|lower_name| {
                runtime_class
                    .method_map
                    .get(*lower_name)
                    .is_some_and(|runtime_method| {
                        runtime_method.declaring_class_id == runtime_class.class_id
                    })
            })
            .collect();
        ordered_name_items.extend(
            runtime_class
                .method_order_items
                .iter()
                .filter(|lower_name| {
                    runtime_class
                        .method_map
                        .get(*lower_name)
                        .is_some_and(|runtime_method| {
                            runtime_method.declaring_class_id != runtime_class.class_id
                        })
                }),
        );
        for lower_name in ordered_name_items {
            let Some(runtime_method) = runtime_class.method_map.get(lower_name) else {
                continue;
            };
            let is_visible = match runtime_method.visibility {
                MemberVisibility::Public => true,
                MemberVisibility::Private => scope_class.is_some_and(|scope_class| {
                    scope_class.class_id == runtime_method.declaring_class_id
                }),
                MemberVisibility::Protected => scope_class.is_some_and(|scope_class| {
                    let root_class = &self.class_items[runtime_method.root_class_id as usize];
                    scope_class.is_subclass_of(root_class) || root_class.is_subclass_of(scope_class)
                }),
            };
            if is_visible {
                name_items.push(PhpValue::String(runtime_method.method_name.clone()));
            }
        }
        name_items
    }
}

/// Which built-ins this module runs.
pub(super) fn is_introspection_function(builtin_function: BuiltinFunction) -> bool {
    matches!(
        builtin_function,
        BuiltinFunction::Compact
            | BuiltinFunction::Extract
            | BuiltinFunction::GetDefinedVars
            | BuiltinFunction::FuncGetArgs
            | BuiltinFunction::FuncNumArgs
            | BuiltinFunction::FuncGetArg
            | BuiltinFunction::CallUserFunc
            | BuiltinFunction::CallUserFuncArray
            | BuiltinFunction::IsCallable
            | BuiltinFunction::FunctionExists
            | BuiltinFunction::ClassExists
            | BuiltinFunction::InterfaceExists
            | BuiltinFunction::TraitExists
            | BuiltinFunction::EnumExists
            | BuiltinFunction::MethodExists
            | BuiltinFunction::PropertyExists
            | BuiltinFunction::GetClass
            | BuiltinFunction::GetParentClass
            | BuiltinFunction::GetCalledClass
            | BuiltinFunction::IsA
            | BuiltinFunction::IsSubclassOf
            | BuiltinFunction::GetObjectVars
            | BuiltinFunction::GetClassMethods
            | BuiltinFunction::GetClassVars
            | BuiltinFunction::ClassAlias
            | BuiltinFunction::Define
            | BuiltinFunction::Defined
            | BuiltinFunction::Constant
            | BuiltinFunction::DebugBacktrace
            | BuiltinFunction::DebugPrintBacktrace
            | BuiltinFunction::GetType
            | BuiltinFunction::GetDebugType
            | BuiltinFunction::GcCollectCycles
            | BuiltinFunction::GcEnable
            | BuiltinFunction::GcDisable
            | BuiltinFunction::GcEnabled
            | BuiltinFunction::SplAutoloadRegister
            | BuiltinFunction::SplAutoloadUnregister
            | BuiltinFunction::SplAutoloadFunctions
            | BuiltinFunction::SplAutoloadCall
            | BuiltinFunction::GetDeclaredClasses
            | BuiltinFunction::GetDeclaredInterfaces
            | BuiltinFunction::GetDeclaredTraits
            | BuiltinFunction::GetDefinedFunctions
            | BuiltinFunction::GetDefinedConstants
    )
}

fn get_argument_spec(builtin_function: BuiltinFunction) -> ArgumentSpec {
    let (name_items, minimum_count, is_variadic): (&'static [&'static str], usize, bool) =
        match builtin_function {
            BuiltinFunction::Compact => (&["var_name", "var_names"], 1, true),
            BuiltinFunction::Extract => (&["array", "flags", "prefix"], 1, false),
            BuiltinFunction::FuncGetArg => (&["position"], 1, false),
            BuiltinFunction::CallUserFunc => (&["callback", "args"], 1, true),
            BuiltinFunction::CallUserFuncArray => (&["callback", "args"], 2, false),
            BuiltinFunction::IsCallable => (&["value", "syntax_only", "callable_name"], 1, false),
            BuiltinFunction::FunctionExists => (&["function"], 1, false),
            BuiltinFunction::ClassExists
            | BuiltinFunction::InterfaceExists
            | BuiltinFunction::TraitExists
            | BuiltinFunction::EnumExists => {
                let first_name: &'static [&'static str] = match builtin_function {
                    BuiltinFunction::ClassExists => &["class", "autoload"],
                    BuiltinFunction::InterfaceExists => &["interface", "autoload"],
                    BuiltinFunction::TraitExists => &["trait", "autoload"],
                    _ => &["enum", "autoload"],
                };
                (first_name, 1, false)
            }
            BuiltinFunction::MethodExists => (&["object_or_class", "method"], 2, false),
            BuiltinFunction::PropertyExists => (&["object_or_class", "property"], 2, false),
            BuiltinFunction::GetClass => (&["object"], 0, false),
            BuiltinFunction::GetParentClass => (&["object_or_class"], 0, false),
            BuiltinFunction::IsA => (&["object_or_class", "class", "allow_string"], 2, false),
            BuiltinFunction::IsSubclassOf => {
                (&["object_or_class", "class", "allow_string"], 2, false)
            }
            BuiltinFunction::GetObjectVars => (&["object"], 1, false),
            BuiltinFunction::GetClassMethods => (&["object_or_class"], 1, false),
            BuiltinFunction::GetClassVars => (&["class"], 1, false),
            BuiltinFunction::ClassAlias => (&["class", "alias", "autoload"], 2, false),
            BuiltinFunction::Define => (&["constant_name", "value", "case_insensitive"], 2, false),
            BuiltinFunction::Defined | BuiltinFunction::Constant => (&["constant_name"], 1, false),
            BuiltinFunction::DebugBacktrace | BuiltinFunction::DebugPrintBacktrace => {
                (&["options", "limit"], 0, false)
            }
            BuiltinFunction::GetType | BuiltinFunction::GetDebugType => (&["value"], 1, false),
            BuiltinFunction::SplAutoloadRegister => (&["callback", "throw", "prepend"], 0, false),
            BuiltinFunction::SplAutoloadUnregister => (&["callback"], 1, false),
            BuiltinFunction::SplAutoloadCall => (&["class"], 1, false),
            BuiltinFunction::GetDefinedFunctions => (&["exclude_disabled"], 0, false),
            BuiltinFunction::GetDefinedConstants => (&["categorize"], 0, false),
            _ => (&[], 0, false),
        };
    ArgumentSpec {
        name_items,
        minimum_count,
        is_variadic,
    }
}

/// The arguments of a built-in call by parameter (with PHP's count and
/// named-argument errors), and the extra ones a variadic one collects.
fn read_call_arguments(
    function_name: &str,
    pending_call: &PendingCall,
    argument_spec: &ArgumentSpec,
    make_error: &dyn Fn(&'static str, String) -> RaisedError,
) -> Result<(Vec<Option<PhpValue>>, Vec<PhpValue>), RaisedError> {
    let parameter_count = argument_spec.name_items.len();
    let fixed_count = if argument_spec.is_variadic {
        parameter_count - 1
    } else {
        parameter_count
    };
    let passed_count = pending_call.positional_items.len() + pending_call.named_items.len();
    if passed_count > parameter_count && !argument_spec.is_variadic {
        let amount_text = if argument_spec.minimum_count == parameter_count {
            "exactly"
        } else {
            "at most"
        };
        return Err(make_error(
            "ArgumentCountError",
            format!(
                "{function_name}() expects {amount_text} {parameter_count} argument{}, {passed_count} given",
                if parameter_count == 1 { "" } else { "s" }
            ),
        ));
    }
    let mut argument_items: Vec<Option<PhpValue>> = vec![None; parameter_count];
    let mut extra_items = Vec::new();
    for (argument_position, argument_value) in pending_call.positional_items.iter().enumerate() {
        if argument_position < fixed_count {
            argument_items[argument_position] = Some(argument_value.resolve_reference());
        } else {
            extra_items.push(argument_value.resolve_reference());
        }
    }
    for (argument_name, argument_value) in &pending_call.named_items {
        match argument_spec
            .name_items
            .iter()
            .position(|parameter_name| parameter_name.as_bytes() == &argument_name[..])
        {
            Some(argument_position) if argument_position < fixed_count => {
                argument_items[argument_position] = Some(argument_value.resolve_reference());
            }
            _ => {
                return Err(make_error(
                    "Error",
                    format!(
                        "Unknown named parameter ${}",
                        String::from_utf8_lossy(argument_name)
                    ),
                ));
            }
        }
    }
    let given_count =
        argument_items.iter().filter(|item| item.is_some()).count() + extra_items.len();
    if given_count < argument_spec.minimum_count {
        let amount_text =
            if argument_spec.minimum_count == parameter_count && !argument_spec.is_variadic {
                "exactly"
            } else {
                "at least"
            };
        return Err(make_error(
            "ArgumentCountError",
            format!(
                "{function_name}() expects {amount_text} {} argument{}, {given_count} given",
                argument_spec.minimum_count,
                if argument_spec.minimum_count == 1 {
                    ""
                } else {
                    "s"
                }
            ),
        ));
    }
    Ok((argument_items, extra_items))
}

/// The arguments the running function got, as `func_get_args()` lists
/// them: the parameters' current values, then the extra arguments.
fn collect_frame_arguments(call_frame: &CallFrame) -> Vec<PhpValue> {
    // A named argument a variadic parameter collects isn't one of the
    // numbered arguments (php-src keeps it apart, in
    // `extra_named_params`).
    call_frame
        .read_trace_argument_items()
        .into_iter()
        .filter(|trace_argument| trace_argument.argument_name.is_none())
        .map(|trace_argument| trace_argument.argument_value)
        .collect()
}

/// `compact('a', ['b', ['c']])`: the names, nested arrays flattened.
fn collect_compact_names(argument_value: &PhpValue, name_items: &mut Vec<PhpString>) {
    match argument_value.resolve_reference() {
        PhpValue::String(variable_name) => name_items.push(variable_name),
        PhpValue::Array(name_array) => {
            for (_, element_value) in name_array.iterate_entry_items() {
                collect_compact_names(element_value, name_items);
            }
        }
        _ => {}
    }
}

fn is_valid_variable_name(variable_name: &str) -> bool {
    let mut name_chars = variable_name.bytes();
    name_chars.next().is_some_and(|first_byte| {
        first_byte == b'_' || first_byte.is_ascii_alphabetic() || first_byte >= 0x80
    }) && name_chars.all(|name_byte| {
        name_byte == b'_' || name_byte.is_ascii_alphanumeric() || name_byte >= 0x80
    })
}

fn is_valid_class_name(class_name: &[u8]) -> bool {
    !class_name.is_empty()
        && class_name
            .split(|name_byte| *name_byte == b'\\')
            .all(|name_part| is_valid_variable_name(&String::from_utf8_lossy(name_part)))
}

/// Two callables are the same autoloader: the same closure object or the
/// same name.
fn is_same_callable(first_value: &PhpValue, second_value: &PhpValue) -> bool {
    match (first_value, second_value) {
        (PhpValue::Object(first_object), PhpValue::Object(second_object)) => {
            first_object.is_same_object(second_object)
        }
        (PhpValue::String(first_name), PhpValue::String(second_name)) => first_name
            .get_byte_slice()
            .eq_ignore_ascii_case(second_name.get_byte_slice()),
        (PhpValue::Array(first_array), PhpValue::Array(second_array)) => {
            let read_pair = |pair_array: &PhpArray| {
                (
                    pair_array
                        .get_value(&ArrayKey::Int(0))
                        .map(PhpValue::resolve_reference),
                    pair_array
                        .get_value(&ArrayKey::Int(1))
                        .map(PhpValue::resolve_reference),
                )
            };
            match (read_pair(first_array), read_pair(second_array)) {
                (
                    (Some(first_target), Some(first_method)),
                    (Some(second_target), Some(second_method)),
                ) => {
                    is_same_callable(&first_target, &second_target)
                        && is_same_callable(&first_method, &second_method)
                }
                _ => false,
            }
        }
        _ => false,
    }
}

/// Why a value isn't a callback, as `call_user_func()` words it.
fn describe_bad_callback(callable_value: &PhpValue) -> String {
    match callable_value {
        PhpValue::String(callable_name) => {
            let name_text = callable_name.convert_to_lossy_text();
            match name_text.split_once("::") {
                Some((class_text, method_text)) => {
                    format!("class {class_text} does not have a method \"{method_text}\"")
                }
                None => format!("function \"{name_text}\" not found or invalid function name"),
            }
        }
        PhpValue::Array(_) => "array callback must have exactly two members".to_string(),
        _ => "no array or string given".to_string(),
    }
}
