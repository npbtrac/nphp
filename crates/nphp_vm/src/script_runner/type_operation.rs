//! Type checks and coercion.
//!
//! A value passed to a typed parameter, returned from a function with a
//! return type, or stored in a typed property must fit the type. In
//! weak mode (no `declare(strict_types=1)`) a scalar may be converted to
//! fit, as php-src's `zend_verify_weak_scalar_type_hint` does: in the
//! order int, float, string, bool, with deprecations for conversions that
//! lose precision. In strict mode only an int may become a float.

use std::rc::Rc;

use nphp_compiler::bytecode::{ClassTypeItem, TypeDecl};
use nphp_runtime::numeric_string::{NumericValue, parse_numeric_string};
use nphp_runtime::value_conversion::{check_float_fits_int, convert_float_to_string};
use nphp_runtime::{ArrayKey, ObjectHandle, PhpString, PhpValue, RuntimeDiagnostic};

use nphp_compiler::bytecode::MemberVisibility;

use super::class_registry::{
    MethodBody, RuntimeClass, RuntimeProperty, RuntimeStaticProperty, get_display_class_name,
    get_visibility_word,
};
use super::closure_operation::read_closure_data;
use super::{CallFrame, RaisedError, ScriptRunner};
use crate::value_operation::ThrownError;

/// The classes `self`, `parent` and `static` stand for in a type.
pub(super) struct TypeScope {
    pub(super) self_class: Option<Rc<RuntimeClass>>,
    pub(super) static_class: Option<Rc<RuntimeClass>>,
}

impl TypeScope {
    /// The scope of the code running in a frame.
    pub(super) fn from_frame(call_frame: &CallFrame) -> Self {
        Self {
            self_class: call_frame.scope_class.clone(),
            static_class: call_frame.static_class.clone(),
        }
    }
}

impl ScriptRunner<'_> {
    /// The value, converted if needed, when it fits `type_decl`; `None`
    /// when it doesn't. Conversion warnings and deprecations go to
    /// `diagnostic_items`.
    pub(super) fn coerce_to_type(
        &mut self,
        running_frame: Option<&mut CallFrame>,
        type_decl: &TypeDecl,
        php_value: PhpValue,
        type_scope: &TypeScope,
        is_strict: bool,
    ) -> Result<Option<PhpValue>, RaisedError> {
        let type_mask = type_decl.type_mask;
        let exact_bit = match &php_value {
            PhpValue::Null | PhpValue::Uninitialized => TypeDecl::NULL_MASK,
            PhpValue::Bool(true) => TypeDecl::TRUE_MASK,
            PhpValue::Bool(false) => TypeDecl::FALSE_MASK,
            PhpValue::Int(_) => TypeDecl::INT_MASK,
            PhpValue::Float(_) => TypeDecl::FLOAT_MASK,
            PhpValue::String(_) => TypeDecl::STRING_MASK,
            PhpValue::Array(_) => TypeDecl::ARRAY_MASK,
            PhpValue::Object(_) => TypeDecl::OBJECT_MASK,
            // No type declaration names resources: only `mixed` takes one.
            PhpValue::Resource(_) => TypeDecl::MIXED_FLAG,
            PhpValue::Reference(_) => unreachable!("references are resolved first"),
        };
        if type_mask & exact_bit != 0 {
            return Ok(Some(php_value));
        }
        if let PhpValue::Object(object_handle) = &php_value
            && self.check_object_type(type_decl, object_handle, type_scope)
        {
            return Ok(Some(php_value));
        }
        let mut running_frame = running_frame;
        if type_mask & TypeDecl::CALLABLE_MASK != 0 {
            if running_frame.is_some() || !self.frame_items.is_empty() {
                self.autoload_callable_class(running_frame.as_deref_mut(), &php_value)?;
            }
            if self.check_callable_value(&php_value) {
                return Ok(Some(php_value));
            }
        }
        if is_strict {
            // The one conversion strict mode makes.
            return Ok(match php_value {
                PhpValue::Int(int_value) if type_mask & TypeDecl::FLOAT_MASK != 0 => {
                    Some(PhpValue::Float(int_value as f64))
                }
                _ => None,
            });
        }
        if matches!(php_value, PhpValue::Null | PhpValue::Resource(_)) {
            return Ok(None);
        }
        self.coerce_weak_scalar(running_frame, type_mask, php_value)
    }

    /// php-src's `zend_verify_weak_scalar_type_hint`.
    fn coerce_weak_scalar(
        &mut self,
        running_frame: Option<&mut CallFrame>,
        type_mask: u32,
        php_value: PhpValue,
    ) -> Result<Option<PhpValue>, RaisedError> {
        if type_mask & TypeDecl::INT_MASK != 0 {
            if type_mask & TypeDecl::FLOAT_MASK != 0
                && let PhpValue::String(string_value) = &php_value
            {
                // int|float: the string's own kind of number.
                if let Some(numeric_parse) =
                    parse_numeric_string(string_value.get_byte_slice(), false)
                {
                    return Ok(Some(match numeric_parse.numeric_value {
                        NumericValue::Int(int_value) => PhpValue::Int(int_value),
                        NumericValue::Float(float_value) => PhpValue::Float(float_value),
                    }));
                }
            } else if let Some(int_value) = self.convert_weak_int(&php_value) {
                return Ok(Some(PhpValue::Int(int_value)));
            }
        }
        if type_mask & TypeDecl::FLOAT_MASK != 0 {
            let float_value = match &php_value {
                PhpValue::Int(int_value) => Some(*int_value as f64),
                PhpValue::Bool(bool_value) => Some(f64::from(u8::from(*bool_value))),
                PhpValue::String(string_value) => {
                    parse_numeric_string(string_value.get_byte_slice(), false).map(
                        |numeric_parse| match numeric_parse.numeric_value {
                            NumericValue::Int(int_value) => int_value as f64,
                            NumericValue::Float(float_value) => float_value,
                        },
                    )
                }
                _ => None,
            };
            if let Some(float_value) = float_value {
                return Ok(Some(PhpValue::Float(float_value)));
            }
        }
        if type_mask & TypeDecl::STRING_MASK != 0 {
            let string_value = match &php_value {
                PhpValue::Int(int_value) => Some(PhpString::from(int_value.to_string())),
                PhpValue::Float(float_value) => Some(PhpString::from(convert_float_to_string(
                    *float_value,
                    &self.vm_setting.runtime_setting,
                    &mut self.diagnostic_items,
                ))),
                PhpValue::Bool(bool_value) => {
                    Some(PhpString::from(if *bool_value { "1" } else { "" }))
                }
                PhpValue::Object(object_handle) => {
                    self.convert_object_to_string(running_frame, object_handle)?
                }
                _ => None,
            };
            if let Some(string_value) = string_value {
                return Ok(Some(PhpValue::String(string_value)));
            }
        }
        if type_mask & TypeDecl::BOOL_MASK == TypeDecl::BOOL_MASK {
            let bool_value = match &php_value {
                PhpValue::Int(int_value) => Some(*int_value != 0),
                PhpValue::Float(float_value) => {
                    if float_value.is_nan() {
                        self.diagnostic_items
                            .push(RuntimeDiagnostic::create_warning(
                                "unexpected NAN value was coerced to bool",
                            ));
                    }
                    Some(*float_value != 0.0)
                }
                PhpValue::String(string_value) => {
                    let string_bytes = string_value.get_byte_slice();
                    Some(!(string_bytes.is_empty() || string_bytes == b"0"))
                }
                _ => None,
            };
            if let Some(bool_value) = bool_value {
                return Ok(Some(PhpValue::Bool(bool_value)));
            }
        }
        Ok(None)
    }

    /// php-src's `zend_parse_arg_long_weak`: a float that fits (with a
    /// deprecation when it has a fraction), a numeric string, or a bool.
    fn convert_weak_int(&mut self, php_value: &PhpValue) -> Option<i64> {
        let convert_float = |runner: &mut Self, float_value: f64, source_text: Option<&str>| {
            if float_value.is_nan() || !check_float_fits_int(float_value) {
                return None;
            }
            if float_value.fract() != 0.0 {
                let message_text = match source_text {
                    Some(source_text) => format!(
                        "Implicit conversion from float-string \"{source_text}\" to int loses precision"
                    ),
                    None => format!(
                        "Implicit conversion from float {} to int loses precision",
                        format_precise_float(float_value)
                    ),
                };
                runner
                    .diagnostic_items
                    .push(RuntimeDiagnostic::create_deprecation(message_text));
            }
            Some(float_value as i64)
        };
        match php_value {
            PhpValue::Bool(bool_value) => Some(i64::from(*bool_value)),
            PhpValue::Float(float_value) => convert_float(self, *float_value, None),
            PhpValue::String(string_value) => {
                let numeric_parse = parse_numeric_string(string_value.get_byte_slice(), false)?;
                match numeric_parse.numeric_value {
                    NumericValue::Int(int_value) => Some(int_value),
                    NumericValue::Float(float_value) => convert_float(
                        self,
                        float_value,
                        Some(&string_value.convert_to_lossy_text()),
                    ),
                }
            }
            _ => None,
        }
    }

    /// Whether an object fits the class part of a type.
    fn check_object_type(
        &self,
        type_decl: &TypeDecl,
        object_handle: &ObjectHandle,
        type_scope: &TypeScope,
    ) -> bool {
        let object_class = self.get_object_class(object_handle);
        if type_decl.type_mask & TypeDecl::STATIC_MASK != 0
            && let Some(static_class) = &type_scope.static_class
            && object_class.is_subclass_of(static_class)
        {
            return true;
        }
        let is_instance_of = |class_name: &[u8]| {
            self.resolve_type_class(class_name, type_scope)
                .is_some_and(|type_class| object_class.is_subclass_of(&type_class))
        };
        type_decl
            .class_items
            .iter()
            .any(|class_item| match class_item {
                ClassTypeItem::Named(class_name) => is_instance_of(class_name),
                ClassTypeItem::Intersection(name_items) => name_items
                    .iter()
                    .all(|class_name| is_instance_of(class_name)),
            })
    }

    /// The class a name in a type stands for, if it is declared.
    fn resolve_type_class(
        &self,
        class_name: &[u8],
        type_scope: &TypeScope,
    ) -> Option<Rc<RuntimeClass>> {
        match class_name {
            b"self" => type_scope.self_class.clone(),
            b"parent" => type_scope
                .self_class
                .as_ref()
                .and_then(|self_class| self_class.parent_class.clone()),
            _ => self.find_class(class_name),
        }
    }

    /// `callable`: what a call could be made with.
    pub(super) fn check_callable_value(&self, php_value: &PhpValue) -> bool {
        match php_value {
            PhpValue::Object(object_handle) => {
                read_closure_data(object_handle).is_some()
                    || self
                        .get_object_class(object_handle)
                        .method_map
                        .contains_key(&b"__invoke"[..])
            }
            PhpValue::String(callable_name) => {
                let name_bytes = callable_name.get_byte_slice();
                match name_bytes
                    .windows(2)
                    .position(|name_pair| name_pair == b"::")
                {
                    Some(split_index) => {
                        self.find_class(&name_bytes[..split_index])
                            .is_some_and(|runtime_class| {
                                runtime_class.method_map.contains_key(
                                    &name_bytes[split_index + 2..].to_ascii_lowercase(),
                                )
                            })
                    }
                    None => {
                        let function_name = name_bytes.strip_prefix(b"\\").unwrap_or(name_bytes);
                        self.find_call_target(function_name).is_some()
                    }
                }
            }
            PhpValue::Array(callable_array) if callable_array.get_length() == 2 => {
                let (Some(target_value), Some(PhpValue::String(method_name))) = (
                    callable_array
                        .get_value(&ArrayKey::Int(0))
                        .map(PhpValue::resolve_reference),
                    callable_array
                        .get_value(&ArrayKey::Int(1))
                        .map(PhpValue::resolve_reference),
                ) else {
                    return false;
                };
                let lower_method = method_name.get_byte_slice().to_ascii_lowercase();
                let target_class = match &target_value {
                    PhpValue::Object(object_handle) => {
                        // A method the object adds (a PDO driver's).
                        if super::native_extension::has_driver_method(object_handle, &lower_method)
                        {
                            return true;
                        }
                        Some(self.get_object_class(object_handle))
                    }
                    PhpValue::String(class_name) => self.find_class(class_name.get_byte_slice()),
                    _ => None,
                };
                target_class.is_some_and(|target_class| {
                    target_class.method_map.contains_key(&lower_method)
                        || target_class.magic_method_set.call_method.is_some()
                })
            }
            _ => false,
        }
    }

    /// [`Self::check_callable_value`] as code in `scope_class` sees it
    /// (php-src's `zend_is_callable()` with the calling scope): a method it
    /// can't see is callable only through `__call()` or `__callStatic()`.
    pub(super) fn check_callable_in_scope(
        &self,
        php_value: &PhpValue,
        scope_class: Option<&Rc<RuntimeClass>>,
    ) -> bool {
        if !self.check_callable_value(php_value) {
            return false;
        }
        let (target_class, method_name) = match php_value {
            PhpValue::String(callable_name) => {
                let name_bytes = callable_name.get_byte_slice();
                let Some(split_index) = name_bytes
                    .windows(2)
                    .position(|name_pair| name_pair == b"::")
                else {
                    return true;
                };
                (
                    self.find_class(&name_bytes[..split_index]),
                    name_bytes[split_index + 2..].to_vec(),
                )
            }
            PhpValue::Array(callable_array) => {
                let target_class = match callable_array
                    .get_value(&ArrayKey::Int(0))
                    .map(PhpValue::resolve_reference)
                {
                    Some(PhpValue::Object(object_handle)) => {
                        Some(self.get_object_class(&object_handle))
                    }
                    Some(PhpValue::String(class_name)) => {
                        self.find_class(class_name.get_byte_slice())
                    }
                    _ => None,
                };
                let method_name = match callable_array
                    .get_value(&ArrayKey::Int(1))
                    .map(PhpValue::resolve_reference)
                {
                    Some(PhpValue::String(method_name)) => method_name.get_byte_slice().to_vec(),
                    _ => return true,
                };
                (target_class, method_name)
            }
            _ => return true,
        };
        let Some(target_class) = target_class else {
            return true;
        };
        // `parent::method` and other relative names are checked as
        // before.
        if method_name.contains(&b':') {
            return true;
        }
        match target_class
            .method_map
            .get(&method_name.to_ascii_lowercase())
        {
            Some(runtime_method) => {
                self.is_method_visible(runtime_method, scope_class)
                    || target_class.magic_method_set.call_method.is_some()
                    || target_class.magic_method_set.call_static_method.is_some()
            }
            None => true,
        }
    }

    /// Why a callable to a method the scope can't see is refused:
    /// "cannot access private method A::m()".
    pub(super) fn describe_hidden_callable(&self, php_value: &PhpValue) -> String {
        let (target_class, method_name) = match php_value {
            PhpValue::Array(callable_array) => (
                match callable_array
                    .get_value(&ArrayKey::Int(0))
                    .map(PhpValue::resolve_reference)
                {
                    Some(PhpValue::Object(object_handle)) => {
                        Some(self.get_object_class(&object_handle))
                    }
                    Some(PhpValue::String(class_name)) => {
                        self.find_class(class_name.get_byte_slice())
                    }
                    _ => None,
                },
                match callable_array
                    .get_value(&ArrayKey::Int(1))
                    .map(PhpValue::resolve_reference)
                {
                    Some(PhpValue::String(method_name)) => method_name.get_byte_slice().to_vec(),
                    _ => Vec::new(),
                },
            ),
            PhpValue::String(callable_name) => {
                let name_bytes = callable_name.get_byte_slice();
                match name_bytes
                    .windows(2)
                    .position(|name_pair| name_pair == b"::")
                {
                    Some(split_index) => (
                        self.find_class(&name_bytes[..split_index]),
                        name_bytes[split_index + 2..].to_vec(),
                    ),
                    None => (None, Vec::new()),
                }
            }
            _ => (None, Vec::new()),
        };
        let runtime_method = target_class.as_ref().and_then(|target_class| {
            target_class
                .method_map
                .get(&method_name.to_ascii_lowercase())
                .cloned()
        });
        match runtime_method {
            Some(runtime_method) => format!(
                "cannot access {} method {}::{}()",
                super::class_registry::get_visibility_word(runtime_method.visibility),
                runtime_method.declaring_class_name.convert_to_lossy_text(),
                runtime_method.method_name.convert_to_lossy_text()
            ),
            None => "no array or string given".to_string(),
        }
    }

    /// An object passed where a string is wanted (weak mode): its
    /// `__toString()`, or `None` without one.
    pub(super) fn convert_object_to_string(
        &mut self,
        running_frame: Option<&mut CallFrame>,
        object_handle: &ObjectHandle,
    ) -> Result<Option<PhpString>, RaisedError> {
        let object_class = self.get_object_class(object_handle);
        let Some(to_string_method) = object_class.magic_method_set.to_string_method.clone() else {
            return Ok(None);
        };
        if let MethodBody::Builtin(_) = to_string_method.method_body {
            // An exception's built-in `__toString()`.
            return Ok(Some(PhpString::from(
                self.format_exception_text(object_handle).as_str(),
            )));
        }
        let pending_call = self.make_method_call(
            &to_string_method,
            Some(object_handle.clone()),
            object_class,
            Vec::new(),
        );
        let call_line = self.find_current_line();
        match self.run_nested_call(running_frame, pending_call, call_line)? {
            PhpValue::String(text_value) => Ok(Some(text_value)),
            _ => Ok(None),
        }
    }

    /// A type as PHP's messages write it, with `self` and `parent`
    /// resolved in `type_scope`.
    pub(super) fn format_type_text(&self, type_decl: &TypeDecl, type_scope: &TypeScope) -> String {
        // `static` is written as the class it stands for, when known.
        if type_decl.type_mask & TypeDecl::STATIC_MASK != 0
            && let Some(static_class) = &type_scope.static_class
        {
            let mut resolved_type = type_decl.clone();
            resolved_type.type_mask &= !TypeDecl::STATIC_MASK;
            resolved_type.class_items.insert(
                0,
                ClassTypeItem::Named(static_class.class_name.get_byte_slice().into()),
            );
            return self.format_type_text(&resolved_type, type_scope);
        }
        type_decl.format_type(&|class_name| match class_name {
            b"self" | b"parent" => self
                .resolve_type_class(class_name, type_scope)
                .map(|type_class| type_class.get_name_text())
                .unwrap_or_else(|| String::from_utf8_lossy(class_name).into_owned()),
            _ => get_display_class_name(&PhpString::from(class_name)),
        })
    }

    /// What `var_dump` shows instead of an object's properties: a
    /// closure's or a generator's details, or `__debugInfo()`'s array.
    pub(super) fn describe_dumped_object(
        &mut self,
        object_handle: &ObjectHandle,
        mut caller_frame: Option<&mut CallFrame>,
        call_line: u32,
    ) -> Result<Option<nphp_runtime::PhpArray>, RaisedError> {
        if let Some(described_array) = self
            .describe_closure(object_handle)
            .or_else(|| Self::describe_generator(object_handle))
        {
            return Ok(Some(described_array));
        }
        if let Some(property_handler) = nphp_ext_api::find_property_handler(object_handle) {
            let debug_result =
                self.run_property_hook(caller_frame.as_deref_mut(), |native_context| {
                    (property_handler.collect_debug_items)(native_context, object_handle).map(Ok)
                });
            match debug_result {
                Some(Ok(debug_items)) => {
                    let mut debug_array = if property_handler.replaces_shown_properties {
                        nphp_runtime::PhpArray::create_empty()
                    } else {
                        object_handle.get_shown_property_table()
                    };
                    for (debug_key, debug_value) in debug_items {
                        debug_array.set_value(debug_key, debug_value);
                    }
                    return Ok(Some(debug_array));
                }
                Some(Err(raised_error)) => return Err(raised_error),
                None => {}
            }
        }
        let object_class = self.get_object_class(object_handle);
        let Some(debug_method) = object_class.method_map.get(&b"__debuginfo"[..]).cloned() else {
            return Ok(None);
        };
        let pending_call = self.make_method_call(
            &debug_method,
            Some(object_handle.clone()),
            object_class,
            Vec::new(),
        );
        match self.run_nested_call(caller_frame, pending_call, call_line)? {
            PhpValue::Array(debug_array) => Ok(Some(debug_array)),
            PhpValue::Null => Ok(Some(nphp_runtime::PhpArray::create_empty())),
            _ => {
                let unit_path = self.active_unit_path.clone();
                Err(RaisedError::from_stop(super::RunStop::Fatal(
                    "__debuginfo() must return an array".to_string(),
                    call_line,
                    "#0 {main}".to_string(),
                    unit_path,
                )))
            }
        }
    }

    /// What `var_dump` shows for an uninitialized typed property:
    /// `uninitialized(int)` (empty for an untyped one).
    pub(super) fn describe_property_type(
        &self,
        object_handle: &ObjectHandle,
        table_key: &PhpString,
    ) -> String {
        let object_class = self.get_object_class(object_handle);
        let Some(runtime_property) = object_class
            .layout_items
            .iter()
            .find(|runtime_property| runtime_property.table_key == *table_key)
        else {
            return "mixed".to_string();
        };
        let declaring_class =
            self.class_items[runtime_property.declaring_class_id as usize].clone();
        let type_scope = TypeScope {
            self_class: Some(declaring_class),
            static_class: Some(object_class.clone()),
        };
        match &runtime_property.property_type {
            Some(property_type) => self.format_type_text(property_type, &type_scope),
            // Only a lazy object's untyped property is uninitialized:
            // `var_dump` leaves it out.
            None => String::new(),
        }
    }
}

/// A float as PHP writes it in "Implicit conversion" messages
/// (`precision` -1, so `1.5`, `1.0E+20`).
fn format_precise_float(float_value: f64) -> String {
    nphp_runtime::float_format::format_float(float_value, -1)
}

impl ScriptRunner<'_> {
    /// Checks (and in weak mode converts) the arguments bound in a new
    /// frame against the parameter types. Returns the `TypeError` to raise
    /// inside the callee, with its line, when one doesn't fit.
    pub(super) fn check_argument_types(
        &mut self,
        mut caller_frame: Option<&mut CallFrame>,
        callee_frame: &mut CallFrame,
        argument_check: &ArgumentCheck<'_>,
    ) -> Result<Option<(RaisedError, u32)>, RaisedError> {
        let function_handle = callee_frame.function_handle.clone();
        let compiled_function = function_handle.get_function();
        // A built-in function's warnings point at the line that called it.
        let is_internal = compiled_function.is_internal;
        let mut slow_context: Option<(TypeScope, Rc<str>)> = None;
        for (parameter_position, parameter_info) in
            compiled_function.parameter_items.iter().enumerate()
        {
            let Some(parameter_type) = &parameter_info.parameter_type else {
                continue;
            };
            if !callee_frame.passed_parameter_items[parameter_position] {
                continue;
            }
            let slot_index = parameter_info.variable_slot as usize;
            // A value of a type the parameter names exactly (a string for
            // `string`, an array for `?array`) needs no check or
            // conversion.
            if !parameter_info.is_variadic
                && let Some(slot_value) = &callee_frame.variable_slot_items[slot_index]
                && is_exactly_accepted(parameter_type, slot_value)
            {
                continue;
            }
            let (type_scope, message_path) = slow_context.get_or_insert_with(|| {
                (
                    TypeScope::from_frame(callee_frame),
                    if is_internal {
                        callee_frame.call_path.clone()
                    } else {
                        function_handle.unit_path.clone()
                    },
                )
            });
            let (type_scope, message_path) = (&*type_scope, message_path.clone());
            // The values to check: the argument, or each one a variadic
            // parameter collected (with its argument number).
            // Most parameters hold one value: no list is built for them.
            let value_items: CheckedValueList = match &callee_frame.variable_slot_items[slot_index]
            {
                Some(PhpValue::Array(variadic_array)) if parameter_info.is_variadic => {
                    CheckedValueList::Many(
                        variadic_array
                            .iterate_entry_items()
                            .map(|(array_key, element_value)| {
                                (Some(array_key), element_value.clone())
                            })
                            .collect::<Vec<_>>()
                            .into_iter(),
                    )
                }
                Some(slot_value) => CheckedValueList::One(Some((None, slot_value.clone()))),
                None => continue,
            };
            for (element_index, (array_key, slot_value)) in value_items.into_iter().enumerate() {
                let checked_value = slot_value.resolve_reference();
                let message_line = if is_internal {
                    argument_check.call_line
                } else {
                    parameter_info.line_number
                };
                let coerced_value = if is_internal
                    && !argument_check.is_strict
                    && matches!(checked_value, PhpValue::Null)
                    && !parameter_type.allows_null()
                    && let Some(null_value) = convert_internal_null(parameter_type)
                {
                    // A built-in function still takes null for a scalar
                    // parameter in weak mode, deprecated since PHP 8.1.
                    self.diagnostic_items.push(
                        nphp_runtime::RuntimeDiagnostic::create_deprecation(format!(
                            "{}(): Passing null to parameter #{} (${}) of type {} is deprecated",
                            (argument_check.make_function_label)(),
                            parameter_position + element_index + 1,
                            String::from_utf8_lossy(&parameter_info.parameter_name),
                            self.format_type_text(parameter_type, type_scope)
                        )),
                    );
                    Some(null_value)
                } else {
                    self.coerce_to_type(
                        caller_frame.as_deref_mut(),
                        parameter_type,
                        checked_value.clone(),
                        type_scope,
                        argument_check.is_strict,
                    )?
                };
                self.flush_callee_diagnostics(
                    caller_frame.as_deref_mut(),
                    &message_path,
                    message_line,
                )?;
                let Some(coerced_value) = coerced_value else {
                    let argument_label = if parameter_info.is_variadic {
                        format!("#{}", parameter_position + element_index + 1)
                    } else {
                        format!(
                            "#{} (${})",
                            parameter_position + 1,
                            String::from_utf8_lossy(&parameter_info.parameter_name)
                        )
                    };
                    // A built-in function's plain `callable` parameter is
                    // php-src's `Z_PARAM_FUNC`, which says why the value
                    // can't be called.
                    let is_callback_parameter = is_internal
                        && parameter_type.class_items.is_empty()
                        && parameter_type.type_mask & !TypeDecl::NULL_MASK
                            == TypeDecl::CALLABLE_MASK;
                    let mut error_message = if is_callback_parameter {
                        format!(
                            "{}(): Argument {argument_label} must be a valid callback{}, {}",
                            (argument_check.make_function_label)(),
                            if parameter_type.allows_null() {
                                " or null"
                            } else {
                                ""
                            },
                            super::engine_function::describe_invalid_callback(&checked_value),
                        )
                    } else {
                        format!(
                            "{}(): Argument {argument_label} must be of type {}, {} given",
                            (argument_check.make_function_label)(),
                            self.format_type_text(parameter_type, type_scope),
                            super::object_operation::describe_value_type(&checked_value),
                        )
                    };
                    if !is_internal {
                        error_message.push_str(&format!(
                            ", called in {} on line {}",
                            argument_check.caller_path, argument_check.call_line
                        ));
                    }
                    return Ok(Some((
                        RaisedError::from(ThrownError::create_error("TypeError", error_message)),
                        parameter_info.line_number,
                    )));
                };
                if std::mem::discriminant(&coerced_value) == std::mem::discriminant(&checked_value)
                {
                    continue;
                }
                match (&slot_value, array_key) {
                    (PhpValue::Reference(php_reference), _) => {
                        php_reference.set_value(coerced_value)
                    }
                    (_, Some(array_key)) => {
                        if let Some(PhpValue::Array(variadic_array)) =
                            &mut callee_frame.variable_slot_items[slot_index]
                        {
                            variadic_array.set_value(array_key, coerced_value);
                        }
                    }
                    (_, None) => {
                        callee_frame.variable_slot_items[slot_index] = Some(coerced_value);
                    }
                }
            }
        }
        Ok(None)
    }

    /// Checks a function's return value against its return type (`None`:
    /// the function ended without `return`). Returns the value, converted
    /// in weak mode.
    pub(super) fn check_return_type(
        &mut self,
        current_frame: &mut CallFrame,
        return_value: Option<PhpValue>,
    ) -> Result<PhpValue, RaisedError> {
        let function_handle = current_frame.function_handle.clone();
        let compiled_function = function_handle.get_function();
        let Some(return_type) = &compiled_function.return_type else {
            return Ok(return_value.unwrap_or_default());
        };
        // A generator's `return` gives `getReturn()`'s value; a tentative
        // return type isn't enforced.
        if compiled_function.is_generator || compiled_function.has_tentative_return_type {
            return Ok(return_value.unwrap_or_default());
        }
        if return_type.type_mask == TypeDecl::VOID_MASK {
            return Ok(PhpValue::Null);
        }
        // A value of a type the declaration names exactly needs no check
        // or conversion (and no label for a message).
        let checked_value = return_value.as_ref().map(PhpValue::resolve_reference);
        if let Some(checked_value) = &checked_value
            && is_exactly_accepted(return_type, checked_value)
        {
            return Ok(checked_value.clone());
        }
        let make_type_error = |error_message: String| -> RaisedError {
            ThrownError::create_error("TypeError", error_message).into()
        };
        if return_type.type_mask == TypeDecl::NEVER_MASK {
            return Err(make_type_error(format!(
                "{}(): never-returning function must not implicitly return",
                get_frame_label(current_frame)
            )));
        }
        let type_scope = TypeScope::from_frame(current_frame);
        let Some(checked_value) = checked_value else {
            return Err(make_type_error(format!(
                "{}(): Return value must be of type {}, none returned",
                get_frame_label(current_frame),
                self.format_type_text(return_type, &type_scope)
            )));
        };
        match self.coerce_to_type(
            Some(current_frame),
            return_type,
            checked_value.clone(),
            &type_scope,
            compiled_function.is_strict,
        )? {
            Some(coerced_value) => Ok(coerced_value),
            None => Err(make_type_error(format!(
                "{}(): Return value must be of type {}, {} returned",
                get_frame_label(current_frame),
                self.format_type_text(return_type, &type_scope),
                super::object_operation::describe_value_type(&checked_value)
            ))),
        }
    }

    /// Reports the warnings of an argument check from inside the callee.
    /// An exception the error handler throws (PHPUnit turns "Passing null
    /// to parameter" deprecations into exceptions) stops the call, as it
    /// does in php-src's parameter parsing.
    fn flush_callee_diagnostics(
        &mut self,
        caller_frame: Option<&mut CallFrame>,
        unit_path: &Rc<str>,
        line_number: u32,
    ) -> Result<(), RaisedError> {
        if self.diagnostic_items.is_empty() {
            return Ok(());
        }
        let saved_path = std::mem::replace(&mut self.active_unit_path, unit_path.clone());
        let flush_result = self.flush_diagnostic_items(line_number, caller_frame);
        self.active_unit_path = saved_path;
        flush_result
    }
}

/// What null becomes for a built-in function's scalar parameter in weak
/// mode; `None` for a type without a scalar.
fn convert_internal_null(parameter_type: &TypeDecl) -> Option<PhpValue> {
    let type_mask = parameter_type.type_mask;
    if type_mask & TypeDecl::INT_MASK != 0 {
        Some(PhpValue::Int(0))
    } else if type_mask & TypeDecl::FLOAT_MASK != 0 {
        Some(PhpValue::Float(0.0))
    } else if type_mask & TypeDecl::STRING_MASK != 0 {
        Some(PhpValue::String(PhpString::create_empty()))
    } else if type_mask & TypeDecl::BOOL_MASK == TypeDecl::BOOL_MASK {
        Some(PhpValue::Bool(false))
    } else {
        None
    }
}

/// What [`ScriptRunner::check_argument_types`] needs for its message.
pub(super) struct ArgumentCheck<'check> {
    /// The function's label in messages ("Class::method"), built only
    /// when a message needs it.
    pub(super) make_function_label: &'check dyn Fn() -> String,
    pub(super) caller_path: &'check str,
    pub(super) call_line: u32,
    /// The calling code's file has `declare(strict_types=1)`.
    pub(super) is_strict: bool,
}

/// A running function's name for messages: `f`, `A::m`, or a closure's
/// `{closure:/path/file.php:3}`.
pub(super) fn get_frame_label(call_frame: &CallFrame) -> String {
    if let Some(closure_label) = &call_frame.closure_label {
        return closure_label.to_string();
    }
    let function_name =
        String::from_utf8_lossy(&call_frame.function_handle.get_function().function_name)
            .into_owned();
    match &call_frame.scope_class {
        Some(scope_class) => format!("{}::{function_name}", scope_class.get_name_text()),
        None => function_name,
    }
}

impl ScriptRunner<'_> {
    /// The checks on writing a declared property (`$o->p = v`): who may
    /// write it (`private(set)`, readonly) and its type. Returns the value
    /// to store, converted in weak mode.
    pub(super) fn check_property_write(
        &mut self,
        current_frame: &mut CallFrame,
        runtime_property: &RuntimeProperty,
        object_handle: &ObjectHandle,
        new_value: PhpValue,
    ) -> Result<PhpValue, RaisedError> {
        if runtime_property.property_type.is_none() && runtime_property.set_visibility.is_none() {
            return Ok(new_value);
        }
        let make_error = |error_message: String| -> RaisedError {
            ThrownError::create_error("Error", error_message).into()
        };
        // Built only for a message.
        let make_property_text = || {
            format!(
                "{}::${}",
                get_display_class_name(&runtime_property.declaring_class_name),
                runtime_property.property_name.convert_to_lossy_text()
            )
        };
        if runtime_property.is_readonly {
            let is_initialized = object_handle
                .read_property(&runtime_property.table_key)
                .is_some_and(|property_value| !matches!(property_value, PhpValue::Uninitialized));
            let is_cloning = self
                .cloning_object_set
                .contains(&object_handle.get_object_id());
            if is_initialized && !is_cloning {
                return Err(make_error(format!(
                    "Cannot modify readonly property {}",
                    make_property_text()
                )));
            }
        }
        if let Some(set_visibility) = runtime_property.set_visibility
            && !self.check_set_visible(runtime_property, set_visibility, current_frame)
        {
            let property_text = make_property_text();
            let scope_text = match &current_frame.scope_class {
                Some(scope_class) => format!("scope {}", scope_class.get_name_text()),
                None => "global scope".to_string(),
            };
            return Err(make_error(format!(
                "Cannot modify {}(set) {}property {property_text} from {scope_text}",
                get_visibility_word(set_visibility),
                if runtime_property.is_readonly {
                    "readonly "
                } else {
                    ""
                }
            )));
        }
        let Some(property_type) = &runtime_property.property_type else {
            return Ok(new_value);
        };
        let checked_value = new_value.resolve_reference();
        if is_exactly_accepted(property_type, &checked_value) {
            return Ok(checked_value);
        }
        let type_scope = TypeScope {
            self_class: Some(
                self.class_items[runtime_property.declaring_class_id as usize].clone(),
            ),
            static_class: Some(self.get_object_class(object_handle)),
        };
        let is_strict = current_frame.function_handle.get_function().is_strict;
        match self.coerce_to_type(
            Some(current_frame),
            property_type,
            checked_value.clone(),
            &type_scope,
            is_strict,
        )? {
            Some(coerced_value) => Ok(coerced_value),
            None => {
                let property_text = make_property_text();
                let type_text = self.format_type_text(property_type, &type_scope);
                let error_message = match (self.property_step_word.take(), &checked_value) {
                    (Some(step_word), PhpValue::Float(_)) => format!(
                        "Cannot {step_word} property {property_text} of type {type_text} past its {} value",
                        if step_word == "increment" {
                            "maximal"
                        } else {
                            "minimal"
                        }
                    ),
                    _ => format!(
                        "Cannot assign {} to property {property_text} of type {type_text}",
                        super::object_operation::describe_value_type(&checked_value)
                    ),
                };
                Err(ThrownError::create_error("TypeError", error_message).into())
            }
        }
    }

    /// Whether the running code may write a property with this set
    /// visibility.
    fn check_set_visible(
        &self,
        runtime_property: &RuntimeProperty,
        set_visibility: MemberVisibility,
        current_frame: &CallFrame,
    ) -> bool {
        let scope_class = current_frame.scope_class.as_ref();
        match set_visibility {
            MemberVisibility::Public => true,
            MemberVisibility::Private => scope_class.is_some_and(|scope_class| {
                scope_class.class_id == runtime_property.declaring_class_id
            }),
            MemberVisibility::Protected => scope_class.is_some_and(|scope_class| {
                let root_class = &self.class_items[runtime_property.root_class_id as usize];
                scope_class.is_subclass_of(root_class) || root_class.is_subclass_of(scope_class)
            }),
        }
    }

    /// "Typed property A::$x must not be accessed before initialization".
    pub(super) fn make_uninitialized_error(runtime_property: &RuntimeProperty) -> RaisedError {
        ThrownError::create_error(
            "Error",
            format!(
                "Typed property {}::${} must not be accessed before initialization",
                get_display_class_name(&runtime_property.declaring_class_name),
                runtime_property.property_name.convert_to_lossy_text()
            ),
        )
        .into()
    }

    /// The error for changing a readonly property through a path
    /// (`$o->p[] = 1`, `$o->p .= 'x'`, `$r = &$o->p`), if it is one.
    pub(super) fn check_readonly_path(
        &self,
        runtime_property: &RuntimeProperty,
        object_handle: &ObjectHandle,
        has_dimension: bool,
    ) -> Option<RaisedError> {
        if !runtime_property.is_readonly
            || self
                .cloning_object_set
                .contains(&object_handle.get_object_id())
        {
            return None;
        }
        let is_initialized = object_handle
            .read_property(&runtime_property.table_key)
            .is_some_and(|property_value| !matches!(property_value, PhpValue::Uninitialized));
        if !is_initialized && !has_dimension {
            return None;
        }
        let property_text = format!(
            "{}::${}",
            get_display_class_name(&runtime_property.declaring_class_name),
            runtime_property.property_name.convert_to_lossy_text()
        );
        Some(
            ThrownError::create_error(
                "Error",
                if has_dimension || is_initialized {
                    format!("Cannot indirectly modify readonly property {property_text}")
                } else {
                    format!("Cannot modify readonly property {property_text}")
                },
            )
            .into(),
        )
    }
}

impl ScriptRunner<'_> {
    /// `A::$x = v` on a typed static property: the value converted to its
    /// type (weak mode), or the `TypeError`.
    pub(super) fn check_static_property_write(
        &mut self,
        current_frame: &mut CallFrame,
        static_property: &RuntimeStaticProperty,
        property_name: &[u8],
        new_value: PhpValue,
    ) -> Result<PhpValue, RaisedError> {
        let Some(property_type) = &static_property.property_type else {
            return Ok(new_value);
        };
        let declaring_class = self.class_items[static_property.declaring_class_id as usize].clone();
        let type_scope = TypeScope {
            self_class: Some(declaring_class.clone()),
            static_class: Some(declaring_class),
        };
        let checked_value = new_value.resolve_reference();
        let is_strict = current_frame.function_handle.get_function().is_strict;
        match self.coerce_to_type(
            Some(current_frame),
            property_type,
            checked_value.clone(),
            &type_scope,
            is_strict,
        )? {
            Some(coerced_value) => Ok(coerced_value),
            None => Err(ThrownError::create_error(
                "TypeError",
                format!(
                    "Cannot assign {} to property {}::${} of type {}",
                    super::object_operation::describe_value_type(&checked_value),
                    get_display_class_name(&static_property.declaring_class_name),
                    String::from_utf8_lossy(property_name),
                    self.format_type_text(property_type, &type_scope)
                ),
            )
            .into()),
        }
    }

    /// php-src's `zend_handle_fetch_obj_flags()` for `$o->p[...] = v` and
    /// `A::$p[...] = v`: a typed property that holds nothing, null or false
    /// may become an array only when its type allows arrays.
    pub(super) fn check_array_auto_init(
        &self,
        property_type: Option<&TypeDecl>,
        current_value: &PhpValue,
        type_scope: &TypeScope,
        declaring_class_name: &PhpString,
        property_name: &[u8],
    ) -> Result<(), RaisedError> {
        let Some(property_type) = property_type else {
            return Ok(());
        };
        if property_type.type_mask & TypeDecl::ARRAY_MASK != 0
            || !matches!(
                current_value.resolve_reference(),
                PhpValue::Uninitialized | PhpValue::Null | PhpValue::Bool(false)
            )
        {
            return Ok(());
        }
        Err(ThrownError::create_error(
            "TypeError",
            format!(
                "Cannot auto-initialize an array inside property {}::${} of type {}",
                get_display_class_name(declaring_class_name),
                String::from_utf8_lossy(property_name),
                self.format_type_text(property_type, type_scope)
            ),
        )
        .into())
    }

    /// Reading a typed static property that has no value yet.
    pub(super) fn make_static_uninitialized_error(
        static_property: &RuntimeStaticProperty,
        property_name: &[u8],
    ) -> RaisedError {
        ThrownError::create_error(
            "Error",
            format!(
                "Typed static property {}::${} must not be accessed before initialization",
                get_display_class_name(&static_property.declaring_class_name),
                String::from_utf8_lossy(property_name)
            ),
        )
        .into()
    }
}

/// The values a parameter's type check goes through: one for most
/// parameters, each collected argument for a variadic one.
enum CheckedValueList {
    One(Option<(Option<ArrayKey>, PhpValue)>),
    Many(std::vec::IntoIter<(Option<ArrayKey>, PhpValue)>),
}

impl Iterator for CheckedValueList {
    type Item = (Option<ArrayKey>, PhpValue);

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            CheckedValueList::One(single_item) => single_item.take(),
            CheckedValueList::Many(value_iterator) => value_iterator.next(),
        }
    }
}

/// Whether a value is of a type `parameter_type` lists itself (no class
/// to look up, nothing to convert): `false` means the full check runs.
fn is_exactly_accepted(parameter_type: &TypeDecl, php_value: &PhpValue) -> bool {
    let value_bit = match php_value {
        PhpValue::Null => TypeDecl::NULL_MASK,
        PhpValue::Bool(true) => TypeDecl::TRUE_MASK,
        PhpValue::Bool(false) => TypeDecl::FALSE_MASK,
        PhpValue::Int(_) => TypeDecl::INT_MASK,
        PhpValue::Float(_) => TypeDecl::FLOAT_MASK,
        PhpValue::String(_) => TypeDecl::STRING_MASK,
        PhpValue::Array(_) => TypeDecl::ARRAY_MASK,
        _ => return false,
    };
    parameter_type.type_mask & value_bit != 0
}
