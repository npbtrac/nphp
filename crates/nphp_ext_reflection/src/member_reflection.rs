//! `ReflectionProperty` and `ReflectionClassConstant`.

use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, FunctionTarget, MemberAccess, NativeContext, NativeContextShortcut, NativeError,
    NativeHandler, NativeResult, ObjectHandle, PhpArray, PhpString, PhpValue, PropertyDescription,
    TypeDescription,
};

use crate::class_reflection::create_class_object;
use crate::type_reflection::make_type_object;
use crate::{
    ABSTRACT_MODIFIER, ConstantSubject, FINAL_MODIFIER, FunctionSubject, PRIVATE_MODIFIER,
    PRIVATE_SET_MODIFIER, PROTECTED_MODIFIER, PROTECTED_SET_MODIFIER, PUBLIC_MODIFIER,
    PropertySubject, READONLY_MODIFIER, ReflectionSubject, STATIC_MODIFIER, VIRTUAL_MODIFIER,
    create_reflection_error, make_display_name, make_reflection_object, read_this_subject,
    report_plain_deprecation, store_subject,
};

pub(crate) const MEMBER_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("ReflectionProperty", "__construct", run_property_construct),
    ("ReflectionProperty", "getName", run_property_get_name),
    (
        "ReflectionProperty",
        "getMangledName",
        run_property_get_mangled_name,
    ),
    ("ReflectionProperty", "getValue", run_property_get_value),
    ("ReflectionProperty", "setValue", run_property_set_value),
    (
        "ReflectionProperty",
        "isInitialized",
        run_property_is_initialized,
    ),
    ("ReflectionProperty", "isPublic", run_property_is_public),
    ("ReflectionProperty", "isPrivate", run_property_is_private),
    (
        "ReflectionProperty",
        "isProtected",
        run_property_is_protected,
    ),
    (
        "ReflectionProperty",
        "isPrivateSet",
        run_property_is_private_set,
    ),
    (
        "ReflectionProperty",
        "isProtectedSet",
        run_property_is_protected_set,
    ),
    ("ReflectionProperty", "isStatic", run_property_is_static),
    (
        "ReflectionProperty",
        "isReadOnly",
        run_property_is_read_only,
    ),
    ("ReflectionProperty", "isDefault", run_property_is_default),
    ("ReflectionProperty", "isDynamic", run_property_is_dynamic),
    ("ReflectionProperty", "isAbstract", run_property_is_abstract),
    ("ReflectionProperty", "isVirtual", run_property_is_virtual),
    ("ReflectionProperty", "isPromoted", run_property_is_promoted),
    ("ReflectionProperty", "isFinal", run_property_is_final),
    (
        "ReflectionProperty",
        "getModifiers",
        run_property_get_modifiers,
    ),
    (
        "ReflectionProperty",
        "getDeclaringClass",
        run_property_get_declaring_class,
    ),
    (
        "ReflectionProperty",
        "getDocComment",
        run_property_get_doc_comment,
    ),
    (
        "ReflectionProperty",
        "setAccessible",
        run_property_set_accessible,
    ),
    ("ReflectionProperty", "getType", run_property_get_type),
    (
        "ReflectionProperty",
        "getSettableType",
        run_property_get_settable_type,
    ),
    ("ReflectionProperty", "hasType", run_property_has_type),
    (
        "ReflectionProperty",
        "hasDefaultValue",
        run_property_has_default_value,
    ),
    (
        "ReflectionProperty",
        "getDefaultValue",
        run_property_get_default_value,
    ),
    ("ReflectionProperty", "hasHooks", run_property_has_hooks),
    ("ReflectionProperty", "getHooks", run_property_get_hooks),
    ("ReflectionProperty", "hasHook", run_property_has_hook),
    ("ReflectionProperty", "getHook", run_property_get_hook),
    (
        "ReflectionProperty",
        "getRawValue",
        run_property_get_raw_value,
    ),
    (
        "ReflectionProperty",
        "setRawValue",
        run_property_set_raw_value,
    ),
    (
        "ReflectionClassConstant",
        "__construct",
        run_constant_construct,
    ),
    ("ReflectionClassConstant", "getName", run_constant_get_name),
    (
        "ReflectionClassConstant",
        "getValue",
        run_constant_get_value,
    ),
    (
        "ReflectionClassConstant",
        "isPublic",
        run_constant_is_public,
    ),
    (
        "ReflectionClassConstant",
        "isPrivate",
        run_constant_is_private,
    ),
    (
        "ReflectionClassConstant",
        "isProtected",
        run_constant_is_protected,
    ),
    ("ReflectionClassConstant", "isFinal", run_constant_is_final),
    (
        "ReflectionClassConstant",
        "getModifiers",
        run_constant_get_modifiers,
    ),
    (
        "ReflectionClassConstant",
        "getDeclaringClass",
        run_constant_get_declaring_class,
    ),
    (
        "ReflectionClassConstant",
        "getDocComment",
        run_constant_get_doc_comment,
    ),
    (
        "ReflectionClassConstant",
        "isEnumCase",
        run_constant_is_enum_case,
    ),
    (
        "ReflectionClassConstant",
        "isDeprecated",
        run_constant_is_deprecated,
    ),
    ("ReflectionClassConstant", "hasType", run_constant_has_type),
    ("ReflectionClassConstant", "getType", run_constant_get_type),
];

fn make_retrieve_error() -> NativeError {
    NativeError::create_throw(
        "Error",
        "Internal error: Failed to retrieve the reflection object",
    )
}

fn read_property_subject(
    native_context: &dyn NativeContext,
) -> Result<PropertySubject, NativeError> {
    match read_this_subject(native_context)? {
        ReflectionSubject::PropertySubject(property_subject) => Ok(property_subject),
        _ => Err(make_retrieve_error()),
    }
}

fn read_constant_subject(
    native_context: &dyn NativeContext,
) -> Result<ConstantSubject, NativeError> {
    match read_this_subject(native_context)? {
        ReflectionSubject::ConstantSubject(constant_subject) => Ok(constant_subject),
        _ => Err(make_retrieve_error()),
    }
}

/// The subject of a property of `reflected_class` (declared, or dynamic).
fn describe_property_subject(
    native_context: &mut dyn NativeContext,
    reflected_class: &PhpString,
    property_name: &PhpString,
) -> PropertySubject {
    let property_description = native_context
        .get_engine_inspector()
        .describe_property(
            reflected_class.get_byte_slice(),
            property_name.get_byte_slice(),
        )
        .map(Rc::new);
    PropertySubject {
        reflected_class: reflected_class.clone(),
        property_name: property_name.clone(),
        property_description,
    }
}

/// php-src's `reflection_property_factory()`.
pub(crate) fn make_property_object(
    native_context: &mut dyn NativeContext,
    reflected_class: &PhpString,
    property_name: &PhpString,
) -> NativeResult {
    let property_subject =
        describe_property_subject(native_context, reflected_class, property_name);
    let class_value = property_subject.property_description.as_ref().map_or_else(
        || reflected_class.clone(),
        |property_description| property_description.declaring_class_name.clone(),
    );
    let property_object = make_reflection_object(
        native_context,
        "ReflectionProperty",
        ReflectionSubject::PropertySubject(property_subject),
        Some(property_name.clone()),
        Some(class_value),
    )?;
    Ok(PhpValue::Object(property_object))
}

/// A property's modifier bits (php-src's `prop_get_flags()`, a dynamic
/// property is public).
pub(crate) fn collect_property_modifiers(property_description: &PropertyDescription) -> i64 {
    let mut modifier_bits = match property_description.property_access {
        MemberAccess::PublicAccess => PUBLIC_MODIFIER,
        MemberAccess::ProtectedAccess => PROTECTED_MODIFIER,
        MemberAccess::PrivateAccess => PRIVATE_MODIFIER,
    };
    match property_description.set_access {
        Some(MemberAccess::ProtectedAccess) => modifier_bits |= PROTECTED_SET_MODIFIER,
        Some(MemberAccess::PrivateAccess) => modifier_bits |= PRIVATE_SET_MODIFIER,
        _ => {}
    }
    for (is_set, flag_bit) in [
        (property_description.is_static, STATIC_MODIFIER),
        (property_description.is_readonly, READONLY_MODIFIER),
        (property_description.is_abstract, ABSTRACT_MODIFIER),
        (property_description.is_virtual, VIRTUAL_MODIFIER),
        (property_description.is_final, FINAL_MODIFIER),
    ] {
        if is_set {
            modifier_bits |= flag_bit;
        }
    }
    modifier_bits
}

fn read_property_modifiers(native_context: &dyn NativeContext) -> Result<i64, NativeError> {
    let property_subject = read_property_subject(native_context)?;
    Ok(property_subject
        .property_description
        .as_deref()
        .map_or(PUBLIC_MODIFIER, collect_property_modifiers))
}

/// `ReflectionProperty::__construct(object|string $class, string
/// $property)`
fn run_property_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_argument = native_context.read_argument(0);
    let property_name = native_context.read_string_argument(1);
    let (class_name, class_object) = match class_argument {
        PhpValue::Object(class_object) => (class_object.get_class_name(), Some(class_object)),
        class_value => {
            let class_name = native_context.convert_to_string(&class_value)?;
            match native_context
                .get_engine_inspector()
                .describe_class(class_name.get_byte_slice(), true)?
            {
                Some(class_description) => (class_description.class_name, None),
                None => {
                    return Err(create_reflection_error(format!(
                        "Class \"{}\" does not exist",
                        class_name.convert_to_lossy_text()
                    )));
                }
            }
        }
    };
    let property_subject = describe_property_subject(native_context, &class_name, &property_name);
    if property_subject.property_description.is_none() {
        let is_dynamic = class_object.is_some_and(|class_object| {
            class_object
                .get_property_table()
                .contains_key(&ArrayKey::String(property_name.clone()))
        });
        if !is_dynamic {
            return Err(create_reflection_error(format!(
                "Property {}::${} does not exist",
                make_display_name(&class_name),
                property_name.convert_to_lossy_text()
            )));
        }
    }
    let class_value = property_subject.property_description.as_ref().map_or_else(
        || class_name.clone(),
        |property_description| property_description.declaring_class_name.clone(),
    );
    let this_object = native_context
        .get_this_object()
        .ok_or_else(make_retrieve_error)?;
    this_object.write_property(PhpString::from("name"), PhpValue::String(property_name));
    this_object.write_property(PhpString::from("class"), PhpValue::String(class_value));
    store_subject(
        &this_object,
        ReflectionSubject::PropertySubject(property_subject),
    );
    Ok(PhpValue::Null)
}

fn run_property_get_name(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::String(
        read_property_subject(native_context)?.property_name,
    ))
}

/// `getMangledName(): string`: the key in the object's property table.
fn run_property_get_mangled_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let property_subject = read_property_subject(native_context)?;
    let Some(property_description) = &property_subject.property_description else {
        return Ok(PhpValue::String(property_subject.property_name));
    };
    let property_bytes = property_subject.property_name.get_byte_slice();
    let mangled_bytes: Vec<u8> = match property_description.property_access {
        MemberAccess::PublicAccess => property_bytes.to_vec(),
        MemberAccess::ProtectedAccess => [b"\0*\0", property_bytes].concat(),
        MemberAccess::PrivateAccess => [
            b"\0",
            property_description.declaring_class_name.get_byte_slice(),
            b"\0",
            property_bytes,
        ]
        .concat(),
    };
    Ok(PhpValue::String(PhpString::from(mangled_bytes.as_slice())))
}

fn is_static_property(property_subject: &PropertySubject) -> bool {
    property_subject
        .property_description
        .as_ref()
        .is_some_and(|property_description| property_description.is_static)
}

fn is_virtual_property(property_subject: &PropertySubject) -> bool {
    property_subject
        .property_description
        .as_ref()
        .is_some_and(|property_description| property_description.is_virtual)
}

/// php-src's raw access: a property without the hook (`get` for
/// `getRawValue()`, `set` for `setRawValue()`) is read or written as
/// usual (`false`); a virtual one has no stored value ("Must not read from
/// virtual property A::$p").
fn check_raw_access(
    property_subject: &PropertySubject,
    is_write: bool,
) -> Result<bool, NativeError> {
    let Some(property_description) = &property_subject.property_description else {
        return Ok(false);
    };
    let has_hook = if is_write {
        property_description.has_set_hook
    } else {
        property_description.has_get_hook
    };
    if !has_hook {
        return Ok(false);
    }
    if property_description.is_virtual {
        return Err(NativeError::create_throw(
            "Error",
            format!(
                "Must not {} virtual property {}::${}",
                if is_write { "write to" } else { "read from" },
                make_display_name(&property_description.declaring_class_name),
                property_subject.property_name.convert_to_lossy_text()
            ),
        ));
    }
    Ok(true)
}

/// The object an instance property is read from: given, and an instance
/// of the class that declares it.
fn check_property_object(
    native_context: &mut dyn NativeContext,
    property_subject: &PropertySubject,
    object_value: PhpValue,
) -> Result<ObjectHandle, NativeError> {
    let PhpValue::Object(property_object) = object_value else {
        return Err(native_context.create_argument_error(
            "TypeError",
            1,
            "object",
            "must be provided for instance properties",
        ));
    };
    let declaring_class = property_subject.property_description.as_ref().map_or_else(
        || property_subject.reflected_class.clone(),
        |property_description| property_description.declaring_class_name.clone(),
    );
    if !native_context.is_instance_of(&property_object, &declaring_class.convert_to_lossy_text()) {
        return Err(create_reflection_error(
            "Given object is not an instance of the class this property was declared in",
        ));
    }
    Ok(property_object)
}

/// `getValue(?object $object = null): mixed`, read as the reflected
/// class's code reads it.
fn run_property_get_value(native_context: &mut dyn NativeContext) -> NativeResult {
    let property_subject = read_property_subject(native_context)?;
    if is_static_property(&property_subject) {
        return native_context.get_engine_inspector().read_static_property(
            property_subject.reflected_class.get_byte_slice(),
            property_subject.property_name.get_byte_slice(),
        );
    }
    let object_value = native_context.read_argument(0);
    let property_object = check_property_object(native_context, &property_subject, object_value)?;
    native_context.get_engine_inspector().read_scoped_property(
        &property_object,
        property_subject.reflected_class.get_byte_slice(),
        property_subject.property_name.get_byte_slice(),
        false,
    )
}

/// `setValue(mixed $objectOrValue, mixed $value = UNKNOWN): void`
fn run_property_set_value(native_context: &mut dyn NativeContext) -> NativeResult {
    let property_subject = read_property_subject(native_context)?;
    if is_static_property(&property_subject) {
        let new_value = if native_context.is_argument_passed(1) {
            let first_value = native_context.read_argument(0);
            if !matches!(first_value, PhpValue::Null | PhpValue::Object(_)) {
                report_plain_deprecation(
                    native_context,
                    "Calling ReflectionProperty::setValue() with a 1st argument which is not null or an object is deprecated",
                );
            }
            native_context.read_argument(1)
        } else {
            report_plain_deprecation(
                native_context,
                "Calling ReflectionProperty::setValue() with a single argument is deprecated",
            );
            native_context.read_argument(0)
        };
        native_context
            .get_engine_inspector()
            .write_static_property(
                property_subject.reflected_class.get_byte_slice(),
                property_subject.property_name.get_byte_slice(),
                new_value,
            )?;
        return Ok(PhpValue::Null);
    }
    let PhpValue::Object(property_object) = native_context.read_argument(0) else {
        let given_type =
            crate::class_reflection::describe_value_name(&native_context.read_argument(0));
        return Err(native_context.create_argument_error(
            "TypeError",
            1,
            "objectOrValue",
            &format!("must be of type object, {given_type} given"),
        ));
    };
    let new_value = native_context.read_argument(1);
    native_context
        .get_engine_inspector()
        .write_scoped_property(
            &property_object,
            property_subject.reflected_class.get_byte_slice(),
            property_subject.property_name.get_byte_slice(),
            new_value,
            false,
        )?;
    Ok(PhpValue::Null)
}

/// `isInitialized(?object $object = null): bool`
fn run_property_is_initialized(native_context: &mut dyn NativeContext) -> NativeResult {
    let property_subject = read_property_subject(native_context)?;
    if is_static_property(&property_subject) {
        let property_value = native_context.get_engine_inspector().read_static_property(
            property_subject.reflected_class.get_byte_slice(),
            property_subject.property_name.get_byte_slice(),
        )?;
        return Ok(PhpValue::Bool(!matches!(
            property_value,
            PhpValue::Uninitialized
        )));
    }
    let object_value = native_context.read_argument(0);
    let property_object = check_property_object(native_context, &property_subject, object_value)?;
    // A virtual property has no storage to leave uninitialized.
    if is_virtual_property(&property_subject) {
        return Ok(PhpValue::Bool(true));
    }
    Ok(PhpValue::Bool(
        native_context
            .get_engine_inspector()
            .check_property_initialized(
                &property_object,
                property_subject.reflected_class.get_byte_slice(),
                property_subject.property_name.get_byte_slice(),
            )?,
    ))
}

fn run_property_is_public(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_property_modifiers(native_context)? & PUBLIC_MODIFIER != 0,
    ))
}

fn run_property_is_private(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_property_modifiers(native_context)? & PRIVATE_MODIFIER != 0,
    ))
}

fn run_property_is_protected(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_property_modifiers(native_context)? & PROTECTED_MODIFIER != 0,
    ))
}

fn run_property_is_private_set(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_property_modifiers(native_context)? & PRIVATE_SET_MODIFIER != 0,
    ))
}

fn run_property_is_protected_set(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_property_modifiers(native_context)? & PROTECTED_SET_MODIFIER != 0,
    ))
}

fn run_property_is_static(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_property_modifiers(native_context)? & STATIC_MODIFIER != 0,
    ))
}

fn run_property_is_read_only(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_property_modifiers(native_context)? & READONLY_MODIFIER != 0,
    ))
}

fn run_property_is_abstract(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_property_modifiers(native_context)? & ABSTRACT_MODIFIER != 0,
    ))
}

fn run_property_is_virtual(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_property_modifiers(native_context)? & VIRTUAL_MODIFIER != 0,
    ))
}

fn run_property_is_final(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_property_modifiers(native_context)? & FINAL_MODIFIER != 0,
    ))
}

fn run_property_is_default(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_property_subject(native_context)?
            .property_description
            .is_some(),
    ))
}

fn run_property_is_dynamic(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_property_subject(native_context)?
            .property_description
            .is_none(),
    ))
}

fn run_property_is_promoted(native_context: &mut dyn NativeContext) -> NativeResult {
    let property_subject = read_property_subject(native_context)?;
    Ok(PhpValue::Bool(
        property_subject
            .property_description
            .is_some_and(|property_description| property_description.is_promoted),
    ))
}

fn run_property_get_modifiers(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(read_property_modifiers(native_context)?))
}

fn run_property_get_declaring_class(native_context: &mut dyn NativeContext) -> NativeResult {
    let property_subject = read_property_subject(native_context)?;
    let class_name = property_subject.property_description.as_ref().map_or_else(
        || property_subject.reflected_class.clone(),
        |property_description| property_description.declaring_class_name.clone(),
    );
    create_class_object(native_context, &class_name)
}

fn run_property_get_doc_comment(native_context: &mut dyn NativeContext) -> NativeResult {
    let property_subject = read_property_subject(native_context)?;
    Ok(property_subject
        .property_description
        .and_then(|property_description| property_description.doc_comment.clone())
        .map_or(PhpValue::Bool(false), PhpValue::String))
}

/// `setAccessible(bool $accessible): void` has no effect since PHP 8.1.
fn run_property_set_accessible(native_context: &mut dyn NativeContext) -> NativeResult {
    read_property_subject(native_context)?;
    Ok(PhpValue::Null)
}

fn read_property_type(
    native_context: &dyn NativeContext,
) -> Result<Option<TypeDescription>, NativeError> {
    let property_subject = read_property_subject(native_context)?;
    Ok(property_subject
        .property_description
        .and_then(|property_description| property_description.property_type.clone()))
}

fn run_property_get_type(native_context: &mut dyn NativeContext) -> NativeResult {
    match read_property_type(native_context)? {
        Some(property_type) => make_type_object(native_context, &property_type),
        None => Ok(PhpValue::Null),
    }
}

/// `getSettableType(): ?ReflectionType`: what a write accepts.
fn run_property_get_settable_type(native_context: &mut dyn NativeContext) -> NativeResult {
    let property_subject = read_property_subject(native_context)?;
    match property_subject
        .property_description
        .and_then(|property_description| property_description.settable_type.clone())
    {
        Some(settable_type) => make_type_object(native_context, &settable_type),
        None => Ok(PhpValue::Null),
    }
}

fn run_property_has_type(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_property_type(native_context)?.is_some(),
    ))
}

fn run_property_has_default_value(native_context: &mut dyn NativeContext) -> NativeResult {
    let property_subject = read_property_subject(native_context)?;
    Ok(PhpValue::Bool(
        property_subject
            .property_description
            .is_some_and(|property_description| property_description.has_default_value),
    ))
}

/// `getDefaultValue(): mixed`: null (deprecated) for a property without
/// one.
fn run_property_get_default_value(native_context: &mut dyn NativeContext) -> NativeResult {
    let property_subject = read_property_subject(native_context)?;
    let Some(property_description) = property_subject
        .property_description
        .filter(|property_description| property_description.has_default_value)
    else {
        report_plain_deprecation(
            native_context,
            "ReflectionProperty::getDefaultValue() for a property without a default value is deprecated, use ReflectionProperty::hasDefaultValue() to check if the default value exists",
        );
        return Ok(PhpValue::Null);
    };
    let default_items = native_context
        .get_engine_inspector()
        .read_default_properties(property_description.declaring_class_name.get_byte_slice())?;
    Ok(default_items
        .get_value(&ArrayKey::String(property_subject.property_name))
        .cloned()
        .unwrap_or(PhpValue::Null))
}

fn run_property_has_hooks(native_context: &mut dyn NativeContext) -> NativeResult {
    let property_subject = read_property_subject(native_context)?;
    Ok(PhpValue::Bool(
        property_subject
            .property_description
            .is_some_and(|property_description| {
                property_description.has_get_hook || property_description.has_set_hook
            }),
    ))
}

/// A property hook as a `ReflectionMethod` (`$name::get`), null when the
/// property has no such hook.
fn make_hook_object(
    native_context: &mut dyn NativeContext,
    property_subject: &PropertySubject,
    is_set_hook: bool,
) -> NativeResult {
    let Some(property_description) = &property_subject.property_description else {
        return Ok(PhpValue::Null);
    };
    let has_hook = if is_set_hook {
        property_description.has_set_hook
    } else {
        property_description.has_get_hook
    };
    if !has_hook {
        return Ok(PhpValue::Null);
    }
    let function_target = FunctionTarget::PropertyHook {
        class_name: property_subject.reflected_class.clone(),
        property_name: property_subject.property_name.clone(),
        is_set_hook,
    };
    let Some(function_description) = native_context
        .get_engine_inspector()
        .describe_function(&function_target)
    else {
        return Ok(PhpValue::Null);
    };
    let name_value = Some(function_description.function_name.clone());
    let class_value = function_description.declaring_class_name.clone();
    let hook_object = make_reflection_object(
        native_context,
        "ReflectionMethod",
        ReflectionSubject::FunctionSubject(FunctionSubject {
            function_target,
            function_description: Rc::new(function_description),
            reflected_class: Some(property_subject.reflected_class.clone()),
        }),
        name_value,
        class_value,
    )?;
    Ok(PhpValue::Object(hook_object))
}

/// `PropertyHookType::Set` (or `Get`) given as the first argument.
fn read_hook_type_argument(native_context: &dyn NativeContext) -> bool {
    match native_context.read_argument(0) {
        PhpValue::Object(case_object) => case_object
            .read_property(&PhpString::from("value"))
            .is_some_and(|case_value| {
                matches!(case_value, PhpValue::String(case_text) if case_text.get_byte_slice() == b"set")
            }),
        _ => false,
    }
}

/// `getHooks(): array`: `get` and `set` => `ReflectionMethod`.
fn run_property_get_hooks(native_context: &mut dyn NativeContext) -> NativeResult {
    let property_subject = read_property_subject(native_context)?;
    let mut hook_array = PhpArray::create_empty();
    for (hook_word, is_set_hook) in [("get", false), ("set", true)] {
        let hook_object = make_hook_object(native_context, &property_subject, is_set_hook)?;
        if !matches!(hook_object, PhpValue::Null) {
            hook_array.set_value(ArrayKey::String(PhpString::from(hook_word)), hook_object);
        }
    }
    Ok(PhpValue::Array(hook_array))
}

/// `hasHook(PropertyHookType $type): bool`
fn run_property_has_hook(native_context: &mut dyn NativeContext) -> NativeResult {
    let property_subject = read_property_subject(native_context)?;
    let is_set_hook = read_hook_type_argument(native_context);
    Ok(PhpValue::Bool(
        property_subject
            .property_description
            .is_some_and(|property_description| {
                if is_set_hook {
                    property_description.has_set_hook
                } else {
                    property_description.has_get_hook
                }
            }),
    ))
}

/// `getHook(PropertyHookType $type): ?ReflectionMethod`
fn run_property_get_hook(native_context: &mut dyn NativeContext) -> NativeResult {
    let property_subject = read_property_subject(native_context)?;
    let is_set_hook = read_hook_type_argument(native_context);
    make_hook_object(native_context, &property_subject, is_set_hook)
}

/// `getRawValue(object $object): mixed`: the stored value, without the
/// property's hooks.
fn run_property_get_raw_value(native_context: &mut dyn NativeContext) -> NativeResult {
    let property_subject = read_property_subject(native_context)?;
    if is_static_property(&property_subject) {
        return Err(create_reflection_error(
            "May not use getRawValue on static properties",
        ));
    }
    let object_value = native_context.read_argument(0);
    let property_object = check_property_object(native_context, &property_subject, object_value)?;
    let bypass_hooks = check_raw_access(&property_subject, false)?;
    native_context.get_engine_inspector().read_scoped_property(
        &property_object,
        property_subject.reflected_class.get_byte_slice(),
        property_subject.property_name.get_byte_slice(),
        bypass_hooks,
    )
}

/// `setRawValue(object $object, mixed $value): void`
fn run_property_set_raw_value(native_context: &mut dyn NativeContext) -> NativeResult {
    let property_subject = read_property_subject(native_context)?;
    if is_static_property(&property_subject) {
        return Err(create_reflection_error(
            "May not use setRawValue on static properties",
        ));
    }
    let object_value = native_context.read_argument(0);
    let property_object = check_property_object(native_context, &property_subject, object_value)?;
    let bypass_hooks = check_raw_access(&property_subject, true)?;
    let new_value = native_context.read_argument(1);
    native_context
        .get_engine_inspector()
        .write_scoped_property(
            &property_object,
            property_subject.reflected_class.get_byte_slice(),
            property_subject.property_name.get_byte_slice(),
            new_value,
            bypass_hooks,
        )?;
    Ok(PhpValue::Null)
}

/// php-src's `reflection_class_constant_factory()`.
pub(crate) fn make_constant_object(
    native_context: &mut dyn NativeContext,
    class_name: &PhpString,
    constant_name: &PhpString,
) -> NativeResult {
    let Some(constant_description) = native_context
        .get_engine_inspector()
        .describe_constant(class_name.get_byte_slice(), constant_name.get_byte_slice())
    else {
        return Ok(PhpValue::Null);
    };
    let class_value = constant_description.declaring_class_name.clone();
    let constant_object = make_reflection_object(
        native_context,
        "ReflectionClassConstant",
        ReflectionSubject::ConstantSubject(ConstantSubject {
            constant_description: Rc::new(constant_description),
        }),
        Some(constant_name.clone()),
        Some(class_value),
    )?;
    Ok(PhpValue::Object(constant_object))
}

/// `ReflectionClassConstant::__construct(object|string $class, string
/// $constant)`
fn run_constant_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    construct_constant_object(native_context)?;
    Ok(PhpValue::Null)
}

/// Fills `$this` for a class constant (also the enum case reflectors'
/// constructors).
pub(crate) fn construct_constant_object(
    native_context: &mut dyn NativeContext,
) -> Result<(), NativeError> {
    let class_argument = native_context.read_argument(0);
    let constant_name = native_context.read_string_argument(1);
    let class_name = match class_argument {
        PhpValue::Object(class_object) => class_object.get_class_name(),
        class_value => {
            let class_name = native_context.convert_to_string(&class_value)?;
            match native_context
                .get_engine_inspector()
                .describe_class(class_name.get_byte_slice(), true)?
            {
                Some(class_description) => class_description.class_name,
                None => {
                    return Err(create_reflection_error(format!(
                        "Class \"{}\" does not exist",
                        class_name.convert_to_lossy_text()
                    )));
                }
            }
        }
    };
    let Some(constant_description) = native_context
        .get_engine_inspector()
        .describe_constant(class_name.get_byte_slice(), constant_name.get_byte_slice())
    else {
        return Err(create_reflection_error(format!(
            "Constant {}::{} does not exist",
            make_display_name(&class_name),
            constant_name.convert_to_lossy_text()
        )));
    };
    let this_object = native_context
        .get_this_object()
        .ok_or_else(make_retrieve_error)?;
    this_object.write_property(PhpString::from("name"), PhpValue::String(constant_name));
    this_object.write_property(
        PhpString::from("class"),
        PhpValue::String(constant_description.declaring_class_name.clone()),
    );
    store_subject(
        &this_object,
        ReflectionSubject::ConstantSubject(ConstantSubject {
            constant_description: Rc::new(constant_description),
        }),
    );
    Ok(())
}

fn run_constant_get_name(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::String(
        read_constant_subject(native_context)?
            .constant_description
            .constant_name
            .clone(),
    ))
}

/// `getValue(): mixed`, computed in its class's scope.
fn run_constant_get_value(native_context: &mut dyn NativeContext) -> NativeResult {
    let constant_description = read_constant_subject(native_context)?.constant_description;
    native_context.get_engine_inspector().read_constant_value(
        constant_description.declaring_class_name.get_byte_slice(),
        constant_description.constant_name.get_byte_slice(),
    )
}

fn read_constant_access(native_context: &dyn NativeContext) -> Result<MemberAccess, NativeError> {
    Ok(read_constant_subject(native_context)?
        .constant_description
        .constant_access)
}

fn run_constant_is_public(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_constant_access(native_context)? == MemberAccess::PublicAccess,
    ))
}

fn run_constant_is_private(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_constant_access(native_context)? == MemberAccess::PrivateAccess,
    ))
}

fn run_constant_is_protected(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_constant_access(native_context)? == MemberAccess::ProtectedAccess,
    ))
}

fn run_constant_is_final(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_constant_subject(native_context)?
            .constant_description
            .is_final,
    ))
}

/// `getModifiers(): int`: visibility and final.
fn run_constant_get_modifiers(native_context: &mut dyn NativeContext) -> NativeResult {
    let constant_description = read_constant_subject(native_context)?.constant_description;
    let mut modifier_bits = match constant_description.constant_access {
        MemberAccess::PublicAccess => PUBLIC_MODIFIER,
        MemberAccess::ProtectedAccess => PROTECTED_MODIFIER,
        MemberAccess::PrivateAccess => PRIVATE_MODIFIER,
    };
    if constant_description.is_final {
        modifier_bits |= FINAL_MODIFIER;
    }
    Ok(PhpValue::Int(modifier_bits))
}

fn run_constant_get_declaring_class(native_context: &mut dyn NativeContext) -> NativeResult {
    let constant_description = read_constant_subject(native_context)?.constant_description;
    create_class_object(native_context, &constant_description.declaring_class_name)
}

/// Class constants' doc comments aren't kept by nphp's parser yet.
fn run_constant_get_doc_comment(native_context: &mut dyn NativeContext) -> NativeResult {
    read_constant_subject(native_context)?;
    Ok(PhpValue::Bool(false))
}

fn run_constant_is_enum_case(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_constant_subject(native_context)?
            .constant_description
            .is_enum_case,
    ))
}

fn run_constant_is_deprecated(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_constant_subject(native_context)?
            .constant_description
            .is_deprecated,
    ))
}

fn run_constant_has_type(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_constant_subject(native_context)?
            .constant_description
            .constant_type
            .is_some(),
    ))
}

fn run_constant_get_type(native_context: &mut dyn NativeContext) -> NativeResult {
    let constant_description = read_constant_subject(native_context)?.constant_description;
    match &constant_description.constant_type {
        Some(constant_type) => make_type_object(native_context, constant_type),
        None => Ok(PhpValue::Null),
    }
}
