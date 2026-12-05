//! PHP's Reflection extension, ported from php-src's
//! `ext/reflection/php_reflection.c` on the engine's descriptions of
//! declared code (`EngineInspector::describe_*`). Each Reflection object
//! carries what it reflects as Rust data ([`ReflectionSubject`]), as
//! php-src's `reflection_object` carries its `ptr`.
//!
//! `class_reflection` has `ReflectionClass` and `ReflectionObject`;
//! `function_reflection` the functions, methods and parameters;
//! `member_reflection` the properties and class constants;
//! `type_reflection` the types.
//!
//! `attribute_reflection` has attributes (`getAttributes()`,
//! `ReflectionAttribute`) and the enum reflectors;
//! `execution_reflection` `ReflectionGenerator`, `ReflectionFiber` and
//! `ReflectionReference`; `extension_reflection` `ReflectionConstant`
//! and `ReflectionExtension`.
//!
//! `lazy_reflection` has lazy objects; `export_reflection` the
//! `__toString()` exports.

mod attribute_reflection;
mod class_reflection;
mod execution_reflection;
mod export_reflection;
mod extension_reflection;
mod function_reflection;
mod lazy_reflection;
mod member_reflection;
mod type_reflection;

use std::cell::RefCell;
use std::rc::Rc;

use nphp_ext_api::{
    AttributeDescription, ClassDescription, ConstantDescription, DiagnosticLevel, ExtensionModule,
    FunctionDescription, FunctionTarget, NativeClass, NativeContext, NativeContextShortcut,
    NativeError, NativeHandler, NativeResult, ObjectHandle, ObjectPayload, PhpArray, PhpReference,
    PhpString, PhpValue, PropertyDescription, TypeDescription,
};

/// The `Reflection` extension.
pub static REFLECTION_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "Reflection",
    extension_version: "8.5.13",
    stub_source: include_str!("reflection.stub.php"),
    function_items: &[],
    method_items: &REFLECTION_METHOD_ITEMS,
    class_items: REFLECTION_CLASS_ITEMS,
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

/// The classes whose objects carry a [`ReflectionPayload`] (subclasses
/// such as `ReflectionMethod` and `ReflectionObject` get their parent's).
const REFLECTION_CLASS_ITEMS: &[NativeClass] = &[
    NativeClass {
        class_name: "ReflectionClass",
        create_payload: Some(create_reflection_payload),
    },
    NativeClass {
        class_name: "ReflectionFunctionAbstract",
        create_payload: Some(create_reflection_payload),
    },
    NativeClass {
        class_name: "ReflectionParameter",
        create_payload: Some(create_reflection_payload),
    },
    NativeClass {
        class_name: "ReflectionType",
        create_payload: Some(create_reflection_payload),
    },
    NativeClass {
        class_name: "ReflectionProperty",
        create_payload: Some(create_reflection_payload),
    },
    NativeClass {
        class_name: "ReflectionClassConstant",
        create_payload: Some(create_reflection_payload),
    },
    NativeClass {
        class_name: "ReflectionAttribute",
        create_payload: Some(create_reflection_payload),
    },
    NativeClass {
        class_name: "ReflectionGenerator",
        create_payload: Some(create_reflection_payload),
    },
    NativeClass {
        class_name: "ReflectionFiber",
        create_payload: Some(create_reflection_payload),
    },
    NativeClass {
        class_name: "ReflectionReference",
        create_payload: Some(create_reflection_payload),
    },
    NativeClass {
        class_name: "ReflectionConstant",
        create_payload: Some(create_reflection_payload),
    },
    NativeClass {
        class_name: "ReflectionExtension",
        create_payload: Some(create_reflection_payload),
    },
    NativeClass {
        class_name: "ReflectionZendExtension",
        create_payload: Some(create_reflection_payload),
    },
];

const METHOD_PART_ITEMS: &[&[(&str, &str, NativeHandler)]] = &[
    &[(
        "Reflection",
        "getModifierNames",
        run_reflection_get_modifier_names,
    )],
    class_reflection::CLASS_METHOD_ITEMS,
    function_reflection::FUNCTION_METHOD_ITEMS,
    member_reflection::MEMBER_METHOD_ITEMS,
    type_reflection::TYPE_METHOD_ITEMS,
    attribute_reflection::ATTRIBUTE_METHOD_ITEMS,
    execution_reflection::EXECUTION_METHOD_ITEMS,
    extension_reflection::EXTENSION_METHOD_ITEMS,
    lazy_reflection::LAZY_METHOD_ITEMS,
    export_reflection::EXPORT_METHOD_ITEMS,
];

const REFLECTION_METHOD_ITEMS: [(&str, &str, NativeHandler); count_part_items(METHOD_PART_ITEMS)] =
    join_part_items(METHOD_PART_ITEMS);

/// How many items the parts hold together.
const fn count_part_items<ItemType>(part_items: &[&[ItemType]]) -> usize {
    let mut item_count = 0;
    let mut part_index = 0;
    while part_index < part_items.len() {
        item_count += part_items[part_index].len();
        part_index += 1;
    }
    item_count
}

/// The parts' items in one array.
const fn join_part_items<const ITEM_COUNT: usize>(
    part_items: &[&[(&'static str, &'static str, NativeHandler)]],
) -> [(&'static str, &'static str, NativeHandler); ITEM_COUNT] {
    let mut joined_items: [(&'static str, &'static str, NativeHandler); ITEM_COUNT] =
        [("", "", run_reflection_get_modifier_names); ITEM_COUNT];
    let mut joined_index = 0;
    let mut part_index = 0;
    while part_index < part_items.len() {
        let mut item_index = 0;
        while item_index < part_items[part_index].len() {
            joined_items[joined_index] = part_items[part_index][item_index];
            joined_index += 1;
            item_index += 1;
        }
        part_index += 1;
    }
    joined_items
}

pub(crate) const REFLECTION_EXCEPTION_CLASS: &str = "ReflectionException";

/// php-src's `ZEND_ACC_*` modifier bits, as Reflection reports them.
pub(crate) const PUBLIC_MODIFIER: i64 = 1;
pub(crate) const PROTECTED_MODIFIER: i64 = 2;
pub(crate) const PRIVATE_MODIFIER: i64 = 4;
pub(crate) const STATIC_MODIFIER: i64 = 16;
pub(crate) const FINAL_MODIFIER: i64 = 32;
pub(crate) const ABSTRACT_MODIFIER: i64 = 64;
pub(crate) const READONLY_MODIFIER: i64 = 128;
pub(crate) const VIRTUAL_MODIFIER: i64 = 512;
pub(crate) const PROTECTED_SET_MODIFIER: i64 = 2048;
pub(crate) const PRIVATE_SET_MODIFIER: i64 = 4096;
pub(crate) const READONLY_CLASS_MODIFIER: i64 = 65536;

/// What a Reflection object reflects (php-src's `reflection_object`'s
/// `ptr` and `obj`).
#[derive(Clone)]
pub(crate) enum ReflectionSubject {
    ClassSubject(ClassSubject),
    FunctionSubject(FunctionSubject),
    ParameterSubject(ParameterSubject),
    DescribedType(TypeDescription),
    PropertySubject(PropertySubject),
    ConstantSubject(ConstantSubject),
    AttributeSubject(Rc<AttributeDescription>),
    GeneratorSubject(ObjectHandle),
    FiberSubject(ObjectHandle),
    ReferenceSubject(PhpReference),
    GlobalConstantSubject(extension_reflection::GlobalConstantSubject),
    ExtensionSubject(Rc<nphp_ext_api::ExtensionDescription>),
}

/// A class, with the object a `ReflectionObject` was made from.
#[derive(Clone)]
pub(crate) struct ClassSubject {
    pub(crate) class_description: Rc<ClassDescription>,
    pub(crate) reflected_object: Option<ObjectHandle>,
}

/// A function, method or closure.
#[derive(Clone)]
pub(crate) struct FunctionSubject {
    pub(crate) function_target: FunctionTarget,
    pub(crate) function_description: Rc<FunctionDescription>,
    /// For a method, the class it was reflected from (php-src's
    /// `intern->ce`), which may inherit it.
    pub(crate) reflected_class: Option<PhpString>,
}

/// One parameter of a function.
#[derive(Clone)]
pub(crate) struct ParameterSubject {
    pub(crate) function_subject: FunctionSubject,
    pub(crate) parameter_index: usize,
}

/// A declared or dynamic property.
#[derive(Clone)]
pub(crate) struct PropertySubject {
    /// The class it was reflected from (php-src's `intern->ce`).
    pub(crate) reflected_class: PhpString,
    pub(crate) property_name: PhpString,
    /// `None` for a dynamic property.
    pub(crate) property_description: Option<Rc<PropertyDescription>>,
}

/// A class constant.
#[derive(Clone)]
pub(crate) struct ConstantSubject {
    pub(crate) constant_description: Rc<ConstantDescription>,
}

/// The Rust data of a Reflection object.
#[derive(Default)]
pub(crate) struct ReflectionPayload {
    subject_cell: RefCell<Option<ReflectionSubject>>,
}

impl ReflectionPayload {
    /// What the object reflects, once its constructor or factory ran.
    pub(crate) fn read_subject(&self) -> Option<ReflectionSubject> {
        self.subject_cell.borrow().clone()
    }
}

impl ObjectPayload for ReflectionPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        let held_object = match self.subject_cell.borrow_mut().take() {
            Some(ReflectionSubject::ClassSubject(class_subject)) => class_subject.reflected_object,
            Some(ReflectionSubject::FunctionSubject(FunctionSubject {
                function_target: FunctionTarget::ClosureObject(closure_object),
                ..
            }))
            | Some(ReflectionSubject::ParameterSubject(ParameterSubject {
                function_subject:
                    FunctionSubject {
                        function_target: FunctionTarget::ClosureObject(closure_object),
                        ..
                    },
                ..
            })) => Some(closure_object),
            Some(
                ReflectionSubject::GeneratorSubject(held_object)
                | ReflectionSubject::FiberSubject(held_object),
            ) => Some(held_object),
            _ => None,
        };
        held_object.map(PhpValue::Object).into_iter().collect()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    /// Reflection objects have no `clone` handler.
    fn is_uncloneable(&self) -> bool {
        true
    }

    fn get_write_error_class(&self) -> &'static str {
        REFLECTION_EXCEPTION_CLASS
    }

    /// php-src's `reflection_write_property()`: `$name` and `$class` can't
    /// be written from PHP code.
    fn describe_property_write_error(
        &self,
        property_name: &PhpString,
        is_unset: bool,
        class_name: &str,
    ) -> Option<String> {
        let property_bytes = property_name.get_byte_slice();
        (!is_unset && (property_bytes == b"name" || property_bytes == b"class")).then(|| {
            format!(
                "Cannot set read-only property {class_name}::${}",
                property_name.convert_to_lossy_text()
            )
        })
    }
}

fn create_reflection_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(ReflectionPayload::default())
}

/// The `ReflectionPayload` of an object.
fn find_reflection_payload(object_handle: &ObjectHandle) -> Option<Rc<dyn ObjectPayload>> {
    object_handle
        .get_native_payload()
        .filter(|native_payload| native_payload.as_any().is::<ReflectionPayload>())
}

/// php-src's `GET_REFLECTION_OBJECT()`: what `$this` reflects; an
/// `Error` for an object made without its constructor.
pub(crate) fn read_this_subject(
    native_context: &dyn NativeContext,
) -> Result<ReflectionSubject, NativeError> {
    native_context
        .get_this_object()
        .as_ref()
        .and_then(find_reflection_payload)
        .and_then(|native_payload| {
            native_payload
                .as_any()
                .downcast_ref::<ReflectionPayload>()
                .and_then(|reflection_payload| reflection_payload.subject_cell.borrow().clone())
        })
        .ok_or_else(|| {
            NativeError::create_throw(
                "Error",
                "Internal error: Failed to retrieve the reflection object",
            )
        })
}

/// Makes an object reflect a subject.
pub(crate) fn store_subject(object_handle: &ObjectHandle, reflection_subject: ReflectionSubject) {
    if let Some(native_payload) = find_reflection_payload(object_handle)
        && let Some(reflection_payload) =
            native_payload.as_any().downcast_ref::<ReflectionPayload>()
    {
        *reflection_payload.subject_cell.borrow_mut() = Some(reflection_subject);
    }
}

/// A new Reflection object of `class_name` reflecting a subject, with its
/// public `name` (and `class`) properties, as php-src's factories make
/// them.
pub(crate) fn make_reflection_object(
    native_context: &mut dyn NativeContext,
    class_name: &str,
    reflection_subject: ReflectionSubject,
    name_value: Option<PhpString>,
    class_value: Option<PhpString>,
) -> Result<ObjectHandle, NativeError> {
    let object_handle = native_context.create_bare_object(class_name)?;
    store_subject(&object_handle, reflection_subject);
    if let Some(name_value) = name_value {
        object_handle.write_property(PhpString::from("name"), PhpValue::String(name_value));
    }
    if let Some(class_value) = class_value {
        object_handle.write_property(PhpString::from("class"), PhpValue::String(class_value));
    }
    Ok(object_handle)
}

/// A `ReflectionException` with code 0.
pub(crate) fn create_reflection_error(error_message: impl Into<String>) -> NativeError {
    NativeError::create_throw(REFLECTION_EXCEPTION_CLASS, error_message)
}

/// A `ReflectionException` with another code (php-src throws some with
/// -1).
pub(crate) fn create_coded_reflection_error(
    native_context: &mut dyn NativeContext,
    error_message: String,
    error_code: i64,
) -> NativeError {
    match native_context.create_object(
        REFLECTION_EXCEPTION_CLASS,
        vec![
            PhpValue::String(PhpString::from(error_message.as_str())),
            PhpValue::Int(error_code),
        ],
    ) {
        Ok(exception_object) => NativeError::ThrowObject(exception_object),
        Err(native_error) => native_error,
    }
}

/// A deprecation as php-src's `zend_error(E_DEPRECATED, ...)` raises it,
/// without the function's name in front.
pub(crate) fn report_plain_deprecation(native_context: &mut dyn NativeContext, message_text: &str) {
    native_context.report_diagnostic(DiagnosticLevel::Deprecated, message_text.to_string());
}

/// A class's name as messages show it (an anonymous class's up to its NUL
/// byte).
pub(crate) fn make_display_name(class_name: &PhpString) -> String {
    let name_bytes = class_name.get_byte_slice();
    let display_end = name_bytes
        .iter()
        .position(|name_byte| *name_byte == 0)
        .unwrap_or(name_bytes.len());
    String::from_utf8_lossy(&name_bytes[..display_end]).into_owned()
}

/// A list of values as a PHP list.
pub(crate) fn make_list_value(value_items: Vec<PhpValue>) -> PhpValue {
    PhpValue::Array(PhpArray::create_list(value_items))
}

/// `Reflection::getModifierNames(int $modifiers): array`
fn run_reflection_get_modifier_names(native_context: &mut dyn NativeContext) -> NativeResult {
    let modifier_bits = native_context.read_int_argument(0);
    let mut name_items: Vec<PhpValue> = Vec::new();
    let mut push_name = |modifier_name: &str| name_items.push(PhpValue::from(modifier_name));
    if modifier_bits & ABSTRACT_MODIFIER != 0 {
        push_name("abstract");
    }
    if modifier_bits & FINAL_MODIFIER != 0 {
        push_name("final");
    }
    if modifier_bits & VIRTUAL_MODIFIER != 0 {
        push_name("virtual");
    }
    match modifier_bits & (PUBLIC_MODIFIER | PROTECTED_MODIFIER | PRIVATE_MODIFIER) {
        PUBLIC_MODIFIER => push_name("public"),
        PRIVATE_MODIFIER => push_name("private"),
        PROTECTED_MODIFIER => push_name("protected"),
        _ => {}
    }
    match modifier_bits & (PROTECTED_SET_MODIFIER | PRIVATE_SET_MODIFIER) {
        PROTECTED_SET_MODIFIER => push_name("protected(set)"),
        PRIVATE_SET_MODIFIER => push_name("private(set)"),
        _ => {}
    }
    if modifier_bits & STATIC_MODIFIER != 0 {
        push_name("static");
    }
    if modifier_bits & (READONLY_MODIFIER | READONLY_CLASS_MODIFIER) != 0 {
        push_name("readonly");
    }
    Ok(make_list_value(name_items))
}
