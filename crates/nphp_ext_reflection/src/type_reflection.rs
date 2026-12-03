//! `ReflectionType`, `ReflectionNamedType`, `ReflectionUnionType` and
//! `ReflectionIntersectionType` (php-src's `reflection_type_factory()`
//! and the `ReflectionType` methods).

use nphp_ext_api::{
    NativeContext, NativeError, NativeHandler, NativeResult, PhpString, PhpValue, TypeDescription,
    TypePart,
};

use crate::{
    ReflectionSubject, make_display_name, make_list_value, make_reflection_object,
    read_this_subject,
};

pub(crate) const TYPE_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("ReflectionType", "allowsNull", run_type_allows_null),
    ("ReflectionType", "__toString", run_type_to_string),
    ("ReflectionNamedType", "getName", run_named_type_get_name),
    (
        "ReflectionNamedType",
        "isBuiltin",
        run_named_type_is_builtin,
    ),
    ("ReflectionUnionType", "getTypes", run_union_type_get_types),
    (
        "ReflectionIntersectionType",
        "getTypes",
        run_intersection_type_get_types,
    ),
];

/// php-src's `get_type_kind()` and `reflection_type_factory()`: one part
/// (besides `null`) is a named type, `A&B` alone an intersection type,
/// anything else a union type.
pub(crate) fn make_type_object(
    native_context: &mut dyn NativeContext,
    type_description: &TypeDescription,
) -> NativeResult {
    let other_part_count = count_non_null_parts(type_description);
    let has_null = type_description
        .part_items
        .contains(&TypePart::BuiltinPart("null"));
    let class_name = match type_description.part_items.as_slice() {
        [TypePart::IntersectionPart(_)] => "ReflectionIntersectionType",
        _ if other_part_count == 1
            && !(has_null
                && type_description
                    .part_items
                    .iter()
                    .any(|type_part| matches!(type_part, TypePart::IntersectionPart(_)))) =>
        {
            "ReflectionNamedType"
        }
        _ if other_part_count == 0 => "ReflectionNamedType",
        _ => "ReflectionUnionType",
    };
    let type_object = make_reflection_object(
        native_context,
        class_name,
        ReflectionSubject::DescribedType(type_description.clone()),
        None,
        None,
    )?;
    Ok(PhpValue::Object(type_object))
}

fn count_non_null_parts(type_description: &TypeDescription) -> usize {
    type_description
        .part_items
        .iter()
        .filter(|type_part| **type_part != TypePart::BuiltinPart("null"))
        .count()
}

/// A part of a type as a type of its own.
fn describe_type_part(type_part: &TypePart) -> TypeDescription {
    let type_text = match type_part {
        TypePart::BuiltinPart(builtin_name) => builtin_name.to_string(),
        TypePart::ClassPart(class_name) => make_display_name(class_name),
        TypePart::IntersectionPart(name_items) => name_items
            .iter()
            .map(make_display_name)
            .collect::<Vec<_>>()
            .join("&"),
    };
    TypeDescription {
        type_text,
        allows_null: matches!(type_part, TypePart::BuiltinPart("null" | "mixed")),
        part_items: vec![type_part.clone()],
    }
}

fn read_type_subject(native_context: &dyn NativeContext) -> Result<TypeDescription, NativeError> {
    match read_this_subject(native_context)? {
        ReflectionSubject::DescribedType(type_description) => Ok(type_description),
        _ => Err(NativeError::create_throw(
            "Error",
            "Internal error: Failed to retrieve the reflection object",
        )),
    }
}

/// `ReflectionType::allowsNull(): bool`
fn run_type_allows_null(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_type_subject(native_context)?.allows_null,
    ))
}

/// `ReflectionType::__toString(): string`
fn run_type_to_string(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::from(
        read_type_subject(native_context)?.type_text.as_str(),
    ))
}

/// `ReflectionNamedType::getName(): string`: the type without its `null`
/// (`?int` is `int`).
fn run_named_type_get_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let type_description = read_type_subject(native_context)?;
    let named_part = type_description
        .part_items
        .iter()
        .find(|type_part| **type_part != TypePart::BuiltinPart("null"))
        .or_else(|| type_description.part_items.first());
    let type_name = match named_part {
        Some(TypePart::BuiltinPart(builtin_name)) => builtin_name.to_string(),
        Some(TypePart::ClassPart(class_name)) => make_display_name(class_name),
        Some(intersection_part) => describe_type_part(intersection_part).type_text,
        None => type_description.type_text,
    };
    Ok(PhpValue::String(PhpString::from(type_name.as_str())))
}

/// `ReflectionNamedType::isBuiltin(): bool` (`static` and class names
/// aren't).
fn run_named_type_is_builtin(native_context: &mut dyn NativeContext) -> NativeResult {
    let type_description = read_type_subject(native_context)?;
    let named_part = type_description
        .part_items
        .iter()
        .find(|type_part| **type_part != TypePart::BuiltinPart("null"))
        .or_else(|| type_description.part_items.first());
    Ok(PhpValue::Bool(matches!(
        named_part,
        Some(TypePart::BuiltinPart(builtin_name)) if *builtin_name != "static"
    )))
}

/// `ReflectionUnionType::getTypes(): array`: each part (and `null`) as a
/// type.
fn run_union_type_get_types(native_context: &mut dyn NativeContext) -> NativeResult {
    let type_description = read_type_subject(native_context)?;
    let mut type_items = Vec::new();
    for type_part in &type_description.part_items {
        type_items.push(make_type_object(
            native_context,
            &describe_type_part(type_part),
        )?);
    }
    Ok(make_list_value(type_items))
}

/// `ReflectionIntersectionType::getTypes(): array`: each class.
fn run_intersection_type_get_types(native_context: &mut dyn NativeContext) -> NativeResult {
    let type_description = read_type_subject(native_context)?;
    let mut type_items = Vec::new();
    for type_part in &type_description.part_items {
        if let TypePart::IntersectionPart(name_items) = type_part {
            for class_name in name_items {
                let class_part = TypePart::ClassPart(class_name.clone());
                type_items.push(make_type_object(
                    native_context,
                    &describe_type_part(&class_part),
                )?);
            }
        }
    }
    Ok(make_list_value(type_items))
}
