//! `ReflectionConstant` (global constants), `ReflectionExtension`,
//! `ReflectionZendExtension` and the `getExtension()` methods.

use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, ExtensionDescription, FunctionTarget, GlobalConstantDescription, NativeContext,
    NativeContextShortcut, NativeError, NativeHandler, NativeResult, PhpArray, PhpString, PhpValue,
};

use crate::attribute_reflection::collect_attribute_objects;
use crate::class_reflection::create_class_object;
use crate::function_reflection::make_function_object;
use crate::{
    FunctionSubject, ReflectionSubject, create_reflection_error, make_list_value,
    make_reflection_object, read_this_subject, store_subject,
};

pub(crate) const EXTENSION_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("ReflectionConstant", "__construct", run_constant_construct),
    ("ReflectionConstant", "getName", run_constant_get_name),
    (
        "ReflectionConstant",
        "getNamespaceName",
        run_constant_get_namespace_name,
    ),
    (
        "ReflectionConstant",
        "getShortName",
        run_constant_get_short_name,
    ),
    ("ReflectionConstant", "getValue", run_constant_get_value),
    (
        "ReflectionConstant",
        "isDeprecated",
        run_constant_is_deprecated,
    ),
    (
        "ReflectionConstant",
        "getFileName",
        run_constant_get_file_name,
    ),
    (
        "ReflectionConstant",
        "getExtension",
        run_constant_get_extension,
    ),
    (
        "ReflectionConstant",
        "getExtensionName",
        run_constant_get_extension_name,
    ),
    (
        "ReflectionConstant",
        "getAttributes",
        run_constant_get_attributes,
    ),
    (
        "ReflectionExtension",
        "__construct",
        run_extension_construct,
    ),
    ("ReflectionExtension", "getName", run_extension_get_name),
    ("ReflectionExtension", "info", run_extension_info),
    (
        "ReflectionExtension",
        "getVersion",
        run_extension_get_version,
    ),
    (
        "ReflectionExtension",
        "getFunctions",
        run_extension_get_functions,
    ),
    (
        "ReflectionExtension",
        "getConstants",
        run_extension_get_constants,
    ),
    (
        "ReflectionExtension",
        "getINIEntries",
        run_extension_get_ini_entries,
    ),
    (
        "ReflectionExtension",
        "getClasses",
        run_extension_get_classes,
    ),
    (
        "ReflectionExtension",
        "getClassNames",
        run_extension_get_class_names,
    ),
    (
        "ReflectionExtension",
        "getDependencies",
        run_extension_get_dependencies,
    ),
    (
        "ReflectionExtension",
        "isPersistent",
        run_extension_is_persistent,
    ),
    (
        "ReflectionExtension",
        "isTemporary",
        run_extension_is_temporary,
    ),
    (
        "ReflectionZendExtension",
        "__construct",
        run_zend_extension_construct,
    ),
    (
        "ReflectionFunctionAbstract",
        "getExtension",
        run_function_get_extension,
    ),
    ("ReflectionClass", "getExtension", run_class_get_extension),
];

/// A global constant: the name as given to the constructor (which
/// `$name` shows), and the constant.
#[derive(Clone)]
pub(crate) struct GlobalConstantSubject {
    given_name: PhpString,
    constant_description: Rc<GlobalConstantDescription>,
}

impl GlobalConstantSubject {
    pub(crate) fn read_description(&self) -> Rc<GlobalConstantDescription> {
        self.constant_description.clone()
    }
}

fn make_retrieve_error() -> NativeError {
    NativeError::create_throw(
        "Error",
        "Internal error: Failed to retrieve the reflection object",
    )
}

/// `$this`, filled by a constructor: its subject and `$name`.
fn fill_this_object(
    native_context: &dyn NativeContext,
    reflection_subject: ReflectionSubject,
    name_value: PhpString,
) -> NativeResult {
    let this_object = native_context
        .get_this_object()
        .ok_or_else(make_retrieve_error)?;
    this_object.write_property(PhpString::from("name"), PhpValue::String(name_value));
    store_subject(&this_object, reflection_subject);
    Ok(PhpValue::Null)
}

/// A `ReflectionExtension` for a loaded extension (null when there is
/// none).
fn make_extension_object(
    native_context: &mut dyn NativeContext,
    extension_name: &str,
) -> NativeResult {
    let Some(extension_description) = native_context
        .get_engine_inspector()
        .describe_extension(extension_name)
    else {
        return Ok(PhpValue::Null);
    };
    let name_value = PhpString::from(extension_description.extension_name.as_str());
    let extension_object = make_reflection_object(
        native_context,
        "ReflectionExtension",
        ReflectionSubject::ExtensionSubject(Rc::new(extension_description)),
        Some(name_value),
        None,
    )?;
    Ok(PhpValue::Object(extension_object))
}

// --- ReflectionConstant

/// `ReflectionConstant::__construct(string $name)`
fn run_constant_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let given_name = native_context.read_string_argument(0);
    let Some(constant_description) = native_context
        .get_engine_inspector()
        .describe_global_constant(given_name.get_byte_slice())
    else {
        return Err(create_reflection_error(format!(
            "Constant \"{}\" does not exist",
            given_name.convert_to_lossy_text()
        )));
    };
    fill_this_object(
        native_context,
        ReflectionSubject::GlobalConstantSubject(GlobalConstantSubject {
            given_name: given_name.clone(),
            constant_description: Rc::new(constant_description),
        }),
        given_name,
    )
}

fn read_global_constant_subject(
    native_context: &dyn NativeContext,
) -> Result<GlobalConstantSubject, NativeError> {
    match read_this_subject(native_context)? {
        ReflectionSubject::GlobalConstantSubject(constant_subject) => Ok(constant_subject),
        _ => Err(make_retrieve_error()),
    }
}

/// The name without its leading backslash, split at its last backslash.
fn split_constant_name(given_name: &PhpString) -> (PhpString, PhpString) {
    let name_bytes = given_name.get_byte_slice();
    let name_bytes = name_bytes.strip_prefix(b"\\").unwrap_or(name_bytes);
    match name_bytes.iter().rposition(|name_byte| *name_byte == b'\\') {
        Some(split_index) => (
            PhpString::from(&name_bytes[..split_index]),
            PhpString::from(&name_bytes[split_index + 1..]),
        ),
        None => (PhpString::create_empty(), PhpString::from(name_bytes)),
    }
}

/// `getName(): string`: the name as declared.
fn run_constant_get_name(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::String(
        read_global_constant_subject(native_context)?
            .constant_description
            .constant_name
            .clone(),
    ))
}

fn run_constant_get_namespace_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let constant_subject = read_global_constant_subject(native_context)?;
    Ok(PhpValue::String(
        split_constant_name(&constant_subject.given_name).0,
    ))
}

fn run_constant_get_short_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let constant_subject = read_global_constant_subject(native_context)?;
    Ok(PhpValue::String(
        split_constant_name(&constant_subject.given_name).1,
    ))
}

fn run_constant_get_value(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(read_global_constant_subject(native_context)?
        .constant_description
        .constant_value
        .clone())
}

fn run_constant_is_deprecated(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        read_global_constant_subject(native_context)?
            .constant_description
            .is_deprecated,
    ))
}

/// `getFileName(): string|false`: false for PHP's and extensions' own.
fn run_constant_get_file_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let constant_subject = read_global_constant_subject(native_context)?;
    Ok(match &constant_subject.constant_description.file_path {
        Some(file_path) => PhpValue::from(file_path.as_str()),
        None => PhpValue::Bool(false),
    })
}

fn run_constant_get_extension(native_context: &mut dyn NativeContext) -> NativeResult {
    let constant_subject = read_global_constant_subject(native_context)?;
    match &constant_subject.constant_description.extension_name {
        Some(extension_name) => make_extension_object(native_context, extension_name),
        None => Ok(PhpValue::Null),
    }
}

fn run_constant_get_extension_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let constant_subject = read_global_constant_subject(native_context)?;
    Ok(
        match &constant_subject.constant_description.extension_name {
            Some(extension_name) => PhpValue::from(extension_name.as_str()),
            None => PhpValue::Bool(false),
        },
    )
}

/// `getAttributes(?string $name = null, int $flags = 0): array`
fn run_constant_get_attributes(native_context: &mut dyn NativeContext) -> NativeResult {
    let constant_subject = read_global_constant_subject(native_context)?;
    collect_attribute_objects(
        native_context,
        &constant_subject.constant_description.attribute_items,
    )
}

// --- ReflectionExtension

/// `ReflectionExtension::__construct(string $name)`
fn run_extension_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let extension_name = native_context.read_string_argument(0);
    let Some(extension_description) = native_context
        .get_engine_inspector()
        .describe_extension(&extension_name.convert_to_lossy_text())
    else {
        return Err(create_reflection_error(format!(
            "Extension \"{}\" does not exist",
            extension_name.convert_to_lossy_text()
        )));
    };
    let name_value = PhpString::from(extension_description.extension_name.as_str());
    fill_this_object(
        native_context,
        ReflectionSubject::ExtensionSubject(Rc::new(extension_description)),
        name_value,
    )
}

fn read_extension_subject(
    native_context: &dyn NativeContext,
) -> Result<Rc<ExtensionDescription>, NativeError> {
    match read_this_subject(native_context)? {
        ReflectionSubject::ExtensionSubject(extension_description) => Ok(extension_description),
        _ => Err(make_retrieve_error()),
    }
}

/// `ReflectionExtension::info()`: the module's `phpinfo()` section
/// (php-src's `php_info_print_module()`), after an empty line.
fn run_extension_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let extension_name = read_extension_subject(native_context)?
        .extension_name
        .clone();
    let mut info_text = String::from("\n");
    nphp_ext_api::module_info::write_module_info(native_context, &extension_name, &mut info_text);
    // `phpinfo()` separates the sections by an empty line; one alone ends
    // without it.
    if info_text.ends_with("\n\n") {
        info_text.pop();
    }
    native_context.write_output(info_text.as_bytes());
    Ok(PhpValue::Null)
}

fn run_extension_get_name(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::from(
        read_extension_subject(native_context)?
            .extension_name
            .as_str(),
    ))
}

fn run_extension_get_version(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::from(
        read_extension_subject(native_context)?
            .extension_version
            .as_str(),
    ))
}

/// `getFunctions(): array`: name => `ReflectionFunction`.
fn run_extension_get_functions(native_context: &mut dyn NativeContext) -> NativeResult {
    let extension_description = read_extension_subject(native_context)?;
    let mut function_array = PhpArray::create_empty();
    for function_name in &extension_description.function_name_items {
        let function_target = FunctionTarget::NamedFunction(function_name.clone());
        let Some(function_description) = native_context
            .get_engine_inspector()
            .describe_function(&function_target)
        else {
            continue;
        };
        let function_object = make_function_object(
            native_context,
            FunctionSubject {
                function_target,
                function_description: Rc::new(function_description),
                reflected_class: None,
            },
        )?;
        function_array.set_value(ArrayKey::String(function_name.clone()), function_object);
    }
    Ok(PhpValue::Array(function_array))
}

/// `getConstants(): array`: name => value.
fn run_extension_get_constants(native_context: &mut dyn NativeContext) -> NativeResult {
    let extension_description = read_extension_subject(native_context)?;
    let mut constant_array = PhpArray::create_empty();
    for (constant_name, constant_value) in &extension_description.constant_items {
        constant_array.set_value(
            ArrayKey::String(constant_name.clone()),
            constant_value.clone(),
        );
    }
    Ok(PhpValue::Array(constant_array))
}

/// `getINIEntries(): array`: name => current value.
fn run_extension_get_ini_entries(native_context: &mut dyn NativeContext) -> NativeResult {
    let extension_description = read_extension_subject(native_context)?;
    let mut ini_array = PhpArray::create_empty();
    for (setting_name, setting_value) in &extension_description.ini_items {
        ini_array.set_value(
            ArrayKey::String(PhpString::from(setting_name.as_str())),
            PhpValue::String(setting_value.clone()),
        );
    }
    Ok(PhpValue::Array(ini_array))
}

/// `getClasses(): array`: name => `ReflectionClass`.
fn run_extension_get_classes(native_context: &mut dyn NativeContext) -> NativeResult {
    let extension_description = read_extension_subject(native_context)?;
    let mut class_array = PhpArray::create_empty();
    for class_name in &extension_description.class_name_items {
        let class_object = create_class_object(native_context, class_name)?;
        if !matches!(class_object, PhpValue::Null) {
            class_array.set_value(ArrayKey::String(class_name.clone()), class_object);
        }
    }
    Ok(PhpValue::Array(class_array))
}

fn run_extension_get_class_names(native_context: &mut dyn NativeContext) -> NativeResult {
    let extension_description = read_extension_subject(native_context)?;
    Ok(make_list_value(
        extension_description
            .class_name_items
            .iter()
            .cloned()
            .map(PhpValue::String)
            .collect(),
    ))
}

/// `getDependencies(): array`: nphp's extensions declare none.
fn run_extension_get_dependencies(native_context: &mut dyn NativeContext) -> NativeResult {
    read_extension_subject(native_context)?;
    Ok(PhpValue::Array(PhpArray::create_empty()))
}

/// Every extension is loaded at startup.
fn run_extension_is_persistent(native_context: &mut dyn NativeContext) -> NativeResult {
    read_extension_subject(native_context)?;
    Ok(PhpValue::Bool(true))
}

fn run_extension_is_temporary(native_context: &mut dyn NativeContext) -> NativeResult {
    read_extension_subject(native_context)?;
    Ok(PhpValue::Bool(false))
}

/// `ReflectionZendExtension::__construct(string $name)`: nphp has no Zend
/// extensions.
fn run_zend_extension_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let extension_name = native_context.read_string_argument(0);
    Err(create_reflection_error(format!(
        "Zend Extension \"{}\" does not exist",
        extension_name.convert_to_lossy_text()
    )))
}

// --- getExtension()

/// `ReflectionFunctionAbstract::getExtension(): ?ReflectionExtension`
fn run_function_get_extension(native_context: &mut dyn NativeContext) -> NativeResult {
    let ReflectionSubject::FunctionSubject(function_subject) = read_this_subject(native_context)?
    else {
        return Err(make_retrieve_error());
    };
    let function_description = function_subject.function_description;
    match &function_description.extension_name {
        Some(extension_name) if function_description.is_internal => {
            make_extension_object(native_context, extension_name)
        }
        _ => Ok(PhpValue::Null),
    }
}

/// `ReflectionClass::getExtension(): ?ReflectionExtension`
fn run_class_get_extension(native_context: &mut dyn NativeContext) -> NativeResult {
    let ReflectionSubject::ClassSubject(class_subject) = read_this_subject(native_context)? else {
        return Err(make_retrieve_error());
    };
    let class_description = class_subject.class_description;
    match &class_description.extension_name {
        Some(extension_name) if class_description.is_internal => {
            make_extension_object(native_context, extension_name)
        }
        _ => Ok(PhpValue::Null),
    }
}
