//! `ReflectionClass` and `ReflectionObject`.

use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, ClassDescription, ClassKind, FunctionTarget, MemberAccess, NativeContext,
    NativeContextShortcut, NativeError, NativeHandler, NativeResult, ObjectHandle, PhpArray,
    PhpString, PhpValue,
};

use crate::function_reflection::{collect_method_modifiers, make_method_object};
use crate::member_reflection::{
    collect_property_modifiers, make_constant_object, make_property_object,
};
use crate::{
    ABSTRACT_MODIFIER, ClassSubject, FINAL_MODIFIER, PRIVATE_MODIFIER, PROTECTED_MODIFIER,
    PUBLIC_MODIFIER, READONLY_CLASS_MODIFIER, ReflectionSubject, STATIC_MODIFIER,
    create_coded_reflection_error, create_reflection_error, make_display_name, make_list_value,
    make_reflection_object, read_this_subject, report_plain_deprecation, store_subject,
};

pub(crate) const CLASS_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("ReflectionClass", "__construct", run_class_construct),
    ("ReflectionClass", "getName", run_class_get_name),
    ("ReflectionClass", "isInternal", run_class_is_internal),
    (
        "ReflectionClass",
        "isUserDefined",
        run_class_is_user_defined,
    ),
    ("ReflectionClass", "isAnonymous", run_class_is_anonymous),
    (
        "ReflectionClass",
        "isInstantiable",
        run_class_is_instantiable,
    ),
    ("ReflectionClass", "isCloneable", run_class_is_cloneable),
    ("ReflectionClass", "getFileName", run_class_get_file_name),
    ("ReflectionClass", "getStartLine", run_class_get_start_line),
    ("ReflectionClass", "getEndLine", run_class_get_end_line),
    (
        "ReflectionClass",
        "getDocComment",
        run_class_get_doc_comment,
    ),
    (
        "ReflectionClass",
        "getConstructor",
        run_class_get_constructor,
    ),
    ("ReflectionClass", "hasMethod", run_class_has_method),
    ("ReflectionClass", "getMethod", run_class_get_method),
    ("ReflectionClass", "getMethods", run_class_get_methods),
    ("ReflectionClass", "hasProperty", run_class_has_property),
    ("ReflectionClass", "getProperty", run_class_get_property),
    ("ReflectionClass", "getProperties", run_class_get_properties),
    ("ReflectionClass", "hasConstant", run_class_has_constant),
    ("ReflectionClass", "getConstants", run_class_get_constants),
    (
        "ReflectionClass",
        "getReflectionConstants",
        run_class_get_reflection_constants,
    ),
    ("ReflectionClass", "getConstant", run_class_get_constant),
    (
        "ReflectionClass",
        "getReflectionConstant",
        run_class_get_reflection_constant,
    ),
    ("ReflectionClass", "getInterfaces", run_class_get_interfaces),
    (
        "ReflectionClass",
        "getInterfaceNames",
        run_class_get_interface_names,
    ),
    ("ReflectionClass", "isInterface", run_class_is_interface),
    ("ReflectionClass", "getTraits", run_class_get_traits),
    (
        "ReflectionClass",
        "getTraitNames",
        run_class_get_trait_names,
    ),
    (
        "ReflectionClass",
        "getTraitAliases",
        run_class_get_trait_aliases,
    ),
    ("ReflectionClass", "isTrait", run_class_is_trait),
    ("ReflectionClass", "isEnum", run_class_is_enum),
    ("ReflectionClass", "isAbstract", run_class_is_abstract),
    ("ReflectionClass", "isFinal", run_class_is_final),
    ("ReflectionClass", "isReadOnly", run_class_is_read_only),
    ("ReflectionClass", "getModifiers", run_class_get_modifiers),
    ("ReflectionClass", "isInstance", run_class_is_instance),
    ("ReflectionClass", "newInstance", run_class_new_instance),
    (
        "ReflectionClass",
        "newInstanceWithoutConstructor",
        run_class_new_instance_without_constructor,
    ),
    (
        "ReflectionClass",
        "newInstanceArgs",
        run_class_new_instance_args,
    ),
    (
        "ReflectionClass",
        "getParentClass",
        run_class_get_parent_class,
    ),
    ("ReflectionClass", "isSubclassOf", run_class_is_subclass_of),
    (
        "ReflectionClass",
        "getStaticProperties",
        run_class_get_static_properties,
    ),
    (
        "ReflectionClass",
        "getStaticPropertyValue",
        run_class_get_static_property_value,
    ),
    (
        "ReflectionClass",
        "setStaticPropertyValue",
        run_class_set_static_property_value,
    ),
    (
        "ReflectionClass",
        "getDefaultProperties",
        run_class_get_default_properties,
    ),
    ("ReflectionClass", "isIterable", run_class_is_iterable),
    ("ReflectionClass", "isIterateable", run_class_is_iterable),
    (
        "ReflectionClass",
        "implementsInterface",
        run_class_implements_interface,
    ),
    (
        "ReflectionClass",
        "getExtensionName",
        run_class_get_extension_name,
    ),
    ("ReflectionClass", "inNamespace", run_class_in_namespace),
    (
        "ReflectionClass",
        "getNamespaceName",
        run_class_get_namespace_name,
    ),
    ("ReflectionClass", "getShortName", run_class_get_short_name),
    ("ReflectionObject", "__construct", run_object_construct),
];

/// What a `ReflectionClass` reflects.
fn read_class_subject(native_context: &dyn NativeContext) -> Result<ClassSubject, NativeError> {
    match read_this_subject(native_context)? {
        ReflectionSubject::ClassSubject(class_subject) => Ok(class_subject),
        _ => Err(NativeError::create_throw(
            "Error",
            "Internal error: Failed to retrieve the reflection object",
        )),
    }
}

fn read_class_description(
    native_context: &dyn NativeContext,
) -> Result<Rc<ClassDescription>, NativeError> {
    Ok(read_class_subject(native_context)?.class_description)
}

/// php-src's `zend_reflection_class_factory()`: a `ReflectionClass` (a
/// `ReflectionEnum` for an enum) of a declared class.
pub(crate) fn create_class_object(
    native_context: &mut dyn NativeContext,
    class_name: &PhpString,
) -> NativeResult {
    let Some(class_description) = native_context
        .get_engine_inspector()
        .describe_class(class_name.get_byte_slice(), false)?
    else {
        return Ok(PhpValue::Null);
    };
    let object_class = if class_description.class_kind == ClassKind::EnumKind {
        "ReflectionEnum"
    } else {
        "ReflectionClass"
    };
    let name_value = class_description.class_name.clone();
    let class_object = make_reflection_object(
        native_context,
        object_class,
        ReflectionSubject::ClassSubject(ClassSubject {
            class_description: Rc::new(class_description),
            reflected_object: None,
        }),
        Some(name_value),
        None,
    )?;
    Ok(PhpValue::Object(class_object))
}

/// php-src's `zend_zval_value_name()`: a value's type as messages name it.
pub(crate) fn describe_value_name(php_value: &PhpValue) -> String {
    match php_value.resolve_reference() {
        PhpValue::Null | PhpValue::Uninitialized => "null".to_string(),
        PhpValue::Bool(true) => "true".to_string(),
        PhpValue::Bool(false) => "false".to_string(),
        PhpValue::Int(_) => "int".to_string(),
        PhpValue::Float(_) => "float".to_string(),
        PhpValue::String(_) => "string".to_string(),
        PhpValue::Array(_) => "array".to_string(),
        PhpValue::Object(object_handle) => make_display_name(&object_handle.get_class_name()),
        _ => "mixed".to_string(),
    }
}

/// php-src's `reflection_class_object_ctor()`.
pub(crate) fn construct_class_object(
    native_context: &mut dyn NativeContext,
    is_object_reflection: bool,
) -> NativeResult {
    let class_argument = native_context.read_argument(0);
    let (class_name, reflected_object) = match class_argument {
        PhpValue::Object(class_object) => (
            class_object.get_class_name(),
            is_object_reflection.then_some(class_object),
        ),
        class_value => (native_context.convert_to_string(&class_value)?, None),
    };
    let Some(class_description) = native_context
        .get_engine_inspector()
        .describe_class(class_name.get_byte_slice(), true)?
    else {
        return Err(create_coded_reflection_error(
            native_context,
            format!(
                "Class \"{}\" does not exist",
                class_name.convert_to_lossy_text()
            ),
            -1,
        ));
    };
    let this_object = native_context.get_this_object().ok_or_else(|| {
        NativeError::create_throw(
            "Error",
            "Internal error: Failed to retrieve the reflection object",
        )
    })?;
    this_object.write_property(
        PhpString::from("name"),
        PhpValue::String(class_description.class_name.clone()),
    );
    store_subject(
        &this_object,
        ReflectionSubject::ClassSubject(ClassSubject {
            class_description: Rc::new(class_description),
            reflected_object,
        }),
    );
    Ok(PhpValue::Null)
}

/// `ReflectionClass::__construct(object|string $objectOrClass)`
fn run_class_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    construct_class_object(native_context, false)
}

/// `ReflectionObject::__construct(object $object)`
fn run_object_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    construct_class_object(native_context, true)
}

fn run_class_get_name(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::String(
        read_class_description(native_context)?.class_name.clone(),
    ))
}

fn run_class_is_internal(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_class_description(native_context)?.is_internal,
    ))
}

fn run_class_is_user_defined(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        !read_class_description(native_context)?.is_internal,
    ))
}

fn run_class_is_anonymous(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_class_description(native_context)?.is_anonymous,
    ))
}

/// An interface, trait, enum or abstract class (php-src's flags that make
/// a class neither instantiable nor cloneable).
fn is_never_instantiable(class_description: &ClassDescription) -> bool {
    class_description.class_kind != ClassKind::PlainClass
        || class_description.is_explicit_abstract
        || class_description.has_abstract_method
}

/// The access of the class's constructor, if it has one.
fn find_constructor_access(
    native_context: &mut dyn NativeContext,
    class_description: &ClassDescription,
) -> Option<MemberAccess> {
    let constructor_name = class_description.constructor_name.clone()?;
    native_context
        .get_engine_inspector()
        .describe_function(&FunctionTarget::ClassMethod {
            class_name: class_description.class_name.clone(),
            method_name: constructor_name,
        })
        .map(|function_description| function_description.method_access)
}

fn run_class_is_instantiable(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    if is_never_instantiable(&class_description) {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(
        find_constructor_access(native_context, &class_description)
            .is_none_or(|constructor_access| constructor_access == MemberAccess::PublicAccess),
    ))
}

fn run_class_is_cloneable(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    Ok(PhpValue::Bool(
        !is_never_instantiable(&class_description) && class_description.is_cloneable,
    ))
}

fn run_class_get_file_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    Ok(match &class_description.source_location.file_path {
        Some(file_path) if !class_description.is_internal => PhpValue::from(file_path.as_str()),
        _ => PhpValue::Bool(false),
    })
}

fn run_class_get_start_line(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    Ok(if class_description.is_internal {
        PhpValue::Bool(false)
    } else {
        PhpValue::Int(i64::from(class_description.source_location.start_line))
    })
}

fn run_class_get_end_line(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    Ok(if class_description.is_internal {
        PhpValue::Bool(false)
    } else {
        PhpValue::Int(i64::from(class_description.source_location.end_line))
    })
}

fn run_class_get_doc_comment(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    Ok(class_description
        .source_location
        .doc_comment
        .clone()
        .map_or(PhpValue::Bool(false), PhpValue::String))
}

fn run_class_get_constructor(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    let Some(constructor_name) = &class_description.constructor_name else {
        return Ok(PhpValue::Null);
    };
    Ok(make_method_object(
        native_context,
        &class_description.class_name,
        constructor_name,
        None,
    )?
    .unwrap_or(PhpValue::Null))
}

/// Whether the class has a method of that name (any case).
fn has_method_name(class_description: &ClassDescription, method_name: &[u8]) -> bool {
    class_description
        .method_name_items
        .iter()
        .any(|known_name| {
            known_name
                .get_byte_slice()
                .eq_ignore_ascii_case(method_name)
        })
}

fn run_class_has_method(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    let method_name = native_context.read_string_argument(0);
    Ok(PhpValue::Bool(has_method_name(
        &class_description,
        method_name.get_byte_slice(),
    )))
}

fn run_class_get_method(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_subject = read_class_subject(native_context)?;
    let class_description = class_subject.class_description.clone();
    let method_name = native_context.read_string_argument(0);
    if let Some(method_object) = make_method_object(
        native_context,
        &class_description.class_name,
        &method_name,
        class_subject.reflected_object.as_ref(),
    )? {
        return Ok(method_object);
    }
    Err(create_reflection_error(format!(
        "Method {}::{}() does not exist",
        make_display_name(&class_description.class_name),
        method_name.convert_to_lossy_text()
    )))
}

/// A `?int $filter` argument; `None` for null.
fn read_filter_argument(native_context: &dyn NativeContext) -> Option<i64> {
    native_context.read_optional_int_argument(0)
}

fn is_same_class_name(left_name: &PhpString, right_name: &PhpString) -> bool {
    left_name
        .get_byte_slice()
        .eq_ignore_ascii_case(right_name.get_byte_slice())
}

/// `getMethods(?int $filter = null): array`: without a parent's private
/// methods.
fn run_class_get_methods(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_subject = read_class_subject(native_context)?;
    let class_description = class_subject.class_description.clone();
    let filter_bits = read_filter_argument(native_context).unwrap_or(
        PUBLIC_MODIFIER
            | PROTECTED_MODIFIER
            | PRIVATE_MODIFIER
            | ABSTRACT_MODIFIER
            | FINAL_MODIFIER
            | STATIC_MODIFIER,
    );
    let mut method_items = Vec::new();
    for method_name in &class_description.method_name_items {
        let function_target = FunctionTarget::ClassMethod {
            class_name: class_description.class_name.clone(),
            method_name: method_name.clone(),
        };
        let Some(function_description) = native_context
            .get_engine_inspector()
            .describe_function(&function_target)
        else {
            continue;
        };
        if function_description.method_access == MemberAccess::PrivateAccess
            && function_description
                .declaring_class_name
                .as_ref()
                .is_some_and(|declaring_class| {
                    !is_same_class_name(declaring_class, &class_description.class_name)
                })
        {
            continue;
        }
        if collect_method_modifiers(&function_description) & filter_bits == 0 {
            continue;
        }
        if let Some(method_object) = make_method_object(
            native_context,
            &class_description.class_name,
            method_name,
            class_subject.reflected_object.as_ref(),
        )? {
            method_items.push(method_object);
        }
    }
    Ok(make_list_value(method_items))
}

/// The object's dynamic properties (public ones it has but its class
/// doesn't declare).
fn collect_dynamic_names(
    class_description: &ClassDescription,
    reflected_object: &ObjectHandle,
) -> Vec<PhpString> {
    reflected_object
        .get_property_table()
        .iterate_entry_items()
        .filter_map(|(property_key, _)| match property_key {
            ArrayKey::String(property_name)
                if !property_name.get_byte_slice().starts_with(b"\0")
                    && !class_description
                        .property_name_items
                        .contains(&property_name) =>
            {
                Some(property_name)
            }
            _ => None,
        })
        .collect()
}

fn run_class_has_property(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_subject = read_class_subject(native_context)?;
    let property_name = native_context.read_string_argument(0);
    let class_description = &class_subject.class_description;
    if class_description
        .property_name_items
        .contains(&property_name)
    {
        return Ok(PhpValue::Bool(true));
    }
    Ok(PhpValue::Bool(class_subject.reflected_object.is_some_and(
        |reflected_object| {
            reflected_object
                .get_property_table()
                .contains_key(&ArrayKey::String(property_name.clone()))
        },
    )))
}

/// `getProperty(string $name): ReflectionProperty`, also for a dynamic
/// property of a `ReflectionObject`'s object, or `Base::$name`.
fn run_class_get_property(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_subject = read_class_subject(native_context)?;
    let class_description = class_subject.class_description.clone();
    let property_name = native_context.read_string_argument(0);
    if class_description
        .property_name_items
        .contains(&property_name)
    {
        return make_property_object(
            native_context,
            &class_description.class_name,
            &property_name,
        );
    }
    if let Some(reflected_object) = &class_subject.reflected_object
        && reflected_object
            .get_property_table()
            .contains_key(&ArrayKey::String(property_name.clone()))
    {
        return make_property_object(
            native_context,
            &class_description.class_name,
            &property_name,
        );
    }
    let property_bytes = property_name.get_byte_slice();
    if let Some(separator_position) = property_bytes
        .windows(2)
        .position(|byte_pair| byte_pair == b"::")
    {
        let base_name = PhpString::from(&property_bytes[..separator_position]);
        let short_name = PhpString::from(&property_bytes[separator_position + 2..]);
        let Some(base_description) = native_context
            .get_engine_inspector()
            .describe_class(base_name.get_byte_slice(), true)?
        else {
            return Err(create_coded_reflection_error(
                native_context,
                format!(
                    "Class \"{}\" does not exist",
                    base_name.convert_to_lossy_text()
                ),
                -1,
            ));
        };
        if !is_class_subtype(
            native_context,
            &class_description,
            &base_description.class_name,
        )? {
            return Err(create_coded_reflection_error(
                native_context,
                format!(
                    "Fully qualified property name {}::${} does not specify a base class of {}",
                    make_display_name(&base_description.class_name),
                    short_name.convert_to_lossy_text(),
                    make_display_name(&class_description.class_name)
                ),
                -1,
            ));
        }
        if base_description.property_name_items.contains(&short_name) {
            return make_property_object(native_context, &base_description.class_name, &short_name);
        }
        return Err(create_reflection_error(format!(
            "Property {}::${} does not exist",
            make_display_name(&base_description.class_name),
            short_name.convert_to_lossy_text()
        )));
    }
    Err(create_reflection_error(format!(
        "Property {}::${} does not exist",
        make_display_name(&class_description.class_name),
        property_name.convert_to_lossy_text()
    )))
}

/// `getProperties(?int $filter = null): array`, with a
/// `ReflectionObject`'s dynamic properties when public ones are asked for.
fn run_class_get_properties(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_subject = read_class_subject(native_context)?;
    let class_description = class_subject.class_description.clone();
    let filter_bits = read_filter_argument(native_context)
        .unwrap_or(PUBLIC_MODIFIER | PROTECTED_MODIFIER | PRIVATE_MODIFIER | STATIC_MODIFIER);
    let mut property_items = Vec::new();
    for property_name in &class_description.property_name_items {
        let Some(property_description) = native_context.get_engine_inspector().describe_property(
            class_description.class_name.get_byte_slice(),
            property_name.get_byte_slice(),
        ) else {
            continue;
        };
        if collect_property_modifiers(&property_description) & filter_bits == 0 {
            continue;
        }
        property_items.push(make_property_object(
            native_context,
            &class_description.class_name,
            property_name,
        )?);
    }
    if let Some(reflected_object) = &class_subject.reflected_object
        && filter_bits & PUBLIC_MODIFIER != 0
    {
        for property_name in collect_dynamic_names(&class_description, reflected_object) {
            property_items.push(make_property_object(
                native_context,
                &class_description.class_name,
                &property_name,
            )?);
        }
    }
    Ok(make_list_value(property_items))
}

fn run_class_has_constant(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    let constant_name = native_context.read_string_argument(0);
    Ok(PhpValue::Bool(
        class_description
            .constant_name_items
            .contains(&constant_name),
    ))
}

/// The constant's visibility bit.
fn find_constant_bits(
    native_context: &mut dyn NativeContext,
    class_name: &PhpString,
    constant_name: &PhpString,
) -> i64 {
    native_context
        .get_engine_inspector()
        .describe_constant(class_name.get_byte_slice(), constant_name.get_byte_slice())
        .map_or(0, |constant_description| {
            match constant_description.constant_access {
                MemberAccess::PublicAccess => PUBLIC_MODIFIER,
                MemberAccess::ProtectedAccess => PROTECTED_MODIFIER,
                MemberAccess::PrivateAccess => PRIVATE_MODIFIER,
            }
        })
}

/// `getConstants(?int $filter = null): array`: every value is computed
/// first, as php-src does.
fn run_class_get_constants(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    let filter_bits = read_filter_argument(native_context)
        .unwrap_or(PUBLIC_MODIFIER | PROTECTED_MODIFIER | PRIVATE_MODIFIER);
    let mut constant_items = PhpArray::create_empty();
    for constant_name in &class_description.constant_name_items {
        let constant_value = native_context.get_engine_inspector().read_constant_value(
            class_description.class_name.get_byte_slice(),
            constant_name.get_byte_slice(),
        )?;
        if find_constant_bits(native_context, &class_description.class_name, constant_name)
            & filter_bits
            != 0
        {
            constant_items.set_value(ArrayKey::String(constant_name.clone()), constant_value);
        }
    }
    Ok(PhpValue::Array(constant_items))
}

fn run_class_get_reflection_constants(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    let filter_bits = read_filter_argument(native_context)
        .unwrap_or(PUBLIC_MODIFIER | PROTECTED_MODIFIER | PRIVATE_MODIFIER);
    let mut constant_items = Vec::new();
    for constant_name in &class_description.constant_name_items {
        if find_constant_bits(native_context, &class_description.class_name, constant_name)
            & filter_bits
            == 0
        {
            continue;
        }
        constant_items.push(make_constant_object(
            native_context,
            &class_description.class_name,
            constant_name,
        )?);
    }
    Ok(make_list_value(constant_items))
}

/// `getConstant(string $name): mixed`: false (deprecated) when there is
/// no such constant.
fn run_class_get_constant(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    let constant_name = native_context.read_string_argument(0);
    for known_name in &class_description.constant_name_items {
        native_context.get_engine_inspector().read_constant_value(
            class_description.class_name.get_byte_slice(),
            known_name.get_byte_slice(),
        )?;
    }
    if !class_description
        .constant_name_items
        .contains(&constant_name)
    {
        report_plain_deprecation(
            native_context,
            "ReflectionClass::getConstant() for a non-existent constant is deprecated, use ReflectionClass::hasConstant() to check if the constant exists",
        );
        return Ok(PhpValue::Bool(false));
    }
    native_context.get_engine_inspector().read_constant_value(
        class_description.class_name.get_byte_slice(),
        constant_name.get_byte_slice(),
    )
}

fn run_class_get_reflection_constant(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    let constant_name = native_context.read_string_argument(0);
    if !class_description
        .constant_name_items
        .contains(&constant_name)
    {
        return Ok(PhpValue::Bool(false));
    }
    make_constant_object(
        native_context,
        &class_description.class_name,
        &constant_name,
    )
}

/// `getInterfaces(): array` of `ReflectionClass`, by name.
fn run_class_get_interfaces(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    let mut interface_items = PhpArray::create_empty();
    for interface_name in &class_description.interface_name_items {
        let interface_object = create_class_object(native_context, interface_name)?;
        interface_items.set_value(ArrayKey::String(interface_name.clone()), interface_object);
    }
    Ok(PhpValue::Array(interface_items))
}

fn run_class_get_interface_names(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    Ok(make_list_value(
        class_description
            .interface_name_items
            .iter()
            .cloned()
            .map(PhpValue::String)
            .collect(),
    ))
}

fn run_class_is_interface(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_class_description(native_context)?.class_kind == ClassKind::InterfaceKind,
    ))
}

fn run_class_get_traits(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    let mut trait_items = PhpArray::create_empty();
    for trait_name in &class_description.trait_name_items {
        let trait_object = create_class_object(native_context, trait_name)?;
        trait_items.set_value(ArrayKey::String(trait_name.clone()), trait_object);
    }
    Ok(PhpValue::Array(trait_items))
}

fn run_class_get_trait_names(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    Ok(make_list_value(
        class_description
            .trait_name_items
            .iter()
            .cloned()
            .map(PhpValue::String)
            .collect(),
    ))
}

/// `getTraitAliases(): array`: alias => `Trait::method`.
fn run_class_get_trait_aliases(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    let mut alias_array = PhpArray::create_empty();
    for (alias_name, target_text) in &class_description.trait_alias_items {
        alias_array.set_value(
            ArrayKey::String(alias_name.clone()),
            PhpValue::String(target_text.clone()),
        );
    }
    Ok(PhpValue::Array(alias_array))
}

fn run_class_is_trait(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_class_description(native_context)?.class_kind == ClassKind::TraitKind,
    ))
}

fn run_class_is_enum(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_class_description(native_context)?.class_kind == ClassKind::EnumKind,
    ))
}

fn run_class_is_abstract(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    Ok(PhpValue::Bool(
        class_description.is_explicit_abstract || class_description.has_abstract_method,
    ))
}

fn run_class_is_final(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_class_description(native_context)?.is_final,
    ))
}

fn run_class_is_read_only(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_class_description(native_context)?.is_readonly,
    ))
}

/// `getModifiers(): int`: final, explicit abstract and readonly.
fn run_class_get_modifiers(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    let mut modifier_bits = 0;
    if class_description.is_final {
        modifier_bits |= FINAL_MODIFIER;
    }
    if class_description.is_explicit_abstract {
        modifier_bits |= ABSTRACT_MODIFIER;
    }
    if class_description.is_readonly {
        modifier_bits |= READONLY_CLASS_MODIFIER;
    }
    Ok(PhpValue::Int(modifier_bits))
}

/// Whether a class is `target_name` or extends or implements it.
pub(crate) fn is_class_subtype(
    native_context: &mut dyn NativeContext,
    class_description: &ClassDescription,
    target_name: &PhpString,
) -> Result<bool, NativeError> {
    if is_same_class_name(&class_description.class_name, target_name)
        || class_description
            .interface_name_items
            .iter()
            .any(|interface_name| is_same_class_name(interface_name, target_name))
    {
        return Ok(true);
    }
    let mut parent_name = class_description.parent_name.clone();
    while let Some(current_parent) = parent_name {
        if is_same_class_name(&current_parent, target_name) {
            return Ok(true);
        }
        parent_name = native_context
            .get_engine_inspector()
            .describe_class(current_parent.get_byte_slice(), false)?
            .and_then(|parent_description| parent_description.parent_name);
    }
    Ok(false)
}

fn run_class_is_instance(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    let PhpValue::Object(checked_object) = native_context.read_argument(0) else {
        return Ok(PhpValue::Bool(false));
    };
    Ok(PhpValue::Bool(native_context.is_instance_of(
        &checked_object,
        &class_description.class_name.convert_to_lossy_text(),
    )))
}

/// php-src's `newInstance()` and `newInstanceArgs()`: the object, then its
/// public constructor with the arguments.
fn create_class_instance(
    native_context: &mut dyn NativeContext,
    argument_array: PhpArray,
) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    let class_text = class_description.class_name.convert_to_lossy_text();
    // A final built-in class (`Closure`, `Generator`) has its own rules
    // for `new`.
    if class_description.is_internal && class_description.is_final {
        let argument_items = argument_array
            .iterate_entry_items()
            .map(|(_, argument_value)| argument_value.clone())
            .collect();
        return Ok(PhpValue::Object(
            native_context.create_object(&class_text, argument_items)?,
        ));
    }
    let constructor_access = find_constructor_access(native_context, &class_description);
    if constructor_access
        .is_some_and(|constructor_access| constructor_access != MemberAccess::PublicAccess)
    {
        // php-src marks the object as never constructed: no destructor.
        let new_object = native_context.create_bare_object(&class_text)?;
        new_object.mark_destructed();
        return Err(create_reflection_error(format!(
            "Access to non-public constructor of class {}",
            make_display_name(&class_description.class_name)
        )));
    }
    let new_object = native_context.create_bare_object(&class_text)?;
    let Some(constructor_name) = class_description.constructor_name.clone() else {
        if !argument_array.is_empty() {
            return Err(create_reflection_error(format!(
                "Class {} does not have a constructor, so you cannot pass any constructor arguments",
                make_display_name(&class_description.class_name)
            )));
        }
        return Ok(PhpValue::Object(new_object));
    };
    let construct_result = native_context.get_engine_inspector().call_function_target(
        &FunctionTarget::ClassMethod {
            class_name: class_description.class_name.clone(),
            method_name: constructor_name,
        },
        Some(new_object.clone()),
        &argument_array,
    );
    if construct_result.is_err() {
        // A constructor that threw: the object is never destructed.
        new_object.mark_destructed();
    }
    construct_result?;
    Ok(PhpValue::Object(new_object))
}

/// `newInstance(mixed ...$args): object`
fn run_class_new_instance(native_context: &mut dyn NativeContext) -> NativeResult {
    let argument_array = match native_context.read_argument(0) {
        PhpValue::Array(argument_array) => argument_array,
        _ => PhpArray::create_empty(),
    };
    create_class_instance(native_context, argument_array)
}

/// `newInstanceArgs(array $args = []): ?object`
fn run_class_new_instance_args(native_context: &mut dyn NativeContext) -> NativeResult {
    run_class_new_instance(native_context)
}

/// `newInstanceWithoutConstructor(): object`: not for a final built-in
/// class with Rust data (`Closure`, `Generator`).
fn run_class_new_instance_without_constructor(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    if class_description.is_internal && class_description.is_final {
        return Err(create_reflection_error(format!(
            "Class {} is an internal class marked as final that cannot be instantiated without invoking its constructor",
            make_display_name(&class_description.class_name)
        )));
    }
    let new_object =
        native_context.create_bare_object(&class_description.class_name.convert_to_lossy_text())?;
    Ok(PhpValue::Object(new_object))
}

fn run_class_get_parent_class(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    match &class_description.parent_name {
        Some(parent_name) => create_class_object(native_context, parent_name),
        None => Ok(PhpValue::Bool(false)),
    }
}

/// The class a `ReflectionClass|string` argument names.
fn read_class_argument(
    native_context: &mut dyn NativeContext,
    missing_word: &str,
) -> Result<Rc<ClassDescription>, NativeError> {
    match native_context.read_argument(0) {
        PhpValue::Object(class_object) => {
            let class_payload = class_object
                .get_native_payload()
                .filter(|native_payload| native_payload.as_any().is::<crate::ReflectionPayload>());
            let subject = class_payload.and_then(|native_payload| {
                native_payload
                    .as_any()
                    .downcast_ref::<crate::ReflectionPayload>()
                    .and_then(|reflection_payload| reflection_payload.read_subject())
            });
            match subject {
                Some(ReflectionSubject::ClassSubject(class_subject)) => {
                    Ok(class_subject.class_description)
                }
                _ => Err(NativeError::create_throw(
                    "Error",
                    "Internal error: Failed to retrieve the argument's reflection object",
                )),
            }
        }
        class_value => {
            let class_name = native_context.convert_to_string(&class_value)?;
            match native_context
                .get_engine_inspector()
                .describe_class(class_name.get_byte_slice(), true)?
            {
                Some(class_description) => Ok(Rc::new(class_description)),
                None => Err(create_reflection_error(format!(
                    "{missing_word} \"{}\" does not exist",
                    class_name.convert_to_lossy_text()
                ))),
            }
        }
    }
}

/// `isSubclassOf(ReflectionClass|string $class): bool`: a parent or an
/// interface, not the class itself.
fn run_class_is_subclass_of(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    let target_description = read_class_argument(native_context, "Class")?;
    if is_same_class_name(
        &class_description.class_name,
        &target_description.class_name,
    ) {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(is_class_subtype(
        native_context,
        &class_description,
        &target_description.class_name,
    )?))
}

fn run_class_implements_interface(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    let interface_description = read_class_argument(native_context, "Interface")?;
    if interface_description.class_kind != ClassKind::InterfaceKind {
        return Err(create_reflection_error(format!(
            "{} is not an interface",
            make_display_name(&interface_description.class_name)
        )));
    }
    Ok(PhpValue::Bool(is_class_subtype(
        native_context,
        &class_description,
        &interface_description.class_name,
    )?))
}

/// The class's static properties, in its property order.
fn collect_static_names(
    native_context: &mut dyn NativeContext,
    class_description: &ClassDescription,
) -> Vec<PhpString> {
    class_description
        .property_name_items
        .iter()
        .filter(|property_name| {
            native_context
                .get_engine_inspector()
                .describe_property(
                    class_description.class_name.get_byte_slice(),
                    property_name.get_byte_slice(),
                )
                .is_some_and(|property_description| property_description.is_static)
        })
        .cloned()
        .collect()
}

/// `getStaticProperties(): array`: current values (an uninitialized typed
/// one is left out).
fn run_class_get_static_properties(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    let mut property_items = PhpArray::create_empty();
    for property_name in collect_static_names(native_context, &class_description) {
        let property_value = native_context.get_engine_inspector().read_static_property(
            class_description.class_name.get_byte_slice(),
            property_name.get_byte_slice(),
        )?;
        if !matches!(property_value, PhpValue::Uninitialized) {
            property_items.set_value(ArrayKey::String(property_name), property_value);
        }
    }
    Ok(PhpValue::Array(property_items))
}

/// `getStaticPropertyValue(string $name, mixed $default = UNKNOWN): mixed`
fn run_class_get_static_property_value(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    let property_name = native_context.read_string_argument(0);
    let is_static = native_context
        .get_engine_inspector()
        .describe_property(
            class_description.class_name.get_byte_slice(),
            property_name.get_byte_slice(),
        )
        .is_some_and(|property_description| property_description.is_static);
    if is_static {
        let property_value = native_context.get_engine_inspector().read_static_property(
            class_description.class_name.get_byte_slice(),
            property_name.get_byte_slice(),
        )?;
        if !matches!(property_value, PhpValue::Uninitialized) {
            return Ok(property_value);
        }
    }
    if native_context.is_argument_passed(1) {
        return Ok(native_context.read_argument(1));
    }
    if is_static {
        return Err(NativeError::create_throw(
            "Error",
            format!(
                "Typed property {}::${} must not be accessed before initialization",
                make_display_name(&class_description.class_name),
                property_name.convert_to_lossy_text()
            ),
        ));
    }
    Err(create_reflection_error(format!(
        "Property {}::${} does not exist",
        make_display_name(&class_description.class_name),
        property_name.convert_to_lossy_text()
    )))
}

/// `setStaticPropertyValue(string $name, mixed $value): void`
fn run_class_set_static_property_value(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    let property_name = native_context.read_string_argument(0);
    let new_value = native_context.read_argument(1);
    let is_static = native_context
        .get_engine_inspector()
        .describe_property(
            class_description.class_name.get_byte_slice(),
            property_name.get_byte_slice(),
        )
        .is_some_and(|property_description| property_description.is_static);
    if !is_static {
        return Err(create_reflection_error(format!(
            "Class {} does not have a property named {}",
            make_display_name(&class_description.class_name),
            property_name.convert_to_lossy_text()
        )));
    }
    native_context
        .get_engine_inspector()
        .write_static_property(
            class_description.class_name.get_byte_slice(),
            property_name.get_byte_slice(),
            new_value,
        )?;
    Ok(PhpValue::Null)
}

fn run_class_get_default_properties(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    Ok(PhpValue::Array(
        native_context
            .get_engine_inspector()
            .read_default_properties(class_description.class_name.get_byte_slice())?,
    ))
}

/// `isIterable(): bool`: an instantiable class that is `Traversable`.
fn run_class_is_iterable(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    if class_description.class_kind == ClassKind::InterfaceKind
        || class_description.class_kind == ClassKind::TraitKind
        || class_description.is_explicit_abstract
        || class_description.has_abstract_method
    {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(
        class_description
            .interface_name_items
            .iter()
            .any(|interface_name| {
                interface_name
                    .get_byte_slice()
                    .eq_ignore_ascii_case(b"Traversable")
            }),
    ))
}

fn run_class_get_extension_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    Ok(match &class_description.extension_name {
        Some(extension_name) if class_description.is_internal => {
            PhpValue::from(extension_name.as_str())
        }
        _ => PhpValue::Bool(false),
    })
}

/// The class name up to and after its last backslash.
fn split_class_name(class_name: &PhpString) -> Option<(PhpString, PhpString)> {
    let name_bytes = class_name.get_byte_slice();
    let backslash_position = name_bytes
        .iter()
        .rposition(|name_byte| *name_byte == b'\\')?;
    Some((
        PhpString::from(&name_bytes[..backslash_position]),
        PhpString::from(&name_bytes[backslash_position + 1..]),
    ))
}

fn run_class_in_namespace(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    Ok(PhpValue::Bool(
        split_class_name(&class_description.class_name).is_some(),
    ))
}

fn run_class_get_namespace_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    Ok(PhpValue::String(
        split_class_name(&class_description.class_name)
            .map_or_else(PhpString::create_empty, |(namespace_name, _)| {
                namespace_name
            }),
    ))
}

fn run_class_get_short_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_description = read_class_description(native_context)?;
    Ok(PhpValue::String(
        split_class_name(&class_description.class_name).map_or_else(
            || class_description.class_name.clone(),
            |(_, short_name)| short_name,
        ),
    ))
}
