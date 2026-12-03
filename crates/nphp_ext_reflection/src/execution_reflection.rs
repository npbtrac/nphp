//! `ReflectionGenerator`, `ReflectionFiber` and `ReflectionReference`:
//! code that is running or suspended, and references.

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::rc::Rc;

use nphp_ext_api::{
    FiberDescription, FiberStatus, FunctionTarget, GeneratorDescription, NativeContext,
    NativeContextShortcut, NativeError, NativeHandler, NativeResult, ObjectHandle, PhpString,
    PhpValue,
};

use crate::function_reflection::{make_function_object, make_method_object};
use crate::{
    FunctionSubject, ReflectionSubject, create_reflection_error, make_reflection_object,
    read_this_subject, store_subject,
};

pub(crate) const EXECUTION_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    (
        "ReflectionGenerator",
        "__construct",
        run_generator_construct,
    ),
    (
        "ReflectionGenerator",
        "getExecutingLine",
        run_generator_get_executing_line,
    ),
    (
        "ReflectionGenerator",
        "getExecutingFile",
        run_generator_get_executing_file,
    ),
    ("ReflectionGenerator", "getTrace", run_generator_get_trace),
    (
        "ReflectionGenerator",
        "getFunction",
        run_generator_get_function,
    ),
    ("ReflectionGenerator", "getThis", run_generator_get_this),
    (
        "ReflectionGenerator",
        "getExecutingGenerator",
        run_generator_get_executing_generator,
    ),
    ("ReflectionGenerator", "isClosed", run_generator_is_closed),
    ("ReflectionFiber", "__construct", run_fiber_construct),
    ("ReflectionFiber", "getFiber", run_fiber_get_fiber),
    (
        "ReflectionFiber",
        "getExecutingFile",
        run_fiber_get_executing_file,
    ),
    (
        "ReflectionFiber",
        "getExecutingLine",
        run_fiber_get_executing_line,
    ),
    ("ReflectionFiber", "getCallable", run_fiber_get_callable),
    ("ReflectionFiber", "getTrace", run_fiber_get_trace),
    (
        "ReflectionReference",
        "fromArrayElement",
        run_reference_from_array_element,
    ),
    ("ReflectionReference", "getId", run_reference_get_id),
];

fn make_retrieve_error() -> NativeError {
    NativeError::create_throw(
        "Error",
        "Internal error: Failed to retrieve the reflection object",
    )
}

/// Stores what `$this` reflects (a constructor).
fn store_this_subject(
    native_context: &dyn NativeContext,
    reflection_subject: ReflectionSubject,
) -> NativeResult {
    let this_object = native_context
        .get_this_object()
        .ok_or_else(make_retrieve_error)?;
    store_subject(&this_object, reflection_subject);
    Ok(PhpValue::Null)
}

fn read_object_argument(native_context: &dyn NativeContext) -> Result<ObjectHandle, NativeError> {
    match native_context.read_argument(0) {
        PhpValue::Object(object_handle) => Ok(object_handle),
        _ => Err(make_retrieve_error()),
    }
}

// --- ReflectionGenerator

/// `ReflectionGenerator::__construct(Generator $generator)`: a generator
/// that has finished is allowed (its function is still known).
fn run_generator_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let generator_object = read_object_argument(native_context)?;
    store_this_subject(
        native_context,
        ReflectionSubject::GeneratorSubject(generator_object),
    )
}

fn describe_this_generator(
    native_context: &mut dyn NativeContext,
) -> Result<GeneratorDescription, NativeError> {
    let ReflectionSubject::GeneratorSubject(generator_object) = read_this_subject(native_context)?
    else {
        return Err(make_retrieve_error());
    };
    native_context
        .get_engine_inspector()
        .describe_generator(&generator_object)
        .ok_or_else(make_retrieve_error)
}

/// php-src's `REFLECTION_CHECK_VALID_GENERATOR()`.
fn describe_open_generator(
    native_context: &mut dyn NativeContext,
) -> Result<GeneratorDescription, NativeError> {
    let generator_description = describe_this_generator(native_context)?;
    if generator_description.is_closed {
        return Err(create_reflection_error(
            "Cannot fetch information from a closed Generator",
        ));
    }
    Ok(generator_description)
}

fn run_generator_get_executing_line(native_context: &mut dyn NativeContext) -> NativeResult {
    let generator_description = describe_open_generator(native_context)?;
    Ok(PhpValue::Int(i64::from(
        generator_description.executing_line,
    )))
}

fn run_generator_get_executing_file(native_context: &mut dyn NativeContext) -> NativeResult {
    let generator_description = describe_open_generator(native_context)?;
    Ok(PhpValue::from(
        generator_description.executing_file.as_str(),
    ))
}

/// `getTrace(int $options = DEBUG_BACKTRACE_PROVIDE_OBJECT): array`
fn run_generator_get_trace(native_context: &mut dyn NativeContext) -> NativeResult {
    describe_open_generator(native_context)?;
    let ReflectionSubject::GeneratorSubject(generator_object) = read_this_subject(native_context)?
    else {
        return Err(make_retrieve_error());
    };
    let trace_options = native_context.read_int_argument(0);
    Ok(PhpValue::Array(
        native_context
            .get_engine_inspector()
            .read_generator_trace(&generator_object, trace_options),
    ))
}

/// `getFunction(): ReflectionFunctionAbstract` (also once it has
/// finished).
fn run_generator_get_function(native_context: &mut dyn NativeContext) -> NativeResult {
    let generator_description = describe_this_generator(native_context)?;
    if let FunctionTarget::ClassMethod {
        class_name,
        method_name,
    } = &generator_description.function_target
        && let Some(method_object) =
            make_method_object(native_context, class_name, method_name, None)?
    {
        return Ok(method_object);
    }
    make_function_object(
        native_context,
        FunctionSubject {
            function_target: generator_description.function_target,
            function_description: Rc::new(generator_description.function_description),
            reflected_class: None,
        },
    )
}

fn run_generator_get_this(native_context: &mut dyn NativeContext) -> NativeResult {
    let generator_description = describe_open_generator(native_context)?;
    Ok(generator_description
        .this_object
        .map(PhpValue::Object)
        .unwrap_or_default())
}

/// The generator running now through `yield from` (itself when it
/// delegates to none).
fn run_generator_get_executing_generator(native_context: &mut dyn NativeContext) -> NativeResult {
    let generator_description = describe_open_generator(native_context)?;
    Ok(PhpValue::Object(generator_description.executing_generator))
}

fn run_generator_is_closed(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        describe_this_generator(native_context)?.is_closed,
    ))
}

// --- ReflectionFiber

fn run_fiber_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let fiber_object = read_object_argument(native_context)?;
    store_this_subject(
        native_context,
        ReflectionSubject::FiberSubject(fiber_object),
    )
}

fn read_this_fiber(native_context: &dyn NativeContext) -> Result<ObjectHandle, NativeError> {
    match read_this_subject(native_context)? {
        ReflectionSubject::FiberSubject(fiber_object) => Ok(fiber_object),
        _ => Err(make_retrieve_error()),
    }
}

/// The fiber's description, when it has started and not finished.
fn describe_active_fiber(
    native_context: &mut dyn NativeContext,
) -> Result<FiberDescription, NativeError> {
    let fiber_object = read_this_fiber(native_context)?;
    match native_context
        .get_engine_inspector()
        .describe_fiber(&fiber_object)
    {
        Some(fiber_description)
            if matches!(
                fiber_description.fiber_status,
                FiberStatus::RunningNow | FiberStatus::SuspendedNow
            ) =>
        {
            Ok(fiber_description)
        }
        _ => Err(NativeError::create_throw(
            "Error",
            "Cannot fetch information from a fiber that has not been started or is terminated",
        )),
    }
}

fn run_fiber_get_fiber(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Object(read_this_fiber(native_context)?))
}

fn run_fiber_get_executing_file(native_context: &mut dyn NativeContext) -> NativeResult {
    let fiber_description = describe_active_fiber(native_context)?;
    Ok(fiber_description
        .executing_file
        .map(|executing_file| PhpValue::from(executing_file.as_str()))
        .unwrap_or_default())
}

fn run_fiber_get_executing_line(native_context: &mut dyn NativeContext) -> NativeResult {
    let fiber_description = describe_active_fiber(native_context)?;
    Ok(fiber_description
        .executing_line
        .map(|executing_line| PhpValue::Int(i64::from(executing_line)))
        .unwrap_or_default())
}

fn run_fiber_get_callable(native_context: &mut dyn NativeContext) -> NativeResult {
    let fiber_object = read_this_fiber(native_context)?;
    match native_context
        .get_engine_inspector()
        .describe_fiber(&fiber_object)
    {
        Some(fiber_description)
            if fiber_description.fiber_status != FiberStatus::FiberTerminated =>
        {
            Ok(fiber_description.callable_value)
        }
        _ => Err(NativeError::create_throw(
            "Error",
            "Cannot fetch the callable from a fiber that has terminated",
        )),
    }
}

/// `getTrace(int $options = DEBUG_BACKTRACE_PROVIDE_OBJECT): array`
fn run_fiber_get_trace(native_context: &mut dyn NativeContext) -> NativeResult {
    describe_active_fiber(native_context)?;
    let fiber_object = read_this_fiber(native_context)?;
    let trace_options = native_context.read_int_argument(0);
    Ok(PhpValue::Array(
        native_context
            .get_engine_inspector()
            .read_fiber_trace(&fiber_object, trace_options),
    ))
}

// --- ReflectionReference

/// `ReflectionReference::fromArrayElement(array $array, string|int $key):
/// ?ReflectionReference`: null when the element isn't a reference (or is
/// one nothing else is bound to).
fn run_reference_from_array_element(native_context: &mut dyn NativeContext) -> NativeResult {
    let array_value = native_context.read_array_argument(0);
    let key_value = native_context.read_argument(1);
    let array_key = native_context.convert_to_array_key(&key_value)?;
    let Some(element_value) = array_value.get_value(&array_key) else {
        return Err(create_reflection_error("Array key not found"));
    };
    let PhpValue::Reference(element_reference) = element_value else {
        return Ok(PhpValue::Null);
    };
    // A reference nothing else is bound to is a plain value, except one
    // holding the array it is in (`$a = [&$a]`).
    let is_self_holding = match element_reference.get_value() {
        PhpValue::Array(held_array) => held_array.iterate_entry_items().any(|(_, held_value)| {
            matches!(held_value, PhpValue::Reference(held_reference)
                if held_reference.is_same_reference(element_reference))
        }),
        _ => false,
    };
    if element_reference.get_binding_count() <= 1 && !is_self_holding {
        return Ok(PhpValue::Null);
    }
    let reference_object = make_reflection_object(
        native_context,
        "ReflectionReference",
        ReflectionSubject::ReferenceSubject(element_reference.clone()),
        None,
        None,
    )?;
    Ok(PhpValue::Object(reference_object))
}

thread_local! {
    /// The request's key for reference ids (php-src's
    /// `REFLECTION_G(key)`): ids can't be told apart from addresses.
    static REFERENCE_ID_KEY: RandomState = RandomState::new();
}

/// `getId(): string`: 20 bytes that are the same for the same reference.
fn run_reference_get_id(native_context: &mut dyn NativeContext) -> NativeResult {
    let ReflectionSubject::ReferenceSubject(php_reference) = read_this_subject(native_context)?
    else {
        return Err(make_retrieve_error());
    };
    let cell_address = php_reference.get_cell_address();
    let mut id_bytes = Vec::with_capacity(24);
    REFERENCE_ID_KEY.with(|id_key| {
        for salt_value in 0u64..3 {
            id_bytes.extend_from_slice(&id_key.hash_one((cell_address, salt_value)).to_le_bytes());
        }
    });
    id_bytes.truncate(20);
    Ok(PhpValue::String(PhpString::from(&id_bytes[..])))
}
