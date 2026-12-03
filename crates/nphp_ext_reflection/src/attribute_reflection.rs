//! `ReflectionAttribute`, the `getAttributes()` of every reflector, and
//! the enum reflectors (`ReflectionEnum`, `ReflectionEnumUnitCase`,
//! `ReflectionEnumBackedCase`).

use std::rc::Rc;

use nphp_ext_api::{
    AttributeDescription, ClassKind, FunctionTarget, MemberAccess, NativeContext,
    NativeContextShortcut, NativeError, NativeHandler, NativeResult, PhpArray, PhpString, PhpValue,
    TypeDescription, TypePart,
};

use crate::class_reflection::{create_class_object, describe_value_name, is_class_subtype};
use crate::member_reflection::construct_constant_object;
use crate::type_reflection::make_type_object;
use crate::{
    ClassSubject, ConstantSubject, ReflectionSubject, create_coded_reflection_error,
    create_reflection_error, make_display_name, make_list_value, make_reflection_object,
    read_this_subject,
};

/// `ReflectionAttribute::IS_INSTANCEOF`.
const INSTANCEOF_FLAG: i64 = 2;
/// `Attribute::TARGET_ALL` and `Attribute::IS_REPEATABLE`.
const TARGET_ALL_FLAG: i64 = 127;
const REPEATABLE_FLAG: i64 = 128;

pub(crate) const ATTRIBUTE_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("ReflectionAttribute", "getName", run_attribute_get_name),
    ("ReflectionAttribute", "getTarget", run_attribute_get_target),
    (
        "ReflectionAttribute",
        "isRepeated",
        run_attribute_is_repeated,
    ),
    (
        "ReflectionAttribute",
        "getArguments",
        run_attribute_get_arguments,
    ),
    (
        "ReflectionAttribute",
        "newInstance",
        run_attribute_new_instance,
    ),
    ("ReflectionClass", "getAttributes", run_class_get_attributes),
    (
        "ReflectionFunctionAbstract",
        "getAttributes",
        run_function_get_attributes,
    ),
    (
        "ReflectionParameter",
        "getAttributes",
        run_parameter_get_attributes,
    ),
    (
        "ReflectionProperty",
        "getAttributes",
        run_property_get_attributes,
    ),
    (
        "ReflectionClassConstant",
        "getAttributes",
        run_constant_get_attributes,
    ),
    ("ReflectionEnum", "__construct", run_enum_construct),
    ("ReflectionEnum", "hasCase", run_enum_has_case),
    ("ReflectionEnum", "getCase", run_enum_get_case),
    ("ReflectionEnum", "getCases", run_enum_get_cases),
    ("ReflectionEnum", "isBacked", run_enum_is_backed),
    (
        "ReflectionEnum",
        "getBackingType",
        run_enum_get_backing_type,
    ),
    (
        "ReflectionEnumUnitCase",
        "__construct",
        run_unit_case_construct,
    ),
    ("ReflectionEnumUnitCase", "getEnum", run_unit_case_get_enum),
    (
        "ReflectionEnumBackedCase",
        "__construct",
        run_backed_case_construct,
    ),
    (
        "ReflectionEnumBackedCase",
        "getBackingValue",
        run_backed_case_get_backing_value,
    ),
];

fn make_retrieve_error() -> NativeError {
    NativeError::create_throw(
        "Error",
        "Internal error: Failed to retrieve the reflection object",
    )
}

/// php-src's `reflect_attributes()`: the attributes of a declaration,
/// filtered by `?string $name` (or, with `IS_INSTANCEOF`, by class).
pub(crate) fn collect_attribute_objects(
    native_context: &mut dyn NativeContext,
    attribute_items: &[AttributeDescription],
) -> NativeResult {
    let filter_name = native_context.read_optional_string_argument(0);
    let filter_flags = native_context.read_int_argument(1);
    if filter_flags & !INSTANCEOF_FLAG != 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "flags",
            "must be a valid attribute filter flag",
        ));
    }
    let base_class = match (&filter_name, filter_flags & INSTANCEOF_FLAG != 0) {
        (Some(filter_name), true) => match native_context
            .get_engine_inspector()
            .describe_class(filter_name.get_byte_slice(), true)?
        {
            Some(base_description) => Some(base_description.class_name),
            None => {
                return Err(NativeError::create_throw(
                    "Error",
                    format!(
                        "Class \"{}\" not found",
                        filter_name.convert_to_lossy_text()
                    ),
                ));
            }
        },
        _ => None,
    };
    let mut attribute_objects = Vec::new();
    for attribute_description in attribute_items {
        if let (Some(filter_name), None) = (&filter_name, &base_class)
            && !attribute_description
                .attribute_name
                .get_byte_slice()
                .eq_ignore_ascii_case(filter_name.get_byte_slice())
        {
            continue;
        }
        if let Some(base_class) = &base_class {
            // A class that can't be loaded is left out.
            let Some(attribute_class) = native_context
                .get_engine_inspector()
                .describe_class(attribute_description.attribute_name.get_byte_slice(), true)?
            else {
                continue;
            };
            if !is_class_subtype(native_context, &attribute_class, base_class)? {
                continue;
            }
        }
        let attribute_object = make_reflection_object(
            native_context,
            "ReflectionAttribute",
            ReflectionSubject::AttributeSubject(Rc::new(attribute_description.clone())),
            Some(attribute_description.attribute_name.clone()),
            None,
        )?;
        attribute_objects.push(PhpValue::Object(attribute_object));
    }
    Ok(make_list_value(attribute_objects))
}

/// `ReflectionClass::getAttributes(?string $name = null, int $flags = 0):
/// array`
fn run_class_get_attributes(native_context: &mut dyn NativeContext) -> NativeResult {
    let ReflectionSubject::ClassSubject(class_subject) = read_this_subject(native_context)? else {
        return Err(make_retrieve_error());
    };
    collect_attribute_objects(
        native_context,
        &class_subject.class_description.attribute_items,
    )
}

/// `ReflectionFunctionAbstract::getAttributes(?string $name = null, int
/// $flags = 0): array`
fn run_function_get_attributes(native_context: &mut dyn NativeContext) -> NativeResult {
    let ReflectionSubject::FunctionSubject(function_subject) = read_this_subject(native_context)?
    else {
        return Err(make_retrieve_error());
    };
    collect_attribute_objects(
        native_context,
        &function_subject.function_description.attribute_items,
    )
}

/// `ReflectionParameter::getAttributes(?string $name = null, int $flags =
/// 0): array`
fn run_parameter_get_attributes(native_context: &mut dyn NativeContext) -> NativeResult {
    let ReflectionSubject::ParameterSubject(parameter_subject) = read_this_subject(native_context)?
    else {
        return Err(make_retrieve_error());
    };
    let attribute_items = parameter_subject
        .function_subject
        .function_description
        .parameter_items[parameter_subject.parameter_index]
        .attribute_items
        .clone();
    collect_attribute_objects(native_context, &attribute_items)
}

/// `ReflectionProperty::getAttributes(?string $name = null, int $flags =
/// 0): array` (none for a dynamic property)
fn run_property_get_attributes(native_context: &mut dyn NativeContext) -> NativeResult {
    let ReflectionSubject::PropertySubject(property_subject) = read_this_subject(native_context)?
    else {
        return Err(make_retrieve_error());
    };
    let attribute_items = property_subject
        .property_description
        .map(|property_description| property_description.attribute_items.clone())
        .unwrap_or_default();
    collect_attribute_objects(native_context, &attribute_items)
}

/// `ReflectionClassConstant::getAttributes(?string $name = null, int
/// $flags = 0): array`
fn run_constant_get_attributes(native_context: &mut dyn NativeContext) -> NativeResult {
    let ReflectionSubject::ConstantSubject(constant_subject) = read_this_subject(native_context)?
    else {
        return Err(make_retrieve_error());
    };
    collect_attribute_objects(
        native_context,
        &constant_subject.constant_description.attribute_items,
    )
}

/// What a `ReflectionAttribute` reflects.
fn read_attribute_subject(
    native_context: &dyn NativeContext,
) -> Result<Rc<AttributeDescription>, NativeError> {
    match read_this_subject(native_context)? {
        ReflectionSubject::AttributeSubject(attribute_description) => Ok(attribute_description),
        _ => Err(make_retrieve_error()),
    }
}

fn run_attribute_get_name(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::String(
        read_attribute_subject(native_context)?
            .attribute_name
            .clone(),
    ))
}

fn run_attribute_get_target(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(
        read_attribute_subject(native_context)?.attribute_target,
    ))
}

fn run_attribute_is_repeated(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_attribute_subject(native_context)?.is_repeated,
    ))
}

/// `getArguments(): array`: positional arguments by position, named ones
/// by name.
fn run_attribute_get_arguments(native_context: &mut dyn NativeContext) -> NativeResult {
    let attribute_description = read_attribute_subject(native_context)?;
    Ok(PhpValue::Array(
        native_context
            .get_engine_inspector()
            .evaluate_attribute_arguments(&attribute_description)?,
    ))
}

/// php-src's `zend_get_attribute_target_names()`: "class, method".
fn describe_attribute_targets(target_flags: i64) -> String {
    const TARGET_NAME_ITEMS: [&str; 7] = [
        "class",
        "function",
        "method",
        "property",
        "class constant",
        "parameter",
        "constant",
    ];
    TARGET_NAME_ITEMS
        .iter()
        .enumerate()
        .filter(|(target_index, _)| target_flags & (1 << target_index) != 0)
        .map(|(_, target_name)| *target_name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// `newInstance(): object`: the attribute class, checked as php-src checks
/// it (an attribute class, allowed on this target, not repeated unless
/// repeatable), made with the arguments.
fn run_attribute_new_instance(native_context: &mut dyn NativeContext) -> NativeResult {
    let attribute_description = read_attribute_subject(native_context)?;
    let attribute_text = attribute_description.attribute_name.convert_to_lossy_text();
    let Some(class_description) = native_context
        .get_engine_inspector()
        .describe_class(attribute_description.attribute_name.get_byte_slice(), true)?
    else {
        return Err(NativeError::create_throw(
            "Error",
            format!("Attribute class \"{attribute_text}\" not found"),
        ));
    };
    let Some(marker_attribute) = class_description
        .attribute_items
        .iter()
        .find(|class_attribute| {
            class_attribute
                .attribute_name
                .get_byte_slice()
                .eq_ignore_ascii_case(b"Attribute")
        })
        .cloned()
    else {
        return Err(NativeError::create_throw(
            "Error",
            format!("Attempting to use non-attribute class \"{attribute_text}\" as attribute"),
        ));
    };
    // php-src's `zend_attribute_attribute_get_flags()`.
    let attribute_flags = if marker_attribute.argument_name_items.is_empty() {
        TARGET_ALL_FLAG
    } else {
        let marker_arguments = native_context
            .get_engine_inspector()
            .evaluate_attribute_arguments(&marker_attribute)?;
        match marker_arguments.iterate_entry_items().next() {
            Some((_, PhpValue::Int(attribute_flags))) => {
                if attribute_flags & !(TARGET_ALL_FLAG | REPEATABLE_FLAG) != 0 {
                    return Err(NativeError::create_throw(
                        "Error",
                        "Invalid attribute flags specified",
                    ));
                }
                *attribute_flags
            }
            Some((_, other_value)) => {
                return Err(NativeError::create_throw(
                    "Error",
                    format!(
                        "Attribute::__construct(): Argument #1 ($flags) must be of type int, {} given",
                        describe_value_name(other_value)
                    ),
                ));
            }
            None => TARGET_ALL_FLAG,
        }
    };
    if attribute_description.attribute_target & attribute_flags == 0 {
        return Err(NativeError::create_throw(
            "Error",
            format!(
                "Attribute \"{attribute_text}\" cannot target {} (allowed targets: {})",
                describe_attribute_targets(attribute_description.attribute_target),
                describe_attribute_targets(attribute_flags)
            ),
        ));
    }
    if !class_description.is_internal
        && attribute_flags & REPEATABLE_FLAG == 0
        && attribute_description.is_repeated
    {
        return Err(NativeError::create_throw(
            "Error",
            format!("Attribute \"{attribute_text}\" must not be repeated"),
        ));
    }
    let argument_array = native_context
        .get_engine_inspector()
        .evaluate_attribute_arguments(&attribute_description)?;
    create_attribute_object(
        native_context,
        &attribute_description,
        &class_description,
        &argument_array,
    )
}

/// php-src's `object_init_with_constructor()`: the object, then its
/// constructor with the arguments; without a constructor, named
/// arguments are an error and positional ones are ignored.
fn create_attribute_object(
    native_context: &mut dyn NativeContext,
    attribute_description: &AttributeDescription,
    class_description: &nphp_ext_api::ClassDescription,
    argument_array: &PhpArray,
) -> NativeResult {
    let class_text = class_description.class_name.convert_to_lossy_text();
    let Some(constructor_name) = class_description.constructor_name.clone() else {
        if let Some((nphp_ext_api::ArrayKey::String(argument_name), _)) = argument_array
            .iterate_entry_items()
            .find(|(argument_key, _)| matches!(argument_key, nphp_ext_api::ArrayKey::String(_)))
        {
            return Err(NativeError::create_throw(
                "Error",
                format!(
                    "Unknown named parameter ${}",
                    argument_name.convert_to_lossy_text()
                ),
            ));
        }
        return Ok(PhpValue::Object(
            native_context.create_bare_object(&class_text)?,
        ));
    };
    let constructor_target = FunctionTarget::ClassMethod {
        class_name: class_description.class_name.clone(),
        method_name: constructor_name,
    };
    if let Some(constructor_description) = native_context
        .get_engine_inspector()
        .describe_function(&constructor_target)
        && constructor_description.method_access != MemberAccess::PublicAccess
    {
        let access_word = match constructor_description.method_access {
            MemberAccess::PrivateAccess => "private",
            _ => "protected",
        };
        return Err(NativeError::create_throw(
            "Error",
            format!(
                "Call to {access_word} {}::__construct() from global scope",
                make_display_name(&class_description.class_name)
            ),
        ));
    }
    let new_object = native_context.create_bare_object(&class_text)?;
    let construct_result = native_context.get_engine_inspector().call_from_attribute(
        attribute_description,
        &constructor_target,
        Some(new_object.clone()),
        argument_array,
    );
    if construct_result.is_err() {
        new_object.mark_destructed();
    }
    construct_result?;
    Ok(PhpValue::Object(new_object))
}

/// What a `ReflectionEnum` reflects.
fn read_enum_subject(native_context: &dyn NativeContext) -> Result<ClassSubject, NativeError> {
    match read_this_subject(native_context)? {
        ReflectionSubject::ClassSubject(class_subject) => Ok(class_subject),
        _ => Err(make_retrieve_error()),
    }
}

/// `ReflectionEnum::__construct(object|string $objectOrClass)`: a class
/// that must be an enum.
fn run_enum_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    crate::class_reflection::construct_class_object(native_context, false)?;
    let class_subject = read_enum_subject(native_context)?;
    if class_subject.class_description.class_kind != ClassKind::EnumKind {
        return Err(create_coded_reflection_error(
            native_context,
            format!(
                "Class \"{}\" is not an enum",
                make_display_name(&class_subject.class_description.class_name)
            ),
            -1,
        ));
    }
    Ok(PhpValue::Null)
}

/// `hasCase(string $name): bool`
fn run_enum_has_case(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_subject = read_enum_subject(native_context)?;
    let case_name = native_context.read_string_argument(0);
    Ok(PhpValue::Bool(
        class_subject
            .class_description
            .enum_case_items
            .contains(&case_name),
    ))
}

/// php-src's `reflection_enum_case_factory()`: a `ReflectionEnumBackedCase`
/// for a backed enum's case, else a `ReflectionEnumUnitCase`.
fn make_case_object(
    native_context: &mut dyn NativeContext,
    class_subject: &ClassSubject,
    case_name: &PhpString,
) -> NativeResult {
    let class_description = &class_subject.class_description;
    let Some(constant_description) = native_context.get_engine_inspector().describe_constant(
        class_description.class_name.get_byte_slice(),
        case_name.get_byte_slice(),
    ) else {
        return Ok(PhpValue::Null);
    };
    let object_class = if class_description.enum_backing_type.is_some() {
        "ReflectionEnumBackedCase"
    } else {
        "ReflectionEnumUnitCase"
    };
    let class_value = constant_description.declaring_class_name.clone();
    let case_object = make_reflection_object(
        native_context,
        object_class,
        ReflectionSubject::ConstantSubject(ConstantSubject {
            constant_description: Rc::new(constant_description),
        }),
        Some(case_name.clone()),
        Some(class_value),
    )?;
    Ok(PhpValue::Object(case_object))
}

/// `getCase(string $name): ReflectionEnumUnitCase`
fn run_enum_get_case(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_subject = read_enum_subject(native_context)?;
    let case_name = native_context.read_string_argument(0);
    let class_description = &class_subject.class_description;
    if !class_description.constant_name_items.contains(&case_name) {
        return Err(create_reflection_error(format!(
            "Case {}::{} does not exist",
            make_display_name(&class_description.class_name),
            case_name.convert_to_lossy_text()
        )));
    }
    if !class_description.enum_case_items.contains(&case_name) {
        return Err(create_reflection_error(format!(
            "{}::{} is not a case",
            make_display_name(&class_description.class_name),
            case_name.convert_to_lossy_text()
        )));
    }
    make_case_object(native_context, &class_subject, &case_name)
}

/// `getCases(): array`, in declaration order.
fn run_enum_get_cases(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_subject = read_enum_subject(native_context)?;
    let mut case_objects = Vec::new();
    for case_name in &class_subject.class_description.enum_case_items {
        case_objects.push(make_case_object(native_context, &class_subject, case_name)?);
    }
    Ok(make_list_value(case_objects))
}

fn run_enum_is_backed(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_subject = read_enum_subject(native_context)?;
    Ok(PhpValue::Bool(
        class_subject.class_description.enum_backing_type.is_some(),
    ))
}

/// `getBackingType(): ?ReflectionNamedType`
fn run_enum_get_backing_type(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_subject = read_enum_subject(native_context)?;
    let Some(backing_type) = class_subject.class_description.enum_backing_type else {
        return Ok(PhpValue::Null);
    };
    make_type_object(
        native_context,
        &TypeDescription {
            type_text: backing_type.to_string(),
            allows_null: false,
            part_items: vec![TypePart::BuiltinPart(backing_type)],
        },
    )
}

/// What a `ReflectionEnumUnitCase` reflects.
fn read_case_subject(native_context: &dyn NativeContext) -> Result<ConstantSubject, NativeError> {
    match read_this_subject(native_context)? {
        ReflectionSubject::ConstantSubject(constant_subject) => Ok(constant_subject),
        _ => Err(make_retrieve_error()),
    }
}

/// `ReflectionEnumUnitCase::__construct(object|string $class, string
/// $constant)`: a constant that must be a case.
fn run_unit_case_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    construct_constant_object(native_context)?;
    let constant_description = read_case_subject(native_context)?.constant_description;
    if !constant_description.is_enum_case {
        return Err(create_reflection_error(format!(
            "Constant {}::{} is not a case",
            make_display_name(&constant_description.declaring_class_name),
            constant_description.constant_name.convert_to_lossy_text()
        )));
    }
    Ok(PhpValue::Null)
}

/// `getEnum(): ReflectionEnum`
fn run_unit_case_get_enum(native_context: &mut dyn NativeContext) -> NativeResult {
    let constant_description = read_case_subject(native_context)?.constant_description;
    create_class_object(native_context, &constant_description.declaring_class_name)
}

/// `ReflectionEnumBackedCase::__construct(object|string $class, string
/// $constant)`: a case of a backed enum.
fn run_backed_case_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    run_unit_case_construct(native_context)?;
    let constant_description = read_case_subject(native_context)?.constant_description;
    let is_backed = native_context
        .get_engine_inspector()
        .describe_class(
            constant_description.declaring_class_name.get_byte_slice(),
            false,
        )?
        .is_some_and(|class_description| class_description.enum_backing_type.is_some());
    if !is_backed {
        return Err(create_reflection_error(format!(
            "Enum case {}::{} is not a backed case",
            make_display_name(&constant_description.declaring_class_name),
            constant_description.constant_name.convert_to_lossy_text()
        )));
    }
    Ok(PhpValue::Null)
}

/// `getBackingValue(): int|string`: the case object's `value`.
fn run_backed_case_get_backing_value(native_context: &mut dyn NativeContext) -> NativeResult {
    let constant_description = read_case_subject(native_context)?.constant_description;
    let case_value = native_context.get_engine_inspector().read_constant_value(
        constant_description.declaring_class_name.get_byte_slice(),
        constant_description.constant_name.get_byte_slice(),
    )?;
    let PhpValue::Object(case_object) = case_value else {
        return Ok(PhpValue::Null);
    };
    Ok(case_object
        .read_property(&PhpString::from("value"))
        .unwrap_or(PhpValue::Null))
}
