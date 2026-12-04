//! The `__toString()` exports: the text `echo new ReflectionClass(...)`
//! prints (php-src's `_class_string()`, `_function_string()`,
//! `_parameter_string()`, `_property_string()`, `_class_const_string()`,
//! `_enum_case_string()` and `_const_string()`).

use std::rc::Rc;

use nphp_ext_api::nphp_runtime::float_format::{format_float, format_float_with_zero_fraction};
use nphp_ext_api::{
    ArrayKey, ClassDescription, ClassKind, ConstantDescription, FunctionDescription,
    FunctionTarget, MemberAccess, NativeContext, NativeError, NativeHandler, NativeResult,
    ObjectHandle, PhpArray, PhpString, PhpValue, PropertyDescription,
};

use crate::class_reflection::is_class_subtype;
use crate::{FunctionSubject, ReflectionSubject, read_this_subject};

pub(crate) const EXPORT_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("ReflectionClass", "__toString", run_class_to_string),
    ("ReflectionFunction", "__toString", run_function_to_string),
    ("ReflectionMethod", "__toString", run_function_to_string),
    ("ReflectionParameter", "__toString", run_parameter_to_string),
    ("ReflectionProperty", "__toString", run_property_to_string),
    (
        "ReflectionClassConstant",
        "__toString",
        run_class_constant_to_string,
    ),
    ("ReflectionAttribute", "__toString", run_attribute_to_string),
    ("ReflectionConstant", "__toString", run_constant_to_string),
];

fn make_retrieve_error() -> NativeError {
    NativeError::create_throw(
        "Error",
        "Internal error: Failed to retrieve the reflection object",
    )
}

fn make_text_value(export_text: String) -> NativeResult {
    Ok(PhpValue::String(PhpString::from(export_text.as_str())))
}

/// `ReflectionClass::__toString()` (and `ReflectionObject`'s, with its
/// dynamic properties).
fn run_class_to_string(native_context: &mut dyn NativeContext) -> NativeResult {
    let ReflectionSubject::ClassSubject(class_subject) = read_this_subject(native_context)? else {
        return Err(make_retrieve_error());
    };
    let mut export_text = String::new();
    append_class_text(
        native_context,
        &mut export_text,
        &class_subject.class_description,
        class_subject.reflected_object.as_ref(),
        "",
    )?;
    make_text_value(export_text)
}

/// `ReflectionFunction::__toString()` and `ReflectionMethod::__toString()`.
fn run_function_to_string(native_context: &mut dyn NativeContext) -> NativeResult {
    let ReflectionSubject::FunctionSubject(function_subject) = read_this_subject(native_context)?
    else {
        return Err(make_retrieve_error());
    };
    let scope_class = match &function_subject.reflected_class {
        Some(reflected_class) => native_context
            .get_engine_inspector()
            .describe_class(reflected_class.get_byte_slice(), false)?,
        None => None,
    };
    let mut export_text = String::new();
    append_function_text(
        native_context,
        &mut export_text,
        &function_subject,
        scope_class.as_ref(),
        "",
    )?;
    make_text_value(export_text)
}

fn run_parameter_to_string(native_context: &mut dyn NativeContext) -> NativeResult {
    let ReflectionSubject::ParameterSubject(parameter_subject) = read_this_subject(native_context)?
    else {
        return Err(make_retrieve_error());
    };
    let mut export_text = String::new();
    append_parameter_text(
        native_context,
        &mut export_text,
        &parameter_subject.function_subject,
        parameter_subject.parameter_index,
    )?;
    make_text_value(export_text)
}

fn run_property_to_string(native_context: &mut dyn NativeContext) -> NativeResult {
    let ReflectionSubject::PropertySubject(property_subject) = read_this_subject(native_context)?
    else {
        return Err(make_retrieve_error());
    };
    let mut export_text = String::new();
    match &property_subject.property_description {
        Some(property_description) => {
            let default_value = read_property_default(
                native_context,
                &property_subject.reflected_class,
                property_description,
            )?;
            append_property_text(
                &mut export_text,
                property_description,
                default_value.as_ref(),
                "",
                native_context,
            );
        }
        None => append_dynamic_property_text(&mut export_text, &property_subject.property_name, ""),
    }
    make_text_value(export_text)
}

fn run_class_constant_to_string(native_context: &mut dyn NativeContext) -> NativeResult {
    let ReflectionSubject::ConstantSubject(constant_subject) = read_this_subject(native_context)?
    else {
        return Err(make_retrieve_error());
    };
    let mut export_text = String::new();
    append_class_constant_text(
        native_context,
        &mut export_text,
        &constant_subject.constant_description,
        "",
    )?;
    make_text_value(export_text)
}

/// `ReflectionAttribute::__toString()`: its name and arguments.
fn run_attribute_to_string(native_context: &mut dyn NativeContext) -> NativeResult {
    let ReflectionSubject::AttributeSubject(attribute_description) =
        read_this_subject(native_context)?
    else {
        return Err(make_retrieve_error());
    };
    let mut export_text = format!(
        "Attribute [ {} ]",
        attribute_description.attribute_name.convert_to_lossy_text()
    );
    if attribute_description.argument_name_items.is_empty() {
        export_text.push('\n');
        return make_text_value(export_text);
    }
    let argument_array = native_context
        .get_engine_inspector()
        .evaluate_attribute_arguments(&attribute_description)?;
    let argument_items: Vec<PhpValue> = argument_array
        .iterate_entry_items()
        .map(|(_, argument_value)| argument_value.clone())
        .collect();
    export_text.push_str(" {\n");
    export_text.push_str(&format!(
        "  - Arguments [{}] {{\n",
        attribute_description.argument_name_items.len()
    ));
    for (argument_index, argument_name) in
        attribute_description.argument_name_items.iter().enumerate()
    {
        export_text.push_str(&format!("    Argument #{argument_index} [ "));
        if let Some(argument_name) = argument_name {
            export_text.push_str(&argument_name.convert_to_lossy_text());
            export_text.push_str(" = ");
        }
        if let Some(argument_value) = argument_items.get(argument_index) {
            append_default_value(&mut export_text, argument_value, native_context);
        }
        export_text.push_str(" ]\n");
    }
    export_text.push_str("  }\n}\n");
    make_text_value(export_text)
}

/// `ReflectionConstant::__toString()` (php-src's `_const_string()`).
fn run_constant_to_string(native_context: &mut dyn NativeContext) -> NativeResult {
    let ReflectionSubject::GlobalConstantSubject(constant_subject) =
        read_this_subject(native_context)?
    else {
        return Err(make_retrieve_error());
    };
    let constant_description = constant_subject.read_description();
    let mut flag_items = Vec::new();
    if constant_description.file_path.is_none() {
        flag_items.push("persistent");
    }
    if constant_description.is_deprecated {
        flag_items.push("deprecated");
    }
    let mut export_text = String::from("Constant [ ");
    if !flag_items.is_empty() {
        export_text.push_str(&format!("<{}> ", flag_items.join(", ")));
    }
    export_text.push_str(describe_value_type(&constant_description.constant_value));
    export_text.push(' ');
    export_text.push_str(&constant_description.constant_name.convert_to_lossy_text());
    export_text.push_str(" ] { ");
    append_plain_value(
        &mut export_text,
        &constant_description.constant_value,
        native_context,
    );
    export_text.push_str(" }\n");
    make_text_value(export_text)
}

/// php-src's `zend_zval_type_name()`.
fn describe_value_type(php_value: &PhpValue) -> &'static str {
    match php_value.resolve_reference() {
        PhpValue::Null | PhpValue::Uninitialized => "null",
        PhpValue::Bool(_) => "bool",
        PhpValue::Int(_) => "int",
        PhpValue::Float(_) => "float",
        PhpValue::String(_) => "string",
        PhpValue::Array(_) => "array",
        _ => "object",
    }
}

/// A value as php-src's `zval_get_tmp_string()` writes it in a constant's
/// export (`Array`, `Object`, a float to `precision`).
fn append_plain_value(
    export_text: &mut String,
    php_value: &PhpValue,
    native_context: &dyn NativeContext,
) {
    match php_value.resolve_reference() {
        PhpValue::Null | PhpValue::Uninitialized | PhpValue::Bool(false) => {}
        PhpValue::Bool(true) => export_text.push('1'),
        PhpValue::Int(int_value) => export_text.push_str(&int_value.to_string()),
        PhpValue::Float(float_value) => export_text.push_str(&format_float(
            float_value,
            native_context.get_runtime_setting().precision,
        )),
        PhpValue::String(string_value) => {
            export_text.push_str(&string_value.convert_to_lossy_text())
        }
        PhpValue::Array(_) => export_text.push_str("Array"),
        _ => export_text.push_str("Object"),
    }
}

/// php-src's `format_default_value()`: a default as PHP code (`NULL`,
/// `'text'`, `[1, 'a' => 2]`, an enum case).
fn append_default_value(
    export_text: &mut String,
    php_value: &PhpValue,
    native_context: &dyn NativeContext,
) {
    match php_value.resolve_reference() {
        PhpValue::Null | PhpValue::Uninitialized => export_text.push_str("NULL"),
        PhpValue::Bool(bool_value) => {
            export_text.push_str(if bool_value { "true" } else { "false" })
        }
        PhpValue::Int(int_value) => export_text.push_str(&int_value.to_string()),
        PhpValue::Float(float_value) => export_text.push_str(&format_float_with_zero_fraction(
            float_value,
            native_context.get_runtime_setting().precision,
        )),
        PhpValue::String(string_value) => {
            export_text.push('\'');
            append_escaped_text(export_text, string_value.get_byte_slice());
            export_text.push('\'');
        }
        PhpValue::Array(array_value) => {
            append_array_default(export_text, &array_value, native_context)
        }
        PhpValue::Object(object_handle) => {
            if object_handle.is_uncomparable() {
                export_text.push_str(&object_handle.get_display_class_name());
                export_text.push_str("::");
                if let Some(PhpValue::String(case_name)) =
                    object_handle.read_property(&PhpString::from("name"))
                {
                    export_text.push_str(&case_name.convert_to_lossy_text());
                }
            } else {
                export_text.push_str(&format!(
                    "object({})",
                    object_handle.get_display_class_name()
                ));
            }
        }
        _ => {}
    }
}

fn append_array_default(
    export_text: &mut String,
    array_value: &PhpArray,
    native_context: &dyn NativeContext,
) {
    let is_list = array_value
        .iterate_entry_items()
        .enumerate()
        .all(|(entry_index, (array_key, _))| array_key == ArrayKey::Int(entry_index as i64));
    export_text.push('[');
    for (entry_index, (array_key, element_value)) in array_value.iterate_entry_items().enumerate() {
        if entry_index > 0 {
            export_text.push_str(", ");
        }
        if !is_list {
            match &array_key {
                ArrayKey::String(string_key) => {
                    export_text.push('\'');
                    append_escaped_text(export_text, string_key.get_byte_slice());
                    export_text.push('\'');
                }
                ArrayKey::Int(int_key) => export_text.push_str(&int_key.to_string()),
            }
            export_text.push_str(" => ");
        }
        append_default_value(export_text, element_value, native_context);
    }
    export_text.push(']');
}

/// php-src's `smart_str_append_escaped()`.
fn append_escaped_text(export_text: &mut String, text_bytes: &[u8]) {
    for &text_byte in text_bytes {
        match text_byte {
            b'\n' => export_text.push_str("\\n"),
            b'\r' => export_text.push_str("\\r"),
            b'\t' => export_text.push_str("\\t"),
            0x0c => export_text.push_str("\\f"),
            0x0b => export_text.push_str("\\v"),
            b'\\' => export_text.push_str("\\\\"),
            0x1b => export_text.push_str("\\e"),
            32..=126 => export_text.push(text_byte as char),
            _ => export_text.push_str(&format!("\\x{text_byte:02X}")),
        }
    }
}

fn describe_access_word(member_access: MemberAccess) -> &'static str {
    match member_access {
        MemberAccess::PublicAccess => "public",
        MemberAccess::ProtectedAccess => "protected",
        MemberAccess::PrivateAccess => "private",
    }
}

/// php-src's `_class_string()`.
fn append_class_text(
    native_context: &mut dyn NativeContext,
    export_text: &mut String,
    class_description: &ClassDescription,
    reflected_object: Option<&ObjectHandle>,
    indent_text: &str,
) -> Result<(), NativeError> {
    let sub_indent = format!("{indent_text}    ");
    let class_name = &class_description.class_name;
    if let Some(doc_comment) = &class_description.source_location.doc_comment {
        export_text.push_str(indent_text);
        export_text.push_str(&doc_comment.convert_to_lossy_text());
        export_text.push('\n');
    }
    let kind_word = match class_description.class_kind {
        ClassKind::InterfaceKind => "Interface",
        ClassKind::TraitKind => "Trait",
        ClassKind::EnumKind => "Enum",
        ClassKind::PlainClass => "Class",
    };
    if reflected_object.is_some() {
        export_text.push_str(&format!("{indent_text}Object of class [ "));
    } else {
        export_text.push_str(&format!("{indent_text}{kind_word} [ "));
    }
    if class_description.is_internal {
        export_text.push_str("<internal");
        if let Some(extension_name) = &class_description.extension_name {
            export_text.push(':');
            export_text.push_str(extension_name);
        }
    } else {
        export_text.push_str("<user");
    }
    export_text.push_str("> ");
    if class_description.class_kind != ClassKind::TraitKind
        && is_class_subtype(
            native_context,
            class_description,
            &PhpString::from("Traversable"),
        )?
    {
        export_text.push_str("<iterateable> ");
    }
    match class_description.class_kind {
        ClassKind::InterfaceKind => export_text.push_str("interface "),
        ClassKind::TraitKind => export_text.push_str("trait "),
        ClassKind::EnumKind => export_text.push_str("enum "),
        ClassKind::PlainClass => {
            if class_description.is_explicit_abstract || class_description.has_abstract_method {
                export_text.push_str("abstract ");
            }
            if class_description.is_final {
                export_text.push_str("final ");
            }
            if class_description.is_readonly {
                export_text.push_str("readonly ");
            }
            export_text.push_str("class ");
        }
    }
    export_text.push_str(&class_name.convert_to_lossy_text());
    if let Some(parent_name) = &class_description.parent_name {
        export_text.push_str(&format!(" extends {}", parent_name.convert_to_lossy_text()));
    }
    if let Some(backing_type) = class_description.enum_backing_type {
        export_text.push_str(&format!(": {backing_type}"));
    }
    if !class_description.interface_name_items.is_empty() {
        let joined_names = class_description
            .interface_name_items
            .iter()
            .map(PhpString::convert_to_lossy_text)
            .collect::<Vec<_>>()
            .join(", ");
        if class_description.class_kind == ClassKind::InterfaceKind {
            export_text.push_str(&format!(" extends {joined_names}"));
        } else {
            export_text.push_str(&format!(" implements {joined_names}"));
        }
    }
    export_text.push_str(" ] {\n");
    if !class_description.is_internal
        && let Some(file_path) = &class_description.source_location.file_path
    {
        export_text.push_str(&format!(
            "{indent_text}  @@ {file_path} {}-{}\n",
            class_description.source_location.start_line,
            class_description.source_location.end_line
        ));
    }
    // Constants, with the enum cases first.
    let mut case_text = String::new();
    let mut case_count = 0;
    let mut constant_text = String::new();
    let mut constant_count = 0;
    for constant_name in &class_description.constant_name_items {
        let Some(constant_description) = native_context
            .get_engine_inspector()
            .describe_constant(class_name.get_byte_slice(), constant_name.get_byte_slice())
        else {
            continue;
        };
        if constant_description.is_enum_case {
            let case_value = native_context
                .get_engine_inspector()
                .read_constant_value(class_name.get_byte_slice(), constant_name.get_byte_slice())?;
            case_text.push_str(&format!(
                "{sub_indent}Case {}",
                constant_name.convert_to_lossy_text()
            ));
            if class_description.enum_backing_type.is_some()
                && let PhpValue::Object(case_object) = &case_value
                && let Some(backing_value) = case_object.read_property(&PhpString::from("value"))
            {
                case_text.push_str(" = ");
                append_plain_value(&mut case_text, &backing_value, native_context);
            }
            case_text.push('\n');
            case_count += 1;
        } else {
            append_class_constant_text(
                native_context,
                &mut constant_text,
                &constant_description,
                &sub_indent,
            )?;
            constant_count += 1;
        }
    }
    if case_count > 0 {
        export_text.push_str(&format!(
            "\n{indent_text}  - Enum cases [{case_count}] {{\n"
        ));
        export_text.push_str(&case_text);
        export_text.push_str(&format!("{indent_text}  }}\n"));
    }
    export_text.push_str(&format!(
        "\n{indent_text}  - Constants [{constant_count}] {{\n"
    ));
    export_text.push_str(&constant_text);
    export_text.push_str(&format!("{indent_text}  }}\n"));
    // Properties: a parent's private ones aren't the class's.
    let mut property_items = Vec::new();
    for property_name in &class_description.property_name_items {
        if let Some(property_description) = native_context
            .get_engine_inspector()
            .describe_property(class_name.get_byte_slice(), property_name.get_byte_slice())
            && !(property_description.property_access == MemberAccess::PrivateAccess
                && !is_same_name(&property_description.declaring_class_name, class_name))
        {
            property_items.push(property_description);
        }
    }
    let default_table = if class_description.class_kind == ClassKind::InterfaceKind {
        PhpArray::create_empty()
    } else {
        native_context
            .get_engine_inspector()
            .read_default_properties(class_name.get_byte_slice())
            .unwrap_or_else(|_| PhpArray::create_empty())
    };
    let read_default = |property_description: &PropertyDescription| {
        if !property_description.has_default_value {
            return None;
        }
        default_table
            .get_value(&ArrayKey::String(
                property_description.property_name.clone(),
            ))
            .cloned()
            .or(Some(PhpValue::Null))
    };
    let static_items: Vec<&PropertyDescription> = property_items
        .iter()
        .filter(|property| property.is_static)
        .collect();
    export_text.push_str(&format!(
        "\n{indent_text}  - Static properties [{}] {{\n",
        static_items.len()
    ));
    for property_description in &static_items {
        let default_value = read_default(property_description);
        append_property_text(
            export_text,
            property_description,
            default_value.as_ref(),
            &sub_indent,
            native_context,
        );
    }
    export_text.push_str(&format!("{indent_text}  }}\n"));
    // Methods: a parent's private ones aren't the class's.
    let mut method_items = Vec::new();
    for method_name in &class_description.method_name_items {
        let function_target = FunctionTarget::ClassMethod {
            class_name: class_name.clone(),
            method_name: method_name.clone(),
        };
        let Some(function_description) = native_context
            .get_engine_inspector()
            .describe_function(&function_target)
        else {
            continue;
        };
        if function_description.method_access == MemberAccess::PrivateAccess
            && !function_description
                .declaring_class_name
                .as_ref()
                .is_some_and(|declaring_name| is_same_name(declaring_name, class_name))
        {
            continue;
        }
        method_items.push(FunctionSubject {
            function_target,
            function_description: Rc::new(function_description),
            reflected_class: Some(class_name.clone()),
        });
    }
    let static_method_items: Vec<&FunctionSubject> = method_items
        .iter()
        .filter(|method_subject| method_subject.function_description.is_static)
        .collect();
    export_text.push_str(&format!(
        "\n{indent_text}  - Static methods [{}] {{",
        static_method_items.len()
    ));
    if static_method_items.is_empty() {
        export_text.push('\n');
    }
    for method_subject in &static_method_items {
        export_text.push('\n');
        append_function_text(
            native_context,
            export_text,
            method_subject,
            Some(class_description),
            &sub_indent,
        )?;
    }
    export_text.push_str(&format!("{indent_text}  }}\n"));
    let instance_items: Vec<&PropertyDescription> = property_items
        .iter()
        .filter(|property| !property.is_static)
        .collect();
    export_text.push_str(&format!(
        "\n{indent_text}  - Properties [{}] {{\n",
        instance_items.len()
    ));
    for property_description in &instance_items {
        let default_value = read_default(property_description);
        append_property_text(
            export_text,
            property_description,
            default_value.as_ref(),
            &sub_indent,
            native_context,
        );
    }
    export_text.push_str(&format!("{indent_text}  }}\n"));
    if let Some(reflected_object) = reflected_object {
        // A name the class or an ancestor declares (a parent's private
        // property too) isn't dynamic.
        let mut declared_name_items = class_description.property_name_items.clone();
        let mut ancestor_name = class_description.parent_name.clone();
        while let Some(parent_name) = ancestor_name {
            let Some(parent_description) = native_context
                .get_engine_inspector()
                .describe_class(parent_name.get_byte_slice(), false)?
            else {
                break;
            };
            declared_name_items.extend(parent_description.property_name_items.iter().cloned());
            ancestor_name = parent_description.parent_name.clone();
        }
        let mut dynamic_text = String::new();
        let mut dynamic_count = 0;
        for (property_key, _) in reflected_object.get_property_table().iterate_entry_items() {
            let ArrayKey::String(property_name) = property_key else {
                continue;
            };
            if property_name
                .get_byte_slice()
                .first()
                .is_none_or(|first_byte| *first_byte == 0)
                || declared_name_items.contains(&property_name)
            {
                continue;
            }
            append_dynamic_property_text(&mut dynamic_text, &property_name, &sub_indent);
            dynamic_count += 1;
        }
        export_text.push_str(&format!(
            "\n{indent_text}  - Dynamic properties [{dynamic_count}] {{\n"
        ));
        export_text.push_str(&dynamic_text);
        export_text.push_str(&format!("{indent_text}  }}\n"));
    }
    let instance_method_items: Vec<&FunctionSubject> = method_items
        .iter()
        .filter(|method_subject| !method_subject.function_description.is_static)
        .collect();
    export_text.push_str(&format!(
        "\n{indent_text}  - Methods [{}] {{",
        instance_method_items.len()
    ));
    if instance_method_items.is_empty() {
        export_text.push('\n');
    }
    for method_subject in &instance_method_items {
        export_text.push('\n');
        append_function_text(
            native_context,
            export_text,
            method_subject,
            Some(class_description),
            &sub_indent,
        )?;
    }
    export_text.push_str(&format!("{indent_text}  }}\n"));
    export_text.push_str(&format!("{indent_text}}}\n"));
    Ok(())
}

fn is_same_name(first_name: &PhpString, second_name: &PhpString) -> bool {
    first_name
        .get_byte_slice()
        .eq_ignore_ascii_case(second_name.get_byte_slice())
}

/// php-src's `_class_const_string()`.
fn append_class_constant_text(
    native_context: &mut dyn NativeContext,
    export_text: &mut String,
    constant_description: &ConstantDescription,
    indent_text: &str,
) -> Result<(), NativeError> {
    let constant_value = native_context.get_engine_inspector().read_constant_value(
        constant_description.declaring_class_name.get_byte_slice(),
        constant_description.constant_name.get_byte_slice(),
    )?;
    let type_text = match (&constant_description.constant_type, &constant_value) {
        (Some(type_description), _) => type_description.type_text.clone(),
        // An enum case held by a constant shows its class.
        (None, PhpValue::Object(value_object)) => value_object.get_display_class_name(),
        (None, _) => describe_value_type(&constant_value).to_string(),
    };
    export_text.push_str(&format!(
        "{indent_text}Constant [ {}{} {type_text} {} ] {{ ",
        // php-src doesn't flag an enum case final.
        if constant_description.is_final && !constant_description.is_enum_case {
            "final "
        } else {
            ""
        },
        describe_access_word(constant_description.constant_access),
        constant_description.constant_name.convert_to_lossy_text()
    ));
    append_plain_value(export_text, &constant_value, native_context);
    export_text.push_str(" }\n");
    Ok(())
}

/// A declared property's default as `getDefaultProperties()` has it
/// (`None` when it has none).
fn read_property_default(
    native_context: &mut dyn NativeContext,
    reflected_class: &PhpString,
    property_description: &PropertyDescription,
) -> Result<Option<PhpValue>, NativeError> {
    if !property_description.has_default_value {
        return Ok(None);
    }
    let default_table = native_context
        .get_engine_inspector()
        .read_default_properties(reflected_class.get_byte_slice())?;
    Ok(Some(
        default_table
            .get_value(&ArrayKey::String(
                property_description.property_name.clone(),
            ))
            .cloned()
            .unwrap_or(PhpValue::Null),
    ))
}

/// php-src's `_property_string()` for a declared property.
fn append_property_text(
    export_text: &mut String,
    property_description: &PropertyDescription,
    default_value: Option<&PhpValue>,
    indent_text: &str,
    native_context: &dyn NativeContext,
) {
    if let Some(doc_comment) = &property_description.doc_comment {
        export_text.push_str(indent_text);
        export_text.push_str(&doc_comment.convert_to_lossy_text());
        export_text.push('\n');
    }
    export_text.push_str(&format!("{indent_text}Property [ "));
    if property_description.is_abstract {
        export_text.push_str("abstract ");
    }
    if property_description.is_final {
        export_text.push_str("final ");
    }
    export_text.push_str(describe_access_word(property_description.property_access));
    export_text.push(' ');
    match property_description.set_access {
        Some(MemberAccess::PrivateAccess) => export_text.push_str("private(set) "),
        Some(MemberAccess::ProtectedAccess) => export_text.push_str("protected(set) "),
        _ => {}
    }
    if property_description.is_static {
        export_text.push_str("static ");
    }
    if property_description.is_readonly {
        export_text.push_str("readonly ");
    }
    if property_description.is_virtual {
        export_text.push_str("virtual ");
    }
    if let Some(property_type) = &property_description.property_type {
        export_text.push_str(&property_type.type_text);
        export_text.push(' ');
    }
    export_text.push('$');
    export_text.push_str(&property_description.property_name.convert_to_lossy_text());
    if let Some(default_value) = default_value
        && !matches!(default_value, PhpValue::Uninitialized)
    {
        export_text.push_str(" = ");
        append_default_value(export_text, default_value, native_context);
    }
    if property_description.has_get_hook || property_description.has_set_hook {
        export_text.push_str(" {");
        if property_description.has_get_hook {
            export_text.push_str(" get;");
        }
        if property_description.has_set_hook {
            export_text.push_str(" set;");
        }
        export_text.push_str(" }");
    }
    export_text.push_str(" ]\n");
}

fn append_dynamic_property_text(
    export_text: &mut String,
    property_name: &PhpString,
    indent_text: &str,
) {
    export_text.push_str(&format!(
        "{indent_text}Property [ <dynamic> public ${} ]\n",
        property_name.convert_to_lossy_text()
    ));
}

/// php-src's `_function_string()`.
fn append_function_text(
    native_context: &mut dyn NativeContext,
    export_text: &mut String,
    function_subject: &FunctionSubject,
    scope_class: Option<&ClassDescription>,
    indent_text: &str,
) -> Result<(), NativeError> {
    let function_description: &FunctionDescription = &function_subject.function_description;
    if let Some(doc_comment) = &function_description.source_location.doc_comment {
        export_text.push_str(indent_text);
        export_text.push_str(&doc_comment.convert_to_lossy_text());
        export_text.push('\n');
    }
    let is_real_closure = function_description.is_closure
        && function_description
            .function_name
            .get_byte_slice()
            .starts_with(b"{closure");
    let is_method = function_description.declaring_class_name.is_some();
    export_text.push_str(indent_text);
    export_text.push_str(if is_real_closure {
        "Closure [ "
    } else if is_method {
        "Method [ "
    } else {
        "Function [ "
    });
    export_text.push_str(if function_description.is_internal {
        "<internal"
    } else {
        "<user"
    });
    if function_description.is_deprecated {
        export_text.push_str(", deprecated");
    }
    if function_description.is_internal
        && let Some(extension_name) = &function_description.extension_name
    {
        export_text.push(':');
        export_text.push_str(extension_name);
    }
    if let (Some(scope_class), Some(declaring_name)) =
        (scope_class, &function_description.declaring_class_name)
    {
        if !is_same_name(declaring_name, &scope_class.class_name) {
            export_text.push_str(&format!(
                ", inherits {}",
                declaring_name.convert_to_lossy_text()
            ));
        } else if let Some(parent_name) = &scope_class.parent_name
            && let Some(parent_method) = native_context.get_engine_inspector().describe_function(
                &FunctionTarget::ClassMethod {
                    class_name: parent_name.clone(),
                    method_name: function_description.function_name.clone(),
                },
            )
            && parent_method.method_access != MemberAccess::PrivateAccess
            && let Some(overwritten_name) = &parent_method.declaring_class_name
        {
            export_text.push_str(&format!(
                ", overwrites {}",
                overwritten_name.convert_to_lossy_text()
            ));
        }
    }
    if let Some(prototype_class) = &function_description.prototype_class_name {
        export_text.push_str(&format!(
            ", prototype {}",
            prototype_class.convert_to_lossy_text()
        ));
    }
    if is_method
        && function_description
            .function_name
            .get_byte_slice()
            .eq_ignore_ascii_case(b"__construct")
    {
        export_text.push_str(", ctor");
    }
    export_text.push_str("> ");
    if function_description.is_abstract {
        export_text.push_str("abstract ");
    }
    if function_description.is_final {
        export_text.push_str("final ");
    }
    if function_description.is_static {
        export_text.push_str("static ");
    }
    if is_method {
        export_text.push_str(describe_access_word(function_description.method_access));
        export_text.push_str(" method ");
    } else {
        export_text.push_str("function ");
    }
    export_text.push_str(&function_description.function_name.convert_to_lossy_text());
    export_text.push_str(" ] {\n");
    if !function_description.is_internal
        && let Some(file_path) = &function_description.source_location.file_path
    {
        export_text.push_str(&format!(
            "{indent_text}  @@ {file_path} {} - {}\n",
            function_description.source_location.start_line,
            function_description.source_location.end_line
        ));
    }
    let parameter_indent = format!("{indent_text}  ");
    if is_real_closure
        && let FunctionTarget::ClosureObject(closure_object) = &function_subject.function_target
    {
        let mut variable_name_items: Vec<PhpString> = native_context
            .get_engine_inspector()
            .describe_closure(closure_object)
            .map(|closure_description| {
                closure_description
                    .used_variable_items
                    .into_iter()
                    .map(|(variable_name, _)| variable_name)
                    .collect()
            })
            .unwrap_or_default();
        for (variable_key, _) in native_context
            .get_engine_inspector()
            .read_static_variables(&function_subject.function_target)
            .iterate_entry_items()
        {
            if let ArrayKey::String(variable_name) = variable_key
                && !variable_name_items.contains(&variable_name)
            {
                variable_name_items.push(variable_name);
            }
        }
        if !variable_name_items.is_empty() {
            export_text.push_str(&format!(
                "\n{parameter_indent}- Bound Variables [{}] {{\n",
                variable_name_items.len()
            ));
            for (variable_index, variable_name) in variable_name_items.iter().enumerate() {
                export_text.push_str(&format!(
                    "{parameter_indent}    Variable #{variable_index} [ ${} ]\n",
                    variable_name.convert_to_lossy_text()
                ));
            }
            export_text.push_str(&format!("{parameter_indent}}}\n"));
        }
    }
    // A user function without parameters or return type has no
    // parameter list at all (php-src's `arg_info` is null).
    if !function_description.parameter_items.is_empty()
        || function_description.return_type.is_some()
        || function_description.is_internal
    {
        export_text.push_str(&format!(
            "\n{parameter_indent}- Parameters [{}] {{\n",
            function_description.parameter_items.len()
        ));
        for parameter_index in 0..function_description.parameter_items.len() {
            export_text.push_str(&format!("{parameter_indent}  "));
            append_parameter_text(
                native_context,
                export_text,
                function_subject,
                parameter_index,
            )?;
            export_text.push('\n');
        }
        export_text.push_str(&format!("{parameter_indent}}}\n"));
    }
    if let Some(return_type) = &function_description.return_type {
        export_text.push_str(&format!(
            "  {indent_text}- Return [ {} ]\n",
            return_type.type_text
        ));
    }
    if let Some(return_type) = &function_description.tentative_return_type {
        export_text.push_str(&format!(
            "  {indent_text}- Tentative return [ {} ]\n",
            return_type.type_text
        ));
    }
    export_text.push_str(&format!("{indent_text}}}\n"));
    Ok(())
}

/// php-src's `_parameter_string()`.
fn append_parameter_text(
    native_context: &mut dyn NativeContext,
    export_text: &mut String,
    function_subject: &FunctionSubject,
    parameter_index: usize,
) -> Result<(), NativeError> {
    let function_description = &function_subject.function_description;
    let Some(parameter_description) = function_description.parameter_items.get(parameter_index)
    else {
        return Ok(());
    };
    // php-src's `required_num_args`: every parameter before the last
    // required one is required.
    let required_count = function_description
        .parameter_items
        .iter()
        .rposition(|parameter| !parameter.is_optional && !parameter.is_variadic)
        .map_or(0, |last_index| last_index + 1);
    let is_required = parameter_index < required_count;
    export_text.push_str(&format!(
        "Parameter #{parameter_index} [ {} ",
        if is_required {
            "<required>"
        } else {
            "<optional>"
        }
    ));
    if let Some(parameter_type) = &parameter_description.parameter_type {
        export_text.push_str(&parameter_type.type_text);
        export_text.push(' ');
    }
    if parameter_description.is_by_reference {
        export_text.push('&');
    }
    if parameter_description.is_variadic {
        export_text.push_str("...");
    }
    export_text.push('$');
    export_text.push_str(&parameter_description.parameter_name.convert_to_lossy_text());
    if !is_required && !parameter_description.is_variadic {
        if function_description.is_internal {
            export_text.push_str(" = ");
            if parameter_description.has_default_value {
                append_internal_default(
                    native_context,
                    export_text,
                    function_subject,
                    parameter_index,
                )?;
            } else {
                export_text.push_str("<default>");
            }
        } else if parameter_description.has_default_value {
            export_text.push_str(" = ");
            match (
                &parameter_description.default_export_text,
                &parameter_description.default_constant_name,
            ) {
                (Some(default_export_text), _) => {
                    export_text.push_str(&default_export_text.convert_to_lossy_text())
                }
                (None, Some(constant_name)) => {
                    export_text.push_str(&constant_name.convert_to_lossy_text())
                }
                (None, None) => {
                    let default_value = native_context
                        .get_engine_inspector()
                        .evaluate_parameter_default(
                            &function_subject.function_target,
                            parameter_index,
                        )?;
                    append_default_value(export_text, &default_value, native_context);
                }
            }
        }
    }
    export_text.push_str(" ]");
    Ok(())
}

/// A built-in function's default as its stub writes it (php-src's
/// `default_value` text: `null`, `""`, `[]`, a constant's name).
fn append_internal_default(
    native_context: &mut dyn NativeContext,
    export_text: &mut String,
    function_subject: &FunctionSubject,
    parameter_index: usize,
) -> Result<(), NativeError> {
    if let Some(constant_name) = &function_subject.function_description.parameter_items
        [parameter_index]
        .default_constant_name
    {
        export_text.push_str(&constant_name.convert_to_lossy_text());
        return Ok(());
    }
    let default_value = native_context
        .get_engine_inspector()
        .evaluate_parameter_default(&function_subject.function_target, parameter_index)?;
    match default_value {
        PhpValue::Null => export_text.push_str("null"),
        PhpValue::String(string_value) => {
            export_text.push('"');
            export_text.push_str(&string_value.convert_to_lossy_text());
            export_text.push('"');
        }
        PhpValue::Array(array_value) if array_value.get_length() == 0 => export_text.push_str("[]"),
        other_value => append_default_value(export_text, &other_value, native_context),
    }
    Ok(())
}
