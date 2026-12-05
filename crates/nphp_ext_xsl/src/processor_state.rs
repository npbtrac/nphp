//! The Rust data of an `XSLTProcessor` (php-src's `xsl_object`), its
//! property handlers (the validated `$maxTemplateDepth` and
//! `$maxTemplateVars`) and the methods that only change that data:
//! parameters, security preferences and profiling.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use nphp_ext_api::nphp_runtime::php_object::HeldValue;
use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativePropertyHandler,
    NativeResult, ObjectHandle, ObjectPayload, PhpString, PhpValue,
};
use nphp_libxslt_sys as libxslt_sys;

use crate::php_callback::CallbackRegistry;

/// php-src's `XSL_SECPREF_DEFAULT`: no writing at all.
pub(crate) const SECURITY_PREFS_DEFAULT: i64 = 44;

/// A compiled stylesheet, freed with its document when dropped.
pub(crate) struct StylesheetHandle {
    pub stylesheet_pointer: *mut libxslt_sys::xsltStylesheet,
}

impl Drop for StylesheetHandle {
    fn drop(&mut self) {
        if !self.stylesheet_pointer.is_null() {
            // SAFETY: the stylesheet is owned here and freed once; no
            // transformation uses it (importStylesheet() refuses to
            // replace it during one).
            unsafe { libxslt_sys::xsltFreeStylesheet(self.stylesheet_pointer) };
        }
    }
}

/// php-src's `xsl_object`.
pub(crate) struct ProcessorState {
    pub stylesheet_handle: Option<StylesheetHandle>,
    /// Name (Clark notation with a namespace) => value, in insertion
    /// order.
    pub parameter_items: Vec<(Vec<u8>, PhpString)>,
    pub transform_depth: u32,
    /// Whether the stylesheet uses `xsl:key` (or `$cloneDocument` was
    /// set), so the document is copied before each transformation.
    pub has_keys: bool,
    pub security_prefs: i64,
    pub callback_registry: CallbackRegistry,
    pub profiling_path: Option<PhpString>,
}

impl Default for ProcessorState {
    fn default() -> Self {
        ProcessorState {
            stylesheet_handle: None,
            parameter_items: Vec::new(),
            transform_depth: 0,
            has_keys: false,
            security_prefs: SECURITY_PREFS_DEFAULT,
            callback_registry: CallbackRegistry::default(),
            profiling_path: None,
        }
    }
}

/// The payload of every `XSLTProcessor`.
#[derive(Default)]
pub(crate) struct ProcessorPayload {
    pub processor_state: RefCell<ProcessorState>,
}

impl ObjectPayload for ProcessorPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        self.processor_state
            .borrow_mut()
            .callback_registry
            .take_owned_values()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn visit_held_values(&self, value_visitor: &mut dyn FnMut(HeldValue<'_>)) -> bool {
        let Ok(processor_state) = self.processor_state.try_borrow() else {
            return false;
        };
        for held_value in processor_state.callback_registry.list_held_values() {
            value_visitor(HeldValue::Value(held_value));
        }
        true
    }

    fn is_uncloneable(&self) -> bool {
        true
    }

    fn get_property_handler(&self) -> Option<&'static (dyn std::any::Any + Send + Sync)> {
        Some(&PROCESSOR_PROPERTY_HANDLER)
    }
}

/// The payload of an `XSLTProcessor` object.
pub(crate) fn find_processor_payload(
    object_handle: &ObjectHandle,
) -> Option<Rc<dyn ObjectPayload>> {
    let payload_rc = object_handle.get_native_payload()?;
    payload_rc.as_any().downcast_ref::<ProcessorPayload>()?;
    Some(payload_rc)
}

/// Runs `state_update` on the processor's state; `None` for an object
/// that isn't an `XSLTProcessor`.
pub(crate) fn update_processor_state<ResultType>(
    object_handle: &ObjectHandle,
    state_update: impl FnOnce(&mut ProcessorState) -> ResultType,
) -> Option<ResultType> {
    let payload_rc = find_processor_payload(object_handle)?;
    let processor_payload = payload_rc.as_any().downcast_ref::<ProcessorPayload>()?;
    let mut state_guard = processor_payload.processor_state.borrow_mut();
    Some(state_update(&mut state_guard))
}

/// `$this`, an `XSLTProcessor`.
pub(crate) fn read_this_processor(
    native_context: &mut dyn NativeContext,
) -> Result<ObjectHandle, NativeError> {
    let this_object = native_context.get_this_object().ok_or_else(|| {
        NativeError::create_throw("Error", "Using $this when not in object context")
    })?;
    if find_processor_payload(&this_object).is_none() {
        return Err(NativeError::create_throw(
            "Error",
            format!("Couldn't fetch {}", this_object.get_display_class_name()),
        ));
    }
    Ok(this_object)
}

/// Reads a property of the processor as PHP code of `XSLTProcessor`
/// does (php-src's `zend_std_read_property()`).
pub(crate) fn read_processor_property(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    property_name: &str,
) -> NativeResult {
    native_context.get_engine_inspector().read_scoped_property(
        object_handle,
        b"XSLTProcessor",
        property_name.as_bytes(),
        false,
    )
}

// ---- property handlers ----

thread_local! {
    /// Set while a validated property is written through the engine, so
    /// the write handler lets that write through.
    static IS_WRITING_VALIDATED: Cell<bool> = const { Cell::new(false) };
}

static PROCESSOR_PROPERTY_HANDLER: NativePropertyHandler = NativePropertyHandler {
    write_property: write_validated_property,
    unset_property: unset_validated_property,
    read_property: read_validated_property,
    ..NativePropertyHandler::EMPTY_HANDLER
};

/// php-src's `xsl_is_validated_property()`.
fn is_validated_property(property_name: &PhpString) -> bool {
    matches!(
        property_name.get_byte_slice(),
        b"maxTemplateDepth" | b"maxTemplateVars"
    )
}

/// Writes the property through the engine (type checks and coercions
/// included), bypassing this handler.
fn write_through_engine(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    property_name: &PhpString,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    IS_WRITING_VALIDATED.with(|is_writing| is_writing.set(true));
    let write_result = native_context.get_engine_inspector().write_scoped_property(
        object_handle,
        b"XSLTProcessor",
        property_name.get_byte_slice(),
        new_value,
        false,
    );
    IS_WRITING_VALIDATED.with(|is_writing| is_writing.set(false));
    write_result
}

/// php-src's `xsl_objects_write_property_with_validation()`: the value
/// is checked after the engine's coercions, and the old one restored
/// when it is negative.
fn write_validated_property(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    property_name: &PhpString,
    new_value: PhpValue,
) -> Option<Result<(), NativeError>> {
    if !is_validated_property(property_name) || IS_WRITING_VALIDATED.with(Cell::get) {
        return None;
    }
    let old_value = object_handle.read_property(property_name);
    if let Err(native_error) =
        write_through_engine(native_context, object_handle, property_name, new_value)
    {
        return Some(Err(native_error));
    }
    let written_value = object_handle.read_property(property_name);
    if matches!(written_value, Some(PhpValue::Int(int_value)) if int_value < 0) {
        if let Some(old_value) = old_value {
            object_handle.write_property(property_name.clone(), old_value);
        }
        return Some(Err(NativeError::create_value_error(format!(
            "{}::${} must be greater than or equal to 0",
            object_handle.get_display_class_name(),
            property_name.convert_to_lossy_text()
        ))));
    }
    Some(Ok(()))
}

/// php-src's `xsl_objects_unset_property()`.
fn unset_validated_property(
    _native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    property_name: &PhpString,
) -> Option<Result<(), NativeError>> {
    if !is_validated_property(property_name) {
        return None;
    }
    Some(Err(NativeError::create_throw(
        "Error",
        format!(
            "Cannot unset {}::${}",
            object_handle.get_display_class_name(),
            property_name.convert_to_lossy_text()
        ),
    )))
}

/// php-src's `xsl_objects_get_property_ptr_ptr()` gives no pointer into
/// a validated property, so `$o->maxTemplateDepth++` and `+=` read and
/// write it as a whole (through [`write_validated_property`]): the value
/// is read here, which makes the engine do the same. An unset property
/// goes on as usual (its "must not be accessed before initialization").
fn read_validated_property(
    _native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    property_name: &PhpString,
) -> Option<NativeResult> {
    if !is_validated_property(property_name) {
        return None;
    }
    object_handle.read_property(property_name).map(Ok)
}

// ---- methods ----

/// A path argument (php-src's `Z_PARAM_PATH_STR`): no NUL bytes.
pub(crate) fn read_path_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    parameter_name: &str,
) -> Result<PhpString, NativeError> {
    let argument_text = native_context.read_string_argument(parameter_index);
    if argument_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            parameter_index + 1,
            parameter_name,
            "must not contain any null bytes",
        ));
    }
    Ok(argument_text)
}

/// php-src's `xsl_create_parameter_key()`: the name, in Clark notation
/// (`{namespace}name`) with a namespace.
fn create_parameter_key(
    native_context: &mut dyn NativeContext,
    argument_number: usize,
    namespace_text: &PhpString,
    parameter_name: &[u8],
) -> Result<Vec<u8>, NativeError> {
    let namespace_bytes = namespace_text.get_byte_slice();
    if namespace_bytes.is_empty() {
        return Ok(parameter_name.to_vec());
    }
    if parameter_name.first() == Some(&b'{') {
        return Err(native_context.create_argument_error(
            "ValueError",
            argument_number,
            "name",
            "must not use clark notation when argument #1 ($namespace) is not empty",
        ));
    }
    // php-src looks at the C string, which ends at a NUL byte.
    let name_end = parameter_name
        .iter()
        .position(|name_byte| *name_byte == 0)
        .unwrap_or(parameter_name.len());
    if parameter_name.first() != Some(&b':') && parameter_name[..name_end].contains(&b':') {
        return Err(native_context.create_argument_error(
            "ValueError",
            argument_number,
            "name",
            "must not be a QName when argument #1 ($namespace) is not empty",
        ));
    }
    let mut clark_name = Vec::with_capacity(namespace_bytes.len() + parameter_name.len() + 2);
    clark_name.push(b'{');
    clark_name.extend_from_slice(namespace_bytes);
    clark_name.push(b'}');
    clark_name.extend_from_slice(parameter_name);
    Ok(clark_name)
}

fn store_parameter(
    object_handle: &ObjectHandle,
    parameter_key: Vec<u8>,
    parameter_value: PhpString,
) {
    update_processor_state(object_handle, |processor_state| {
        match processor_state
            .parameter_items
            .iter_mut()
            .find(|(existing_key, _)| *existing_key == parameter_key)
        {
            Some((_, existing_value)) => *existing_value = parameter_value,
            None => processor_state
                .parameter_items
                .push((parameter_key, parameter_value)),
        }
    });
}

pub(crate) fn run_set_parameter(native_context: &mut dyn NativeContext) -> NativeResult {
    let namespace_text = read_path_argument(native_context, 0, "namespace")?;
    let name_value = native_context.read_argument(1).resolve_reference();
    let parameter_value = match native_context.read_argument(2).resolve_reference() {
        PhpValue::String(value_text) => {
            if value_text.get_byte_slice().contains(&0) {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    3,
                    "value",
                    "must not contain any null bytes",
                ));
            }
            Some(value_text)
        }
        _ => None,
    };
    let object_handle = read_this_processor(native_context)?;
    match name_value {
        PhpValue::Array(parameter_array) => {
            if parameter_value.is_some() {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    3,
                    "value",
                    "must be null when argument #2 ($name) is an array",
                ));
            }
            for (entry_key, entry_value) in parameter_array.iterate_entry_items() {
                let ArrayKey::String(key_text) = entry_key else {
                    return Err(native_context.create_argument_error(
                        "TypeError",
                        2,
                        "name",
                        "must contain only string keys",
                    ));
                };
                if key_text.get_byte_slice().contains(&0) {
                    return Err(native_context.create_argument_error(
                        "ValueError",
                        3,
                        "value",
                        "must not contain keys with any null bytes",
                    ));
                }
                let parameter_key = create_parameter_key(
                    native_context,
                    2,
                    &namespace_text,
                    key_text.get_byte_slice(),
                )?;
                let value_text =
                    native_context.convert_to_string(&entry_value.resolve_reference())?;
                if value_text.get_byte_slice().contains(&0) {
                    return Err(native_context.create_argument_error(
                        "ValueError",
                        3,
                        "value",
                        "must not contain values with any null bytes",
                    ));
                }
                store_parameter(&object_handle, parameter_key, value_text);
            }
            Ok(PhpValue::Bool(true))
        }
        PhpValue::String(name_text) => {
            let Some(parameter_value) = parameter_value else {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    3,
                    "value",
                    "cannot be null when argument #2 ($name) is a string",
                ));
            };
            if name_text.get_byte_slice().contains(&0) {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    2,
                    "name",
                    "must not contain any null bytes",
                ));
            }
            let parameter_key = create_parameter_key(
                native_context,
                2,
                &namespace_text,
                name_text.get_byte_slice(),
            )?;
            store_parameter(&object_handle, parameter_key, parameter_value);
            Ok(PhpValue::Bool(true))
        }
        _ => Ok(PhpValue::Bool(false)),
    }
}

pub(crate) fn run_get_parameter(native_context: &mut dyn NativeContext) -> NativeResult {
    let namespace_text = read_path_argument(native_context, 0, "namespace")?;
    let name_text = read_path_argument(native_context, 1, "name")?;
    let parameter_key = create_parameter_key(
        native_context,
        2,
        &namespace_text,
        name_text.get_byte_slice(),
    )?;
    let object_handle = read_this_processor(native_context)?;
    let found_value = update_processor_state(&object_handle, |processor_state| {
        processor_state
            .parameter_items
            .iter()
            .find(|(existing_key, _)| *existing_key == parameter_key)
            .map(|(_, existing_value)| existing_value.clone())
    })
    .flatten();
    Ok(match found_value {
        Some(value_text) => PhpValue::String(value_text),
        None => PhpValue::Bool(false),
    })
}

pub(crate) fn run_remove_parameter(native_context: &mut dyn NativeContext) -> NativeResult {
    let namespace_text = read_path_argument(native_context, 0, "namespace")?;
    let name_text = read_path_argument(native_context, 1, "name")?;
    let parameter_key = create_parameter_key(
        native_context,
        2,
        &namespace_text,
        name_text.get_byte_slice(),
    )?;
    let object_handle = read_this_processor(native_context)?;
    let is_removed = update_processor_state(&object_handle, |processor_state| {
        let old_length = processor_state.parameter_items.len();
        processor_state
            .parameter_items
            .retain(|(existing_key, _)| *existing_key != parameter_key);
        processor_state.parameter_items.len() != old_length
    })
    .unwrap_or(false);
    Ok(PhpValue::Bool(is_removed))
}

pub(crate) fn run_has_exslt_support(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(true))
}

pub(crate) fn run_set_profiling(native_context: &mut dyn NativeContext) -> NativeResult {
    let profiling_path = match native_context.read_argument(0).resolve_reference() {
        PhpValue::String(_) => Some(read_path_argument(native_context, 0, "filename")?),
        _ => None,
    };
    let object_handle = read_this_processor(native_context)?;
    update_processor_state(&object_handle, |processor_state| {
        processor_state.profiling_path = profiling_path;
    });
    Ok(PhpValue::Bool(true))
}

pub(crate) fn run_set_security_prefs(native_context: &mut dyn NativeContext) -> NativeResult {
    let new_prefs = native_context.read_int_argument(0);
    let object_handle = read_this_processor(native_context)?;
    let old_prefs = update_processor_state(&object_handle, |processor_state| {
        std::mem::replace(&mut processor_state.security_prefs, new_prefs)
    })
    .unwrap_or(SECURITY_PREFS_DEFAULT);
    Ok(PhpValue::Int(old_prefs))
}

pub(crate) fn run_get_security_prefs(native_context: &mut dyn NativeContext) -> NativeResult {
    let object_handle = read_this_processor(native_context)?;
    let security_prefs = update_processor_state(&object_handle, |processor_state| {
        processor_state.security_prefs
    })
    .unwrap_or(SECURITY_PREFS_DEFAULT);
    Ok(PhpValue::Int(security_prefs))
}
