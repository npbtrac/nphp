//! `ReflectionFunctionAbstract`, `ReflectionFunction`, `ReflectionMethod`
//! and `ReflectionParameter`.

use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, FunctionDescription, FunctionTarget, MemberAccess, NativeContext,
    NativeContextShortcut, NativeError, NativeHandler, NativeResult, ObjectHandle, PhpArray,
    PhpString, PhpValue,
};

use crate::class_reflection::create_class_object;
use crate::type_reflection::make_type_object;
use crate::{
    ABSTRACT_MODIFIER, FINAL_MODIFIER, FunctionSubject, PRIVATE_MODIFIER, PROTECTED_MODIFIER,
    PUBLIC_MODIFIER, ParameterSubject, ReflectionSubject, STATIC_MODIFIER,
    create_coded_reflection_error, create_reflection_error, make_display_name, make_list_value,
    make_reflection_object, read_this_subject, report_plain_deprecation, store_subject,
};

pub(crate) const FUNCTION_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    (
        "ReflectionFunctionAbstract",
        "inNamespace",
        run_function_in_namespace,
    ),
    (
        "ReflectionFunctionAbstract",
        "isClosure",
        run_function_is_closure,
    ),
    (
        "ReflectionFunctionAbstract",
        "isDeprecated",
        run_function_is_deprecated,
    ),
    (
        "ReflectionFunctionAbstract",
        "isInternal",
        run_function_is_internal,
    ),
    (
        "ReflectionFunctionAbstract",
        "isUserDefined",
        run_function_is_user_defined,
    ),
    (
        "ReflectionFunctionAbstract",
        "isGenerator",
        run_function_is_generator,
    ),
    (
        "ReflectionFunctionAbstract",
        "isVariadic",
        run_function_is_variadic,
    ),
    (
        "ReflectionFunctionAbstract",
        "isStatic",
        run_function_is_static,
    ),
    (
        "ReflectionFunctionAbstract",
        "getClosureThis",
        run_function_get_closure_this,
    ),
    (
        "ReflectionFunctionAbstract",
        "getClosureScopeClass",
        run_function_get_closure_scope_class,
    ),
    (
        "ReflectionFunctionAbstract",
        "getClosureCalledClass",
        run_function_get_closure_called_class,
    ),
    (
        "ReflectionFunctionAbstract",
        "getClosureUsedVariables",
        run_function_get_closure_used_variables,
    ),
    (
        "ReflectionFunctionAbstract",
        "getDocComment",
        run_function_get_doc_comment,
    ),
    (
        "ReflectionFunctionAbstract",
        "getEndLine",
        run_function_get_end_line,
    ),
    (
        "ReflectionFunctionAbstract",
        "getExtensionName",
        run_function_get_extension_name,
    ),
    (
        "ReflectionFunctionAbstract",
        "getFileName",
        run_function_get_file_name,
    ),
    (
        "ReflectionFunctionAbstract",
        "getName",
        run_function_get_name,
    ),
    (
        "ReflectionFunctionAbstract",
        "getNamespaceName",
        run_function_get_namespace_name,
    ),
    (
        "ReflectionFunctionAbstract",
        "getNumberOfParameters",
        run_function_get_number_of_parameters,
    ),
    (
        "ReflectionFunctionAbstract",
        "getNumberOfRequiredParameters",
        run_function_get_number_of_required_parameters,
    ),
    (
        "ReflectionFunctionAbstract",
        "getParameters",
        run_function_get_parameters,
    ),
    (
        "ReflectionFunctionAbstract",
        "getShortName",
        run_function_get_short_name,
    ),
    (
        "ReflectionFunctionAbstract",
        "getStartLine",
        run_function_get_start_line,
    ),
    (
        "ReflectionFunctionAbstract",
        "getStaticVariables",
        run_function_get_static_variables,
    ),
    (
        "ReflectionFunctionAbstract",
        "returnsReference",
        run_function_returns_reference,
    ),
    (
        "ReflectionFunctionAbstract",
        "hasReturnType",
        run_function_has_return_type,
    ),
    (
        "ReflectionFunctionAbstract",
        "getReturnType",
        run_function_get_return_type,
    ),
    (
        "ReflectionFunctionAbstract",
        "hasTentativeReturnType",
        run_function_has_tentative_return_type,
    ),
    (
        "ReflectionFunctionAbstract",
        "getTentativeReturnType",
        run_function_get_tentative_return_type,
    ),
    ("ReflectionFunction", "__construct", run_function_construct),
    (
        "ReflectionFunction",
        "isAnonymous",
        run_function_is_anonymous,
    ),
    ("ReflectionFunction", "invoke", run_function_invoke),
    ("ReflectionFunction", "invokeArgs", run_function_invoke_args),
    ("ReflectionFunction", "getClosure", run_function_get_closure),
    ("ReflectionMethod", "__construct", run_method_construct),
    (
        "ReflectionMethod",
        "createFromMethodName",
        run_method_create_from_method_name,
    ),
    ("ReflectionMethod", "isPublic", run_method_is_public),
    ("ReflectionMethod", "isPrivate", run_method_is_private),
    ("ReflectionMethod", "isProtected", run_method_is_protected),
    ("ReflectionMethod", "isAbstract", run_method_is_abstract),
    ("ReflectionMethod", "isFinal", run_method_is_final),
    (
        "ReflectionMethod",
        "isConstructor",
        run_method_is_constructor,
    ),
    ("ReflectionMethod", "isDestructor", run_method_is_destructor),
    ("ReflectionMethod", "getClosure", run_method_get_closure),
    ("ReflectionMethod", "getModifiers", run_method_get_modifiers),
    ("ReflectionMethod", "invoke", run_method_invoke),
    ("ReflectionMethod", "invokeArgs", run_method_invoke_args),
    (
        "ReflectionMethod",
        "getDeclaringClass",
        run_method_get_declaring_class,
    ),
    ("ReflectionMethod", "getPrototype", run_method_get_prototype),
    ("ReflectionMethod", "hasPrototype", run_method_has_prototype),
    (
        "ReflectionMethod",
        "setAccessible",
        run_method_set_accessible,
    ),
    (
        "ReflectionParameter",
        "__construct",
        run_parameter_construct,
    ),
    ("ReflectionParameter", "getName", run_parameter_get_name),
    (
        "ReflectionParameter",
        "isPassedByReference",
        run_parameter_is_passed_by_reference,
    ),
    (
        "ReflectionParameter",
        "canBePassedByValue",
        run_parameter_can_be_passed_by_value,
    ),
    (
        "ReflectionParameter",
        "getDeclaringFunction",
        run_parameter_get_declaring_function,
    ),
    (
        "ReflectionParameter",
        "getDeclaringClass",
        run_parameter_get_declaring_class,
    ),
    ("ReflectionParameter", "getClass", run_parameter_get_class),
    ("ReflectionParameter", "hasType", run_parameter_has_type),
    ("ReflectionParameter", "getType", run_parameter_get_type),
    ("ReflectionParameter", "isArray", run_parameter_is_array),
    (
        "ReflectionParameter",
        "isCallable",
        run_parameter_is_callable,
    ),
    (
        "ReflectionParameter",
        "allowsNull",
        run_parameter_allows_null,
    ),
    (
        "ReflectionParameter",
        "getPosition",
        run_parameter_get_position,
    ),
    (
        "ReflectionParameter",
        "isOptional",
        run_parameter_is_optional,
    ),
    (
        "ReflectionParameter",
        "isDefaultValueAvailable",
        run_parameter_is_default_value_available,
    ),
    (
        "ReflectionParameter",
        "getDefaultValue",
        run_parameter_get_default_value,
    ),
    (
        "ReflectionParameter",
        "isDefaultValueConstant",
        run_parameter_is_default_value_constant,
    ),
    (
        "ReflectionParameter",
        "getDefaultValueConstantName",
        run_parameter_get_default_value_constant_name,
    ),
    (
        "ReflectionParameter",
        "isVariadic",
        run_parameter_is_variadic,
    ),
    (
        "ReflectionParameter",
        "isPromoted",
        run_parameter_is_promoted,
    ),
];

/// What a `ReflectionFunctionAbstract` reflects.
fn read_function_subject(
    native_context: &dyn NativeContext,
) -> Result<FunctionSubject, NativeError> {
    match read_this_subject(native_context)? {
        ReflectionSubject::FunctionSubject(function_subject) => Ok(function_subject),
        _ => Err(make_retrieve_error()),
    }
}

/// What a `ReflectionParameter` reflects.
fn read_parameter_subject(
    native_context: &dyn NativeContext,
) -> Result<ParameterSubject, NativeError> {
    match read_this_subject(native_context)? {
        ReflectionSubject::ParameterSubject(parameter_subject) => Ok(parameter_subject),
        _ => Err(make_retrieve_error()),
    }
}

fn make_retrieve_error() -> NativeError {
    NativeError::create_throw(
        "Error",
        "Internal error: Failed to retrieve the reflection object",
    )
}

/// A function's description, `None` when it doesn't exist.
fn describe_target(
    native_context: &mut dyn NativeContext,
    function_target: &FunctionTarget,
) -> Option<Rc<FunctionDescription>> {
    native_context
        .get_engine_inspector()
        .describe_function(function_target)
        .map(Rc::new)
}

/// php-src's `reflection_method_factory()`: a `ReflectionMethod` for a
/// method of `reflected_class` (`None` when there is no such method).
pub(crate) fn make_method_object(
    native_context: &mut dyn NativeContext,
    reflected_class: &PhpString,
    method_name: &PhpString,
    reflected_object: Option<&ObjectHandle>,
) -> Result<Option<PhpValue>, NativeError> {
    let (function_target, function_description) = match describe_closure_invoke(
        native_context,
        reflected_class,
        method_name,
        reflected_object,
    ) {
        Some(closure_invoke) => closure_invoke,
        None => {
            let function_target = FunctionTarget::ClassMethod {
                class_name: reflected_class.clone(),
                method_name: method_name.clone(),
            };
            let Some(function_description) = describe_target(native_context, &function_target)
            else {
                return Ok(None);
            };
            (function_target, function_description)
        }
    };
    let class_value = function_description.declaring_class_name.clone();
    let name_value = Some(function_description.function_name.clone());
    let method_object = make_reflection_object(
        native_context,
        "ReflectionMethod",
        ReflectionSubject::FunctionSubject(FunctionSubject {
            function_target,
            function_description,
            reflected_class: Some(reflected_class.clone()),
        }),
        name_value,
        class_value,
    )?;
    Ok(Some(PhpValue::Object(method_object)))
}

/// php-src's `reflection_function_factory()`.
pub(crate) fn make_function_object(
    native_context: &mut dyn NativeContext,
    function_subject: FunctionSubject,
) -> NativeResult {
    let name_value = Some(function_subject.function_description.function_name.clone());
    let function_object = make_reflection_object(
        native_context,
        "ReflectionFunction",
        ReflectionSubject::FunctionSubject(function_subject),
        name_value,
        None,
    )?;
    Ok(PhpValue::Object(function_object))
}

/// A closure written as one (not made from a callable): its name is
/// `{closure:...}`, which has no namespace.
fn is_real_closure(function_description: &FunctionDescription) -> bool {
    function_description.is_closure
        && function_description
            .function_name
            .get_byte_slice()
            .starts_with(b"{closure")
}

/// The name up to and after its last backslash.
fn split_namespace_name(function_name: &[u8]) -> Option<(&[u8], &[u8])> {
    let backslash_position = function_name
        .iter()
        .rposition(|name_byte| *name_byte == b'\\')?;
    Some((
        &function_name[..backslash_position],
        &function_name[backslash_position + 1..],
    ))
}

/// The closure a reflected function is, if it is one.
fn find_closure_object(function_subject: &FunctionSubject) -> Option<ObjectHandle> {
    match &function_subject.function_target {
        FunctionTarget::ClosureObject(closure_object) => Some(closure_object.clone()),
        _ => None,
    }
}

fn run_function_in_namespace(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Bool(
        !is_real_closure(&function_description)
            && split_namespace_name(function_description.function_name.get_byte_slice()).is_some(),
    ))
}

fn run_function_is_closure(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Bool(function_description.is_closure))
}

fn run_function_is_deprecated(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Bool(function_description.is_deprecated))
}

fn run_function_is_internal(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Bool(function_description.is_internal))
}

fn run_function_is_user_defined(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Bool(!function_description.is_internal))
}

fn run_function_is_generator(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Bool(function_description.is_generator))
}

fn run_function_is_variadic(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Bool(
        function_description
            .parameter_items
            .iter()
            .any(|parameter_description| parameter_description.is_variadic),
    ))
}

fn run_function_is_static(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Bool(function_description.is_static))
}

/// `getClosureThis(): ?object`
fn run_function_get_closure_this(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_subject = read_function_subject(native_context)?;
    let Some(closure_object) = find_closure_object(&function_subject) else {
        return Ok(PhpValue::Null);
    };
    Ok(native_context
        .get_engine_inspector()
        .describe_closure(&closure_object)
        .and_then(|closure_description| closure_description.bound_this)
        .map_or(PhpValue::Null, PhpValue::Object))
}

/// `getClosureScopeClass(): ?ReflectionClass`
fn run_function_get_closure_scope_class(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_subject = read_function_subject(native_context)?;
    let Some(closure_object) = find_closure_object(&function_subject) else {
        return Ok(PhpValue::Null);
    };
    let scope_class_name = native_context
        .get_engine_inspector()
        .describe_closure(&closure_object)
        .and_then(|closure_description| closure_description.scope_class_name);
    match scope_class_name {
        Some(scope_class_name) => create_class_object(native_context, &scope_class_name),
        None => Ok(PhpValue::Null),
    }
}

/// `getClosureCalledClass(): ?ReflectionClass`: the class `static` means,
/// else the scope.
fn run_function_get_closure_called_class(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_subject = read_function_subject(native_context)?;
    let Some(closure_object) = find_closure_object(&function_subject) else {
        return Ok(PhpValue::Null);
    };
    let class_name = native_context
        .get_engine_inspector()
        .describe_closure(&closure_object)
        .and_then(|closure_description| {
            closure_description
                .called_class_name
                .or(closure_description.scope_class_name)
        });
    match class_name {
        Some(class_name) => create_class_object(native_context, &class_name),
        None => Ok(PhpValue::Null),
    }
}

/// `getClosureUsedVariables(): array`: what the closure captured with
/// `use`.
fn run_function_get_closure_used_variables(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_subject = read_function_subject(native_context)?;
    let mut variable_items = PhpArray::create_empty();
    if let Some(closure_object) = find_closure_object(&function_subject)
        && let Some(closure_description) = native_context
            .get_engine_inspector()
            .describe_closure(&closure_object)
    {
        for (variable_name, captured_value) in closure_description.used_variable_items {
            variable_items.set_value(ArrayKey::String(variable_name), captured_value);
        }
    }
    Ok(PhpValue::Array(variable_items))
}

fn run_function_get_doc_comment(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(function_description
        .source_location
        .doc_comment
        .clone()
        .map_or(PhpValue::Bool(false), PhpValue::String))
}

fn run_function_get_end_line(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(if function_description.is_internal {
        PhpValue::Bool(false)
    } else {
        PhpValue::Int(i64::from(function_description.source_location.end_line))
    })
}

fn run_function_get_start_line(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(if function_description.is_internal {
        PhpValue::Bool(false)
    } else {
        PhpValue::Int(i64::from(function_description.source_location.start_line))
    })
}

fn run_function_get_file_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(match &function_description.source_location.file_path {
        Some(file_path) if !function_description.is_internal => PhpValue::from(file_path.as_str()),
        _ => PhpValue::Bool(false),
    })
}

fn run_function_get_extension_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(match &function_description.extension_name {
        Some(extension_name) if function_description.is_internal => {
            PhpValue::from(extension_name.as_str())
        }
        _ => PhpValue::Bool(false),
    })
}

fn run_function_get_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::String(function_description.function_name.clone()))
}

fn run_function_get_namespace_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    if is_real_closure(&function_description) {
        return Ok(PhpValue::from(""));
    }
    Ok(
        match split_namespace_name(function_description.function_name.get_byte_slice()) {
            Some((namespace_name, _)) => PhpValue::String(PhpString::from(namespace_name)),
            None => PhpValue::from(""),
        },
    )
}

fn run_function_get_short_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    if !is_real_closure(&function_description)
        && let Some((_, short_name)) =
            split_namespace_name(function_description.function_name.get_byte_slice())
    {
        return Ok(PhpValue::String(PhpString::from(short_name)));
    }
    Ok(PhpValue::String(function_description.function_name.clone()))
}

fn run_function_get_number_of_parameters(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Int(
        function_description.parameter_items.len() as i64
    ))
}

/// php-src's `required_num_args`: the parameters up to the last required
/// one.
fn count_required_parameters(function_description: &FunctionDescription) -> usize {
    function_description
        .parameter_items
        .iter()
        .rposition(|parameter_description| {
            !parameter_description.is_optional && !parameter_description.is_variadic
        })
        .map_or(0, |last_required_index| last_required_index + 1)
}

fn run_function_get_number_of_required_parameters(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Int(
        count_required_parameters(&function_description) as i64,
    ))
}

/// `getParameters(): array` of `ReflectionParameter`.
fn run_function_get_parameters(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_subject = read_function_subject(native_context)?;
    let mut parameter_items = Vec::new();
    for parameter_index in 0..function_subject.function_description.parameter_items.len() {
        parameter_items.push(make_parameter_object(
            native_context,
            &function_subject,
            parameter_index,
        )?);
    }
    Ok(make_list_value(parameter_items))
}

/// php-src's `reflection_parameter_factory()`.
fn make_parameter_object(
    native_context: &mut dyn NativeContext,
    function_subject: &FunctionSubject,
    parameter_index: usize,
) -> NativeResult {
    let name_value = function_subject.function_description.parameter_items[parameter_index]
        .parameter_name
        .clone();
    let parameter_object = make_reflection_object(
        native_context,
        "ReflectionParameter",
        ReflectionSubject::ParameterSubject(ParameterSubject {
            function_subject: function_subject.clone(),
            parameter_index,
        }),
        Some(name_value),
        None,
    )?;
    Ok(PhpValue::Object(parameter_object))
}

/// `getStaticVariables(): array`
fn run_function_get_static_variables(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_subject = read_function_subject(native_context)?;
    Ok(PhpValue::Array(
        native_context
            .get_engine_inspector()
            .read_static_variables(&function_subject.function_target),
    ))
}

/// `returnsReference(): bool`.
fn run_function_returns_reference(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Bool(function_description.returns_reference))
}

fn run_function_has_return_type(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Bool(function_description.return_type.is_some()))
}

fn run_function_get_return_type(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    match &function_description.return_type {
        Some(return_type) => make_type_object(native_context, return_type),
        None => Ok(PhpValue::Null),
    }
}

/// A built-in method's tentative return type (PHP 8.1+).
fn run_function_has_tentative_return_type(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Bool(
        function_description.tentative_return_type.is_some(),
    ))
}

fn run_function_get_tentative_return_type(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    match &function_description.tentative_return_type {
        Some(return_type) => make_type_object(native_context, return_type),
        None => Ok(PhpValue::Null),
    }
}

/// `ReflectionFunction::__construct(Closure|string $function)`
fn run_function_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_target = match native_context.read_argument(0) {
        PhpValue::Object(closure_object) => FunctionTarget::ClosureObject(closure_object),
        function_value => {
            let function_name = native_context.convert_to_string(&function_value)?;
            FunctionTarget::NamedFunction(function_name)
        }
    };
    let Some(function_description) = describe_target(native_context, &function_target) else {
        let FunctionTarget::NamedFunction(function_name) = &function_target else {
            return Err(make_retrieve_error());
        };
        return Err(create_reflection_error(format!(
            "Function {}() does not exist",
            function_name.convert_to_lossy_text()
        )));
    };
    let this_object = native_context
        .get_this_object()
        .ok_or_else(make_retrieve_error)?;
    this_object.write_property(
        PhpString::from("name"),
        PhpValue::String(function_description.function_name.clone()),
    );
    store_subject(
        &this_object,
        ReflectionSubject::FunctionSubject(FunctionSubject {
            function_target,
            function_description,
            reflected_class: None,
        }),
    );
    Ok(PhpValue::Null)
}

/// `isAnonymous(): bool`: a closure written as one.
fn run_function_is_anonymous(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Bool(is_real_closure(&function_description)))
}

/// `ReflectionFunction::invoke(mixed ...$args): mixed`
fn run_function_invoke(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_subject = read_function_subject(native_context)?;
    let argument_array = match native_context.read_argument(0) {
        PhpValue::Array(argument_array) => argument_array,
        _ => PhpArray::create_empty(),
    };
    native_context.get_engine_inspector().call_function_target(
        &function_subject.function_target,
        None,
        &argument_array,
    )
}

/// `ReflectionFunction::invokeArgs(array $args): mixed`
fn run_function_invoke_args(native_context: &mut dyn NativeContext) -> NativeResult {
    run_function_invoke(native_context)
}

/// `ReflectionFunction::getClosure(): Closure`
fn run_function_get_closure(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_subject = read_function_subject(native_context)?;
    native_context
        .get_engine_inspector()
        .make_target_closure(&function_subject.function_target, None)
}

/// php-src's `instantiate_reflection_method()`: a method from an object or
/// class and a name, or from `"Class::method"`.
fn find_reflected_method(
    native_context: &mut dyn NativeContext,
    class_argument: PhpValue,
    method_argument: Option<PhpString>,
) -> Result<(PhpString, PhpString, Option<ObjectHandle>), NativeError> {
    let mut reflected_object = None;
    let (class_name, method_name) = match (class_argument, method_argument) {
        (PhpValue::Object(class_object), Some(method_name)) => {
            reflected_object = Some(class_object.clone());
            (class_object.get_class_name(), method_name)
        }
        (PhpValue::Object(_), None) => {
            return Err(native_context.create_argument_error(
                "ValueError",
                2,
                "method",
                "cannot be null when argument #1 ($objectOrMethod) is an object",
            ));
        }
        (class_value, Some(method_name)) => {
            let class_name = native_context.convert_to_string(&class_value)?;
            (class_name, method_name)
        }
        (method_value, None) => {
            let method_text = native_context.convert_to_string(&method_value)?;
            let method_bytes = method_text.get_byte_slice();
            let Some(separator_position) = method_bytes
                .windows(2)
                .position(|byte_pair| byte_pair == b"::")
            else {
                let parameter_name = if native_context
                    .get_function_name()
                    .ends_with("createFromMethodName")
                {
                    "method"
                } else {
                    "objectOrMethod"
                };
                return Err(native_context.create_argument_error(
                    crate::REFLECTION_EXCEPTION_CLASS,
                    1,
                    parameter_name,
                    "must be a valid method name",
                ));
            };
            (
                PhpString::from(&method_bytes[..separator_position]),
                PhpString::from(&method_bytes[separator_position + 2..]),
            )
        }
    };
    let Some(class_description) = native_context
        .get_engine_inspector()
        .describe_class(class_name.get_byte_slice(), true)?
    else {
        return Err(create_reflection_error(format!(
            "Class \"{}\" does not exist",
            class_name.convert_to_lossy_text()
        )));
    };
    Ok((
        class_description.class_name.clone(),
        method_name,
        reflected_object,
    ))
}

/// php-src's `is_closure_invoke()` with `zend_get_closure_invoke_method()`:
/// `__invoke` of a closure object reflects the closure's own function,
/// named `Closure::__invoke`.
fn describe_closure_invoke(
    native_context: &mut dyn NativeContext,
    class_name: &PhpString,
    method_name: &PhpString,
    reflected_object: Option<&ObjectHandle>,
) -> Option<(FunctionTarget, Rc<FunctionDescription>)> {
    let closure_object = reflected_object?;
    if !class_name.get_byte_slice().eq_ignore_ascii_case(b"Closure")
        || !method_name
            .get_byte_slice()
            .eq_ignore_ascii_case(b"__invoke")
    {
        return None;
    }
    let function_target = FunctionTarget::ClosureObject(closure_object.clone());
    let mut function_description = native_context
        .get_engine_inspector()
        .describe_function(&function_target)?;
    function_description.function_name = PhpString::from("__invoke");
    function_description.declaring_class_name = Some(PhpString::from("Closure"));
    function_description.method_access = MemberAccess::PublicAccess;
    function_description.is_closure = false;
    Some((function_target, Rc::new(function_description)))
}

/// Fills a `ReflectionMethod` for a method of a class.
fn fill_method_object(
    native_context: &mut dyn NativeContext,
    method_object: &ObjectHandle,
    class_name: PhpString,
    method_name: PhpString,
    reflected_object: Option<ObjectHandle>,
) -> Result<(), NativeError> {
    let (function_target, function_description) = match describe_closure_invoke(
        native_context,
        &class_name,
        &method_name,
        reflected_object.as_ref(),
    ) {
        Some(closure_invoke) => closure_invoke,
        None => {
            let function_target = FunctionTarget::ClassMethod {
                class_name: class_name.clone(),
                method_name: method_name.clone(),
            };
            match describe_target(native_context, &function_target) {
                Some(function_description) => (function_target, function_description),
                None => {
                    return Err(create_reflection_error(format!(
                        "Method {}::{}() does not exist",
                        make_display_name(&class_name),
                        method_name.convert_to_lossy_text()
                    )));
                }
            }
        }
    };
    method_object.write_property(
        PhpString::from("name"),
        PhpValue::String(function_description.function_name.clone()),
    );
    if let Some(declaring_class_name) = &function_description.declaring_class_name {
        method_object.write_property(
            PhpString::from("class"),
            PhpValue::String(declaring_class_name.clone()),
        );
    }
    store_subject(
        method_object,
        ReflectionSubject::FunctionSubject(FunctionSubject {
            function_target,
            function_description,
            reflected_class: Some(class_name),
        }),
    );
    Ok(())
}

/// `ReflectionMethod::__construct(object|string $objectOrMethod, ?string
/// $method = null)`
fn run_method_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    if !native_context.is_argument_passed(1) {
        report_plain_deprecation(
            native_context,
            "Calling ReflectionMethod::__construct() with 1 argument is deprecated, use ReflectionMethod::createFromMethodName() instead",
        );
    }
    let class_argument = native_context.read_argument(0);
    let method_argument = native_context.read_optional_string_argument(1);
    let (class_name, method_name, reflected_object) =
        find_reflected_method(native_context, class_argument, method_argument)?;
    let this_object = native_context
        .get_this_object()
        .ok_or_else(make_retrieve_error)?;
    fill_method_object(
        native_context,
        &this_object,
        class_name,
        method_name,
        reflected_object,
    )?;
    Ok(PhpValue::Null)
}

/// `ReflectionMethod::createFromMethodName(string $method): static`
fn run_method_create_from_method_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let method_argument = native_context.read_argument(0);
    let (class_name, method_name, _) =
        find_reflected_method(native_context, method_argument, None)?;
    let object_class = native_context.get_called_class_name().map_or_else(
        || "ReflectionMethod".to_string(),
        |called_class| called_class.convert_to_lossy_text(),
    );
    let method_object = native_context.create_bare_object(&object_class)?;
    fill_method_object(
        native_context,
        &method_object,
        class_name,
        method_name,
        None,
    )?;
    Ok(PhpValue::Object(method_object))
}

fn run_method_is_public(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Bool(
        function_description.method_access == MemberAccess::PublicAccess,
    ))
}

fn run_method_is_private(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Bool(
        function_description.method_access == MemberAccess::PrivateAccess,
    ))
}

fn run_method_is_protected(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Bool(
        function_description.method_access == MemberAccess::ProtectedAccess,
    ))
}

fn run_method_is_abstract(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Bool(function_description.is_abstract))
}

fn run_method_is_final(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Bool(function_description.is_final))
}

/// `isConstructor(): bool`: the reflected class's constructor, declared
/// where this method is.
fn run_method_is_constructor(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_subject = read_function_subject(native_context)?;
    let function_description = &function_subject.function_description;
    if !function_description
        .function_name
        .get_byte_slice()
        .eq_ignore_ascii_case(b"__construct")
    {
        return Ok(PhpValue::Bool(false));
    }
    let Some(reflected_class) = &function_subject.reflected_class else {
        return Ok(PhpValue::Bool(false));
    };
    let class_description = native_context
        .get_engine_inspector()
        .describe_class(reflected_class.get_byte_slice(), false)?;
    Ok(PhpValue::Bool(class_description.is_some_and(
        |class_description| class_description.constructor_name.is_some(),
    )))
}

fn run_method_is_destructor(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Bool(
        function_description
            .function_name
            .get_byte_slice()
            .eq_ignore_ascii_case(b"__destruct"),
    ))
}

/// The method's modifier bits (php-src's `fn_flags`).
pub(crate) fn collect_method_modifiers(function_description: &FunctionDescription) -> i64 {
    let mut modifier_bits = match function_description.method_access {
        MemberAccess::PublicAccess => PUBLIC_MODIFIER,
        MemberAccess::ProtectedAccess => PROTECTED_MODIFIER,
        MemberAccess::PrivateAccess => PRIVATE_MODIFIER,
    };
    if function_description.is_static {
        modifier_bits |= STATIC_MODIFIER;
    }
    if function_description.is_abstract {
        modifier_bits |= ABSTRACT_MODIFIER;
    }
    if function_description.is_final {
        modifier_bits |= FINAL_MODIFIER;
    }
    modifier_bits
}

fn run_method_get_modifiers(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Int(collect_method_modifiers(
        &function_description,
    )))
}

/// The method's name as messages write it: `Class::method`.
fn describe_method_name(function_description: &FunctionDescription) -> String {
    format!(
        "{}::{}",
        function_description
            .declaring_class_name
            .as_ref()
            .map(make_display_name)
            .unwrap_or_default(),
        function_description.function_name.convert_to_lossy_text()
    )
}

/// The object an instance method runs on: given, and an instance of the
/// class that declares it.
fn check_method_object(
    native_context: &mut dyn NativeContext,
    function_description: &FunctionDescription,
    object_value: PhpValue,
    missing_error: NativeError,
) -> Result<ObjectHandle, NativeError> {
    let PhpValue::Object(method_object) = object_value else {
        return Err(missing_error);
    };
    let declaring_class = function_description
        .declaring_class_name
        .as_ref()
        .map(PhpString::convert_to_lossy_text)
        .unwrap_or_default();
    if !native_context.is_instance_of(&method_object, &declaring_class) {
        return Err(create_reflection_error(
            "Given object is not an instance of the class this method was declared in",
        ));
    }
    Ok(method_object)
}

/// `ReflectionMethod::getClosure(?object $object = null): Closure`
fn run_method_get_closure(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_subject = read_function_subject(native_context)?;
    let function_description = function_subject.function_description.clone();
    if function_description.is_abstract {
        return Err(create_reflection_error(format!(
            "Trying to create a closure from abstract method {}()",
            describe_method_name(&function_description)
        )));
    }
    if function_description.is_static {
        return native_context
            .get_engine_inspector()
            .make_target_closure(&function_subject.function_target, None);
    }
    let missing_error = native_context.create_argument_error(
        "ValueError",
        1,
        "object",
        "cannot be null for non-static methods",
    );
    let object_value = native_context.read_argument(0);
    let method_object = check_method_object(
        native_context,
        &function_description,
        object_value,
        missing_error,
    )?;
    native_context
        .get_engine_inspector()
        .make_target_closure(&function_subject.function_target, Some(method_object))
}

/// php-src's `reflection_method_invoke()`.
fn invoke_reflected_method(
    native_context: &mut dyn NativeContext,
    argument_array: PhpArray,
) -> NativeResult {
    let function_subject = read_function_subject(native_context)?;
    let function_description = function_subject.function_description.clone();
    if function_description.is_abstract {
        return Err(create_reflection_error(format!(
            "Trying to invoke abstract method {}()",
            describe_method_name(&function_description)
        )));
    }
    let this_object = if function_description.is_static {
        None
    } else {
        let missing_error = create_reflection_error(format!(
            "Trying to invoke non static method {}() without an object",
            describe_method_name(&function_description)
        ));
        let object_value = native_context.read_argument(0);
        Some(check_method_object(
            native_context,
            &function_description,
            object_value,
            missing_error,
        )?)
    };
    native_context.get_engine_inspector().call_function_target(
        &function_subject.function_target,
        this_object,
        &argument_array,
    )
}

/// `ReflectionMethod::invoke(?object $object, mixed ...$args): mixed`
fn run_method_invoke(native_context: &mut dyn NativeContext) -> NativeResult {
    let argument_array = match native_context.read_argument(1) {
        PhpValue::Array(argument_array) => argument_array,
        _ => PhpArray::create_empty(),
    };
    invoke_reflected_method(native_context, argument_array)
}

/// `ReflectionMethod::invokeArgs(?object $object, array $args): mixed`
fn run_method_invoke_args(native_context: &mut dyn NativeContext) -> NativeResult {
    run_method_invoke(native_context)
}

fn run_method_get_declaring_class(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    match &function_description.declaring_class_name {
        Some(declaring_class_name) => create_class_object(native_context, declaring_class_name),
        None => Ok(PhpValue::Null),
    }
}

fn run_method_has_prototype(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_description = read_function_subject(native_context)?.function_description;
    Ok(PhpValue::Bool(
        function_description.prototype_class_name.is_some(),
    ))
}

/// `getPrototype(): ReflectionMethod`: the method this one overrides or
/// implements first.
fn run_method_get_prototype(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_subject = read_function_subject(native_context)?;
    let function_description = &function_subject.function_description;
    let method_name = function_description.function_name.clone();
    if let Some(prototype_class_name) = function_description.prototype_class_name.clone()
        && let Some(method_object) =
            make_method_object(native_context, &prototype_class_name, &method_name, None)?
    {
        return Ok(method_object);
    }
    Err(create_reflection_error(format!(
        "Method {}::{} does not have a prototype",
        function_subject
            .reflected_class
            .as_ref()
            .map(make_display_name)
            .unwrap_or_default(),
        method_name.convert_to_lossy_text()
    )))
}

/// `setAccessible(bool $accessible): void` has no effect since PHP 8.1.
fn run_method_set_accessible(native_context: &mut dyn NativeContext) -> NativeResult {
    read_function_subject(native_context)?;
    Ok(PhpValue::Null)
}

/// `ReflectionParameter::__construct($function, int|string $param)`
fn run_parameter_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_argument = native_context.read_argument(0);
    let function_argument_object = match &function_argument {
        PhpValue::Array(callable_items) => match callable_items
            .get_value(&ArrayKey::Int(0))
            .map(PhpValue::resolve_reference)
        {
            Some(PhpValue::Object(callable_object)) => Some(callable_object),
            _ => None,
        },
        _ => None,
    };
    let function_target = match function_argument {
        PhpValue::String(function_name) => FunctionTarget::NamedFunction(function_name),
        PhpValue::Array(callable_items) => {
            let (Some(class_value), Some(method_value)) = (
                callable_items.get_value(&ArrayKey::Int(0)).cloned(),
                callable_items.get_value(&ArrayKey::Int(1)).cloned(),
            ) else {
                return Err(create_reflection_error(
                    "Expected array($object, $method) or array($classname, $method)",
                ));
            };
            let class_name = match class_value.resolve_reference() {
                PhpValue::Object(class_object) => class_object.get_class_name(),
                class_value => {
                    let class_name = native_context.convert_to_string(&class_value)?;
                    match native_context
                        .get_engine_inspector()
                        .describe_class(class_name.get_byte_slice(), true)?
                    {
                        Some(class_description) => class_description.class_name.clone(),
                        None => {
                            return Err(create_reflection_error(format!(
                                "Class \"{}\" does not exist",
                                class_name.convert_to_lossy_text()
                            )));
                        }
                    }
                }
            };
            let method_name =
                native_context.convert_to_string(&method_value.resolve_reference())?;
            FunctionTarget::ClassMethod {
                class_name,
                method_name,
            }
        }
        PhpValue::Object(callable_object) => {
            if native_context.is_instance_of(&callable_object, "Closure") {
                FunctionTarget::ClosureObject(callable_object)
            } else {
                FunctionTarget::ClassMethod {
                    class_name: callable_object.get_class_name(),
                    method_name: PhpString::from("__invoke"),
                }
            }
        }
        other_value => {
            let type_text = crate::class_reflection::describe_value_name(&other_value);
            return Err(native_context.create_argument_error(
                crate::REFLECTION_EXCEPTION_CLASS,
                1,
                "function",
                &format!(
                    "must be a string, an array(class, method), or a callable object, {type_text} given"
                ),
            ));
        }
    };
    // `[$closure, '__invoke']` reflects the closure, as `Closure::__invoke`.
    let closure_invoke = match (&function_target, &function_argument_object) {
        (
            FunctionTarget::ClassMethod {
                class_name,
                method_name,
            },
            Some(callable_object),
        ) => describe_closure_invoke(
            native_context,
            class_name,
            method_name,
            Some(callable_object),
        ),
        _ => None,
    };
    let (function_target, function_description) = match closure_invoke {
        Some((closure_target, closure_description)) => (closure_target, Some(closure_description)),
        None => {
            let function_description = describe_target(native_context, &function_target);
            (function_target, function_description)
        }
    };
    let Some(function_description) = function_description else {
        return Err(match &function_target {
            FunctionTarget::NamedFunction(function_name) => create_reflection_error(format!(
                "Function {}() does not exist",
                function_name.convert_to_lossy_text()
            )),
            FunctionTarget::ClassMethod {
                class_name,
                method_name,
            } => create_reflection_error(format!(
                "Method {}::{}() does not exist",
                make_display_name(class_name),
                method_name.convert_to_lossy_text()
            )),
            FunctionTarget::ClosureObject(_) | FunctionTarget::PropertyHook { .. } => {
                make_retrieve_error()
            }
        });
    };
    let parameter_index =
        match native_context.read_argument(1) {
            PhpValue::Int(parameter_position) => {
                if parameter_position < 0 {
                    return Err(native_context.create_argument_error(
                        "ValueError",
                        2,
                        "param",
                        "must be greater than or equal to 0",
                    ));
                }
                if parameter_position as usize >= function_description.parameter_items.len() {
                    return Err(create_reflection_error(
                        "The parameter specified by its offset could not be found",
                    ));
                }
                parameter_position as usize
            }
            parameter_value => {
                let parameter_name = native_context.convert_to_string(&parameter_value)?;
                match function_description.parameter_items.iter().position(
                    |parameter_description| parameter_description.parameter_name == parameter_name,
                ) {
                    Some(parameter_index) => parameter_index,
                    None => {
                        return Err(create_reflection_error(
                            "The parameter specified by its name could not be found",
                        ));
                    }
                }
            }
        };
    let reflected_class = match &function_target {
        FunctionTarget::ClassMethod { class_name, .. } => Some(class_name.clone()),
        _ => function_description.declaring_class_name.clone(),
    };
    let this_object = native_context
        .get_this_object()
        .ok_or_else(make_retrieve_error)?;
    this_object.write_property(
        PhpString::from("name"),
        PhpValue::String(
            function_description.parameter_items[parameter_index]
                .parameter_name
                .clone(),
        ),
    );
    store_subject(
        &this_object,
        ReflectionSubject::ParameterSubject(ParameterSubject {
            function_subject: FunctionSubject {
                function_target,
                function_description,
                reflected_class,
            },
            parameter_index,
        }),
    );
    Ok(PhpValue::Null)
}

/// The reflected parameter's description.
fn read_parameter(
    native_context: &dyn NativeContext,
) -> Result<(ParameterSubject, nphp_ext_api::ParameterDescription), NativeError> {
    let parameter_subject = read_parameter_subject(native_context)?;
    let parameter_description = parameter_subject
        .function_subject
        .function_description
        .parameter_items[parameter_subject.parameter_index]
        .clone();
    Ok((parameter_subject, parameter_description))
}

fn run_parameter_get_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, parameter_description) = read_parameter(native_context)?;
    Ok(PhpValue::String(parameter_description.parameter_name))
}

fn run_parameter_is_passed_by_reference(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, parameter_description) = read_parameter(native_context)?;
    Ok(PhpValue::Bool(
        parameter_description.is_by_reference || parameter_description.is_prefer_reference,
    ))
}

fn run_parameter_can_be_passed_by_value(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, parameter_description) = read_parameter(native_context)?;
    Ok(PhpValue::Bool(
        !parameter_description.is_by_reference || parameter_description.is_prefer_reference,
    ))
}

/// `getDeclaringFunction(): ReflectionFunctionAbstract`: a
/// `ReflectionMethod` for a method, else a `ReflectionFunction`.
fn run_parameter_get_declaring_function(native_context: &mut dyn NativeContext) -> NativeResult {
    let (parameter_subject, _) = read_parameter(native_context)?;
    let function_subject = parameter_subject.function_subject;
    let function_description = function_subject.function_description.clone();
    // A closure with a class scope is reflected as a method of it.
    let declaring_class_name = match (
        &function_description.declaring_class_name,
        &function_subject.function_target,
    ) {
        (Some(declaring_class_name), _) => Some(declaring_class_name.clone()),
        (None, FunctionTarget::ClosureObject(closure_object)) => native_context
            .get_engine_inspector()
            .describe_closure(closure_object)
            .and_then(|closure_description| closure_description.scope_class_name),
        (None, _) => None,
    };
    let Some(declaring_class_name) = declaring_class_name else {
        return make_function_object(native_context, function_subject);
    };
    let method_object = make_reflection_object(
        native_context,
        "ReflectionMethod",
        ReflectionSubject::FunctionSubject(function_subject),
        Some(function_description.function_name.clone()),
        Some(declaring_class_name),
    )?;
    Ok(PhpValue::Object(method_object))
}

/// `getDeclaringClass(): ?ReflectionClass`: the method's class, or a
/// closure's scope (php-src reads `fptr->common.scope`).
fn run_parameter_get_declaring_class(native_context: &mut dyn NativeContext) -> NativeResult {
    let (parameter_subject, _) = read_parameter(native_context)?;
    let function_subject = &parameter_subject.function_subject;
    let declaring_class_name = match &function_subject.function_description.declaring_class_name {
        Some(declaring_class_name) => Some(declaring_class_name.clone()),
        None => find_closure_object(function_subject).and_then(|closure_object| {
            native_context
                .get_engine_inspector()
                .describe_closure(&closure_object)
                .and_then(|closure_description| closure_description.scope_class_name)
        }),
    };
    match declaring_class_name {
        Some(declaring_class_name) => create_class_object(native_context, &declaring_class_name),
        None => Ok(PhpValue::Null),
    }
}

/// `getClass(): ?ReflectionClass` (deprecated): the class a single-class
/// type names.
fn run_parameter_get_class(native_context: &mut dyn NativeContext) -> NativeResult {
    let (parameter_subject, parameter_description) = read_parameter(native_context)?;
    let Some(parameter_type) = &parameter_description.parameter_type else {
        return Ok(PhpValue::Null);
    };
    let class_parts: Vec<&PhpString> = parameter_type
        .part_items
        .iter()
        .filter_map(|type_part| match type_part {
            nphp_ext_api::TypePart::ClassPart(class_name) => Some(class_name),
            _ => None,
        })
        .collect();
    let [class_name] = class_parts.as_slice() else {
        return Ok(PhpValue::Null);
    };
    // A closure's class is its scope.
    let declaring_class = match (
        &parameter_subject
            .function_subject
            .function_description
            .declaring_class_name,
        &parameter_subject.function_subject.function_target,
    ) {
        (Some(declaring_class), _) => Some(declaring_class.clone()),
        (None, FunctionTarget::ClosureObject(closure_object)) => native_context
            .get_engine_inspector()
            .describe_closure(closure_object)
            .and_then(|closure_description| closure_description.scope_class_name),
        (None, _) => None,
    };
    let class_bytes = class_name.get_byte_slice();
    let target_class = if class_bytes.eq_ignore_ascii_case(b"self") {
        match declaring_class {
            Some(declaring_class) => declaring_class,
            None => {
                return Err(create_reflection_error(
                    "Parameter uses \"self\" as type but function is not a class member",
                ));
            }
        }
    } else if class_bytes.eq_ignore_ascii_case(b"parent") {
        let Some(declaring_class) = declaring_class else {
            return Err(create_reflection_error(
                "Parameter uses \"parent\" as type but function is not a class member",
            ));
        };
        let parent_name = native_context
            .get_engine_inspector()
            .describe_class(declaring_class.get_byte_slice(), false)?
            .and_then(|class_description| class_description.parent_name);
        match parent_name {
            Some(parent_name) => parent_name,
            None => {
                return Err(create_reflection_error(
                    "Parameter uses \"parent\" as type although class does not have a parent",
                ));
            }
        }
    } else {
        (*class_name).clone()
    };
    match native_context
        .get_engine_inspector()
        .describe_class(target_class.get_byte_slice(), true)?
    {
        Some(class_description) => {
            create_class_object(native_context, &class_description.class_name)
        }
        None => Err(create_coded_reflection_error(
            native_context,
            format!(
                "Class \"{}\" does not exist",
                make_display_name(&target_class)
            ),
            0,
        )),
    }
}

fn run_parameter_has_type(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, parameter_description) = read_parameter(native_context)?;
    Ok(PhpValue::Bool(
        parameter_description.parameter_type.is_some(),
    ))
}

fn run_parameter_get_type(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, parameter_description) = read_parameter(native_context)?;
    match &parameter_description.parameter_type {
        Some(parameter_type) => make_type_object(native_context, parameter_type),
        None => Ok(PhpValue::Null),
    }
}

/// Whether the type is exactly one built-in type (besides `null`).
fn has_only_builtin(
    parameter_description: &nphp_ext_api::ParameterDescription,
    builtin_name: &str,
) -> bool {
    parameter_description
        .parameter_type
        .as_ref()
        .is_some_and(|parameter_type| {
            let other_parts: Vec<_> = parameter_type
                .part_items
                .iter()
                .filter(|type_part| **type_part != nphp_ext_api::TypePart::BuiltinPart("null"))
                .collect();
            matches!(
                other_parts.as_slice(),
                [nphp_ext_api::TypePart::BuiltinPart(part_name)] if *part_name == builtin_name
            )
        })
}

fn run_parameter_is_array(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, parameter_description) = read_parameter(native_context)?;
    Ok(PhpValue::Bool(has_only_builtin(
        &parameter_description,
        "array",
    )))
}

fn run_parameter_is_callable(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, parameter_description) = read_parameter(native_context)?;
    Ok(PhpValue::Bool(has_only_builtin(
        &parameter_description,
        "callable",
    )))
}

fn run_parameter_allows_null(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, parameter_description) = read_parameter(native_context)?;
    Ok(PhpValue::Bool(
        parameter_description
            .parameter_type
            .as_ref()
            .is_none_or(|parameter_type| parameter_type.allows_null),
    ))
}

fn run_parameter_get_position(native_context: &mut dyn NativeContext) -> NativeResult {
    let (parameter_subject, _) = read_parameter(native_context)?;
    Ok(PhpValue::Int(parameter_subject.parameter_index as i64))
}

/// `isOptional(): bool`: not one of the parameters up to the last
/// required one.
fn run_parameter_is_optional(native_context: &mut dyn NativeContext) -> NativeResult {
    let (parameter_subject, _) = read_parameter(native_context)?;
    let required_count =
        count_required_parameters(&parameter_subject.function_subject.function_description);
    Ok(PhpValue::Bool(
        parameter_subject.parameter_index >= required_count,
    ))
}

fn run_parameter_is_default_value_available(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let (_, parameter_description) = read_parameter(native_context)?;
    Ok(PhpValue::Bool(parameter_description.has_default_value))
}

/// The parameter, which must have a default value.
fn read_defaulted_parameter(
    native_context: &dyn NativeContext,
) -> Result<(ParameterSubject, nphp_ext_api::ParameterDescription), NativeError> {
    let (parameter_subject, parameter_description) = read_parameter(native_context)?;
    if !parameter_description.has_default_value {
        return Err(create_reflection_error(
            "Internal error: Failed to retrieve the default value",
        ));
    }
    Ok((parameter_subject, parameter_description))
}

/// `getDefaultValue(): mixed`, computed in the function's class scope.
fn run_parameter_get_default_value(native_context: &mut dyn NativeContext) -> NativeResult {
    let (parameter_subject, _) = read_defaulted_parameter(native_context)?;
    native_context
        .get_engine_inspector()
        .evaluate_parameter_default(
            &parameter_subject.function_subject.function_target,
            parameter_subject.parameter_index,
        )
}

fn run_parameter_is_default_value_constant(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, parameter_description) = read_defaulted_parameter(native_context)?;
    Ok(PhpValue::Bool(
        parameter_description.default_constant_name.is_some(),
    ))
}

fn run_parameter_get_default_value_constant_name(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let (_, parameter_description) = read_defaulted_parameter(native_context)?;
    Ok(parameter_description
        .default_constant_name
        .map_or(PhpValue::Null, PhpValue::String))
}

fn run_parameter_is_variadic(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, parameter_description) = read_parameter(native_context)?;
    Ok(PhpValue::Bool(parameter_description.is_variadic))
}

fn run_parameter_is_promoted(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, parameter_description) = read_parameter(native_context)?;
    Ok(PhpValue::Bool(parameter_description.is_promoted))
}
