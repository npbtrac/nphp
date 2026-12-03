//! Lazy objects through Reflection: `ReflectionClass::newLazyGhost()`,
//! `newLazyProxy()`, `resetAsLazyGhost()`, `resetAsLazyProxy()`,
//! `initializeLazyObject()`, `markLazyObjectAsInitialized()`,
//! `isUninitializedLazyObject()`, `getLazyInitializer()`, and
//! `ReflectionProperty::skipLazyInitialization()`,
//! `setRawValueWithoutLazyInitialization()` and `isLazy()`.

use nphp_ext_api::{
    LazyKind, LazyState, NativeContext, NativeContextShortcut, NativeError, NativeHandler,
    NativeResult, ObjectHandle, PhpString, PhpValue,
};

use crate::class_reflection::describe_value_name;
use crate::{
    PropertySubject, REFLECTION_EXCEPTION_CLASS, ReflectionSubject, create_reflection_error,
    make_display_name, read_this_subject,
};

pub(crate) const LAZY_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("ReflectionClass", "newLazyGhost", run_class_new_lazy_ghost),
    ("ReflectionClass", "newLazyProxy", run_class_new_lazy_proxy),
    (
        "ReflectionClass",
        "resetAsLazyGhost",
        run_class_reset_as_lazy_ghost,
    ),
    (
        "ReflectionClass",
        "resetAsLazyProxy",
        run_class_reset_as_lazy_proxy,
    ),
    (
        "ReflectionClass",
        "isUninitializedLazyObject",
        run_class_is_uninitialized_lazy_object,
    ),
    (
        "ReflectionClass",
        "initializeLazyObject",
        run_class_initialize_lazy_object,
    ),
    (
        "ReflectionClass",
        "markLazyObjectAsInitialized",
        run_class_mark_lazy_object_as_initialized,
    ),
    (
        "ReflectionClass",
        "getLazyInitializer",
        run_class_get_lazy_initializer,
    ),
    (
        "ReflectionProperty",
        "skipLazyInitialization",
        run_property_skip_lazy_initialization,
    ),
    (
        "ReflectionProperty",
        "setRawValueWithoutLazyInitialization",
        run_property_set_raw_value_without_lazy_initialization,
    ),
    ("ReflectionProperty", "isLazy", run_property_is_lazy),
];

/// `ReflectionClass::SKIP_INITIALIZATION_ON_SERIALIZE`.
const SKIP_INITIALIZATION_ON_SERIALIZE_OPTION: i64 = 8;
/// `ReflectionClass::SKIP_DESTRUCTOR`.
const SKIP_DESTRUCTOR_OPTION: i64 = 16;

fn make_retrieve_error() -> NativeError {
    NativeError::create_throw(
        "Error",
        "Internal error: Failed to retrieve the reflection object",
    )
}

/// The reflected class's name.
fn read_reflected_class(native_context: &dyn NativeContext) -> Result<PhpString, NativeError> {
    match read_this_subject(native_context)? {
        ReflectionSubject::ClassSubject(class_subject) => {
            Ok(class_subject.class_description.class_name.clone())
        }
        _ => Err(make_retrieve_error()),
    }
}

/// php-src's `Z_PARAM_OBJ_OF_CLASS()`: an object of the reflected class
/// (or a subclass) at `parameter_index`.
fn read_class_object(
    native_context: &mut dyn NativeContext,
    class_name: &PhpString,
    parameter_index: usize,
) -> Result<ObjectHandle, NativeError> {
    let object_value = native_context.read_argument(parameter_index);
    if let PhpValue::Object(object_handle) = &object_value
        && native_context.is_instance_of(object_handle, &class_name.convert_to_lossy_text())
    {
        return Ok(object_handle.clone());
    }
    Err(native_context.create_argument_error(
        "TypeError",
        parameter_index + 1,
        "object",
        &format!(
            "must be of type {}, {} given",
            make_display_name(class_name),
            describe_value_name(&object_value)
        ),
    ))
}

/// The `$options` of `newLazy*()` (`is_reset` false) and
/// `resetAsLazy*()`.
fn read_lazy_options(
    native_context: &mut dyn NativeContext,
    is_reset: bool,
) -> Result<i64, NativeError> {
    let option_index = if is_reset { 2 } else { 1 };
    let option_bits = native_context.read_int_argument(option_index);
    if option_bits & !(SKIP_INITIALIZATION_ON_SERIALIZE_OPTION | SKIP_DESTRUCTOR_OPTION) != 0 {
        return Err(native_context.create_argument_error(
            REFLECTION_EXCEPTION_CLASS,
            option_index + 1,
            "options",
            "contains invalid flags",
        ));
    }
    if !is_reset && option_bits & SKIP_DESTRUCTOR_OPTION != 0 {
        return Err(native_context.create_argument_error(
            REFLECTION_EXCEPTION_CLASS,
            option_index + 1,
            "options",
            "does not accept ReflectionClass::SKIP_DESTRUCTOR",
        ));
    }
    Ok(option_bits)
}

/// php-src's `reflection_class_new_lazy()`.
fn make_class_lazy(
    native_context: &mut dyn NativeContext,
    lazy_kind: LazyKind,
    is_reset: bool,
) -> NativeResult {
    let class_name = read_reflected_class(native_context)?;
    let existing_object = if is_reset {
        Some(read_class_object(native_context, &class_name, 0)?)
    } else {
        None
    };
    let initializer_value = native_context.read_argument(if is_reset { 1 } else { 0 });
    let option_bits = read_lazy_options(native_context, is_reset)?;
    if let Some(existing_object) = &existing_object
        && matches!(
            existing_object.get_lazy_state(),
            Some(LazyState::Uninitialized { .. })
        )
    {
        return Err(create_reflection_error("Object is already lazy"));
    }
    let lazy_object = native_context.get_engine_inspector().make_lazy_object(
        class_name.get_byte_slice(),
        existing_object.as_ref(),
        lazy_kind,
        initializer_value,
        option_bits,
    )?;
    Ok(if is_reset {
        PhpValue::Null
    } else {
        PhpValue::Object(lazy_object)
    })
}

/// `newLazyGhost(callable $initializer, int $options = 0): object`
fn run_class_new_lazy_ghost(native_context: &mut dyn NativeContext) -> NativeResult {
    make_class_lazy(native_context, LazyKind::LazyGhost, false)
}

/// `newLazyProxy(callable $factory, int $options = 0): object`
fn run_class_new_lazy_proxy(native_context: &mut dyn NativeContext) -> NativeResult {
    make_class_lazy(native_context, LazyKind::LazyProxy, false)
}

/// `resetAsLazyGhost(object $object, callable $initializer, int $options
/// = 0): void`
fn run_class_reset_as_lazy_ghost(native_context: &mut dyn NativeContext) -> NativeResult {
    make_class_lazy(native_context, LazyKind::LazyGhost, true)
}

/// `resetAsLazyProxy(object $object, callable $factory, int $options =
/// 0): void`
fn run_class_reset_as_lazy_proxy(native_context: &mut dyn NativeContext) -> NativeResult {
    make_class_lazy(native_context, LazyKind::LazyProxy, true)
}

fn run_class_is_uninitialized_lazy_object(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_name = read_reflected_class(native_context)?;
    let object_handle = read_class_object(native_context, &class_name, 0)?;
    Ok(PhpValue::Bool(matches!(
        object_handle.get_lazy_state(),
        Some(LazyState::Uninitialized { .. })
    )))
}

/// `initializeLazyObject(object $object): object`: the object its
/// properties live in (a proxy's instance).
fn run_class_initialize_lazy_object(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_name = read_reflected_class(native_context)?;
    let object_handle = read_class_object(native_context, &class_name, 0)?;
    Ok(PhpValue::Object(
        native_context
            .get_engine_inspector()
            .initialize_lazy_object(&object_handle)?,
    ))
}

fn run_class_mark_lazy_object_as_initialized(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let class_name = read_reflected_class(native_context)?;
    let object_handle = read_class_object(native_context, &class_name, 0)?;
    Ok(PhpValue::Object(
        native_context
            .get_engine_inspector()
            .mark_lazy_initialized(&object_handle),
    ))
}

/// `getLazyInitializer(object $object): ?callable`
fn run_class_get_lazy_initializer(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_name = read_reflected_class(native_context)?;
    let object_handle = read_class_object(native_context, &class_name, 0)?;
    Ok(match object_handle.get_lazy_state() {
        Some(LazyState::Uninitialized {
            initializer_value, ..
        }) => initializer_value,
        _ => PhpValue::Null,
    })
}

fn read_property_subject(
    native_context: &dyn NativeContext,
) -> Result<PropertySubject, NativeError> {
    match read_this_subject(native_context)? {
        ReflectionSubject::PropertySubject(property_subject) => Ok(property_subject),
        _ => Err(make_retrieve_error()),
    }
}

/// php-src's `reflection_property_check_lazy_compatible()`: not a dynamic,
/// static or virtual property.
fn check_lazy_property(
    property_subject: &PropertySubject,
    method_name: &str,
) -> Result<(), NativeError> {
    let property_text = property_subject.property_name.convert_to_lossy_text();
    let Some(property_description) = &property_subject.property_description else {
        return Err(create_reflection_error(format!(
            "Can not use {method_name} on dynamic property {}::${property_text}",
            make_display_name(&property_subject.reflected_class)
        )));
    };
    let kind_word = if property_description.is_static {
        "static"
    } else if property_description.is_virtual {
        "virtual"
    } else {
        return Ok(());
    };
    Err(create_reflection_error(format!(
        "Can not use {method_name} on {kind_word} property {}::${property_text}",
        make_display_name(&property_description.declaring_class_name)
    )))
}

/// `skipLazyInitialization(object $object): void`: the property gets its
/// default without initializing the object.
fn run_property_skip_lazy_initialization(native_context: &mut dyn NativeContext) -> NativeResult {
    let property_subject = read_property_subject(native_context)?;
    let object_handle = read_class_object(native_context, &property_subject.reflected_class, 0)?;
    check_lazy_property(&property_subject, "skipLazyInitialization")?;
    native_context.get_engine_inspector().settle_lazy_property(
        &object_handle,
        property_subject.reflected_class.get_byte_slice(),
        property_subject.property_name.get_byte_slice(),
        None,
    )?;
    Ok(PhpValue::Null)
}

/// `setRawValueWithoutLazyInitialization(object $object, mixed $value):
/// void`
fn run_property_set_raw_value_without_lazy_initialization(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let property_subject = read_property_subject(native_context)?;
    let object_handle = read_class_object(native_context, &property_subject.reflected_class, 0)?;
    check_lazy_property(&property_subject, "setRawValueWithoutLazyInitialization")?;
    let new_value = native_context.read_argument(1);
    native_context.get_engine_inspector().settle_lazy_property(
        &object_handle,
        property_subject.reflected_class.get_byte_slice(),
        property_subject.property_name.get_byte_slice(),
        Some(new_value),
    )?;
    Ok(PhpValue::Null)
}

/// `isLazy(object $object): bool`
fn run_property_is_lazy(native_context: &mut dyn NativeContext) -> NativeResult {
    let property_subject = read_property_subject(native_context)?;
    let object_handle = read_class_object(native_context, &property_subject.reflected_class, 0)?;
    if property_subject
        .property_description
        .as_ref()
        .is_none_or(|property_description| {
            property_description.is_static || property_description.is_virtual
        })
    {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(
        native_context.get_engine_inspector().is_lazy_property(
            &object_handle,
            property_subject.reflected_class.get_byte_slice(),
            property_subject.property_name.get_byte_slice(),
        ),
    ))
}
