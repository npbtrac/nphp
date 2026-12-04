//! What the engine tells an extension about declared code: classes,
//! functions, methods, parameters, properties, constants and types, as
//! plain data (php-src's reflection reads them from `zend_class_entry`
//! and `zend_function`). Reflection is built on these.

use std::any::Any;
use std::rc::Rc;

use nphp_runtime::{ObjectHandle, PhpString};

/// What kind of class a declaration is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassKind {
    PlainClass,
    InterfaceKind,
    TraitKind,
    EnumKind,
}

/// A member's visibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberAccess {
    PublicAccess,
    ProtectedAccess,
    PrivateAccess,
}

/// Where a declaration's source is: the file and lines of user code;
/// none for a built-in one.
#[derive(Debug, Clone, Default)]
pub struct SourceLocation {
    pub file_path: Option<String>,
    pub start_line: u32,
    pub end_line: u32,
    /// The `/** ... */` comment before it.
    pub doc_comment: Option<PhpString>,
}

/// A declared class, interface, trait or enum.
#[derive(Debug, Clone)]
pub struct ClassDescription {
    /// The name as declared, with its namespace (an anonymous class's
    /// full name, with the NUL byte and where it was declared).
    pub class_name: PhpString,
    pub class_kind: ClassKind,
    /// Declared `abstract` (an interface counts too, as in php-src).
    pub is_explicit_abstract: bool,
    /// Has an abstract method (php-src's `ZEND_ACC_IMPLICIT_ABSTRACT_CLASS`).
    pub has_abstract_method: bool,
    pub is_final: bool,
    pub is_readonly: bool,
    pub is_anonymous: bool,
    /// Built in (the engine's or an extension's), not PHP code.
    pub is_internal: bool,
    /// The extension that declares it, for a built-in class.
    pub extension_name: Option<String>,
    pub parent_name: Option<PhpString>,
    /// Every interface it implements, in PHP's order.
    pub interface_name_items: Vec<PhpString>,
    /// The traits the class itself uses, in `use` order.
    pub trait_name_items: Vec<PhpString>,
    pub source_location: SourceLocation,
    /// The constructor's declared name, when it has one.
    pub constructor_name: Option<PhpString>,
    /// Its methods (inherited ones included) by declared name, in the
    /// order php-src's function table has them: the class's own, then
    /// the inherited ones.
    pub method_name_items: Vec<PhpString>,
    /// Its properties (static ones too; inherited ones except a parent's
    /// private ones), in php-src's order.
    pub property_name_items: Vec<PhpString>,
    /// Its constants (inherited ones included), in php-src's order.
    pub constant_name_items: Vec<PhpString>,
    /// Objects of it can be cloned (no private or protected `__clone()`,
    /// not an uncloneable built-in class).
    pub is_cloneable: bool,
    pub attribute_items: Vec<AttributeDescription>,
    /// For a backed enum, its backing type (`int` or `string`).
    pub enum_backing_type: Option<&'static str>,
    /// For an enum, its cases in declaration order.
    pub enum_case_items: Vec<PhpString>,
    /// `use T { m as alias; }`: each alias with `Trait::method`.
    pub trait_alias_items: Vec<(PhpString, PhpString)>,
}

/// A function, method or closure to describe, call or evaluate.
#[derive(Debug, Clone)]
pub enum FunctionTarget {
    /// A function by name.
    NamedFunction(PhpString),
    /// A method of a class, by the class's and the method's names.
    ClassMethod {
        class_name: PhpString,
        method_name: PhpString,
    },
    /// A `Closure` object.
    ClosureObject(ObjectHandle),
    /// A property hook (`$name::get` or `$name::set`) of a class's
    /// property.
    PropertyHook {
        class_name: PhpString,
        property_name: PhpString,
        is_set_hook: bool,
    },
}

/// A function, method or closure.
#[derive(Debug, Clone)]
pub struct FunctionDescription {
    /// The name as declared (`{closure:/path/file.php:3}` for a closure).
    pub function_name: PhpString,
    /// For a method, the class that declares it.
    pub declaring_class_name: Option<PhpString>,
    pub method_access: MemberAccess,
    pub is_static: bool,
    pub is_abstract: bool,
    pub is_final: bool,
    pub is_internal: bool,
    pub is_closure: bool,
    pub is_generator: bool,
    /// `function &f()`.
    pub returns_reference: bool,
    pub is_deprecated: bool,
    /// The extension that declares it, for a built-in function.
    pub extension_name: Option<String>,
    pub source_location: SourceLocation,
    pub parameter_items: Vec<ParameterDescription>,
    pub return_type: Option<TypeDescription>,
    /// A built-in method's tentative return type (PHP 8.1+), which
    /// `return_type` then leaves out.
    pub tentative_return_type: Option<TypeDescription>,
    /// For a method, the class of the method it overrides or implements
    /// (php-src's prototype), if any.
    pub prototype_class_name: Option<PhpString>,
    pub attribute_items: Vec<AttributeDescription>,
}

/// One parameter of a function.
#[derive(Debug, Clone)]
pub struct ParameterDescription {
    pub parameter_name: PhpString,
    pub parameter_type: Option<TypeDescription>,
    pub is_by_reference: bool,
    /// Passed by reference when it can be (`array_multisort()`).
    pub is_prefer_reference: bool,
    pub is_variadic: bool,
    pub is_optional: bool,
    /// Has a default value that can be computed (user code; built-in
    /// functions with one in their stub).
    pub has_default_value: bool,
    /// The constant its default names (`PHP_EOL`, `self::LIMIT`).
    pub default_constant_name: Option<PhpString>,
    /// A default kept as a constant expression, as php-src writes it back
    /// (`new \Foo(1)`, `[1, 'a' => PHP_EOL]`).
    pub default_export_text: Option<PhpString>,
    pub is_promoted: bool,
    pub attribute_items: Vec<AttributeDescription>,
}

/// A declared type, as php-src's reflection splits it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeDescription {
    /// The type as PHP writes it (`?int`, `A|B|null`, `(A&B)|null`), with
    /// `self` and `parent` as written.
    pub type_text: String,
    pub allows_null: bool,
    /// Its parts in php-src's order, `null` included as a built-in part
    /// when the type has it (`?int` is `int` and `null`).
    pub part_items: Vec<TypePart>,
}

/// One part of a type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypePart {
    /// `int`, `string`, `null`, `mixed`, `static`, ...
    BuiltinPart(&'static str),
    /// A class name (or `self`, `parent`).
    ClassPart(PhpString),
    /// `A&B`.
    IntersectionPart(Vec<PhpString>),
}

/// A declared property.
#[derive(Debug, Clone)]
pub struct PropertyDescription {
    pub property_name: PhpString,
    pub declaring_class_name: PhpString,
    pub property_access: MemberAccess,
    /// Who may write it, when narrower than its visibility
    /// (`public private(set)`).
    pub set_access: Option<MemberAccess>,
    pub is_static: bool,
    pub is_readonly: bool,
    pub is_abstract: bool,
    pub is_final: bool,
    pub is_virtual: bool,
    pub is_promoted: bool,
    pub property_type: Option<TypeDescription>,
    /// php-src's `ReflectionProperty::hasDefaultValue()`: an untyped
    /// property always has one (null), a typed one only when declared
    /// with one; a promoted or virtual one never.
    pub has_default_value: bool,
    pub has_get_hook: bool,
    pub has_set_hook: bool,
    /// php-src's `ReflectionProperty::getSettableType()`: `never` for a
    /// virtual property without a `set` hook, the `set` hook's parameter
    /// type when it has one, else the property's type.
    pub settable_type: Option<TypeDescription>,
    pub doc_comment: Option<PhpString>,
    pub attribute_items: Vec<AttributeDescription>,
}

/// A class constant or enum case.
#[derive(Debug, Clone)]
pub struct ConstantDescription {
    pub constant_name: PhpString,
    pub declaring_class_name: PhpString,
    pub constant_access: MemberAccess,
    pub is_final: bool,
    pub is_enum_case: bool,
    pub is_deprecated: bool,
    pub constant_type: Option<TypeDescription>,
    pub attribute_items: Vec<AttributeDescription>,
}

/// What a `Closure` is bound to.
#[derive(Debug, Clone)]
pub struct ClosureDescription {
    pub bound_this: Option<ObjectHandle>,
    /// The class scope it runs in.
    pub scope_class_name: Option<PhpString>,
    /// The class `static::` names.
    pub called_class_name: Option<PhpString>,
    /// The variables it captured with `use`, by name.
    pub used_variable_items: Vec<(PhpString, nphp_runtime::PhpValue)>,
}

/// An attribute on a declaration: `#[Route('/home', name: 'home')]`.
#[derive(Debug, Clone)]
pub struct AttributeDescription {
    /// The class name, resolved as a class name is (`Route`, `App\Route`).
    pub attribute_name: PhpString,
    /// Each argument's name; `None` for a positional one.
    pub argument_name_items: Vec<Option<PhpString>>,
    /// The `Attribute::TARGET_*` flag of the declaration it is on.
    pub attribute_target: i64,
    /// Another attribute of the same name is on the same declaration.
    pub is_repeated: bool,
    pub line_number: u32,
    /// What computes the arguments
    /// (`EngineInspector::evaluate_attribute_arguments()`).
    pub argument_source: AttributeSource,
}

/// The engine's handle on an attribute's arguments; only the engine reads
/// it.
#[derive(Clone)]
pub struct AttributeSource(pub Rc<dyn Any>);

impl std::fmt::Debug for AttributeSource {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("AttributeSource")
    }
}

/// A `Generator`, as `ReflectionGenerator` reads it.
#[derive(Debug, Clone)]
pub struct GeneratorDescription {
    /// It returned or threw: only its function is known.
    pub is_closed: bool,
    pub executing_file: String,
    pub executing_line: u32,
    /// The function it runs.
    pub function_description: FunctionDescription,
    /// What reflection calls it by.
    pub function_target: FunctionTarget,
    /// Its `$this`.
    pub this_object: Option<ObjectHandle>,
    /// The generator running now through `yield from` (itself when it
    /// delegates to none).
    pub executing_generator: ObjectHandle,
}

/// Where a `Fiber` is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FiberStatus {
    NotStarted,
    RunningNow,
    SuspendedNow,
    FiberTerminated,
}

/// A `Fiber`, as `ReflectionFiber` reads it.
#[derive(Debug, Clone)]
pub struct FiberDescription {
    pub fiber_status: FiberStatus,
    /// The user code it runs now (while suspended, where it suspended).
    pub executing_file: Option<String>,
    pub executing_line: Option<u32>,
    pub callable_value: nphp_runtime::PhpValue,
}

/// A global constant, as `ReflectionConstant` reads it.
#[derive(Debug, Clone)]
pub struct GlobalConstantDescription {
    /// The name as declared.
    pub constant_name: PhpString,
    pub constant_value: nphp_runtime::PhpValue,
    pub is_deprecated: bool,
    /// The file that declared it (`const` or `define()` in user code).
    pub file_path: Option<String>,
    /// The extension that declares it (Core for the engine's).
    pub extension_name: Option<String>,
    pub attribute_items: Vec<AttributeDescription>,
}

/// A loaded extension, as `ReflectionExtension` reads it.
#[derive(Debug, Clone)]
pub struct ExtensionDescription {
    pub extension_name: String,
    pub extension_version: String,
    /// Its functions, by declared name.
    pub function_name_items: Vec<PhpString>,
    /// Its classes, by declared name.
    pub class_name_items: Vec<PhpString>,
    /// Its constants with their values.
    pub constant_items: Vec<(PhpString, nphp_runtime::PhpValue)>,
    /// Its INI settings with their current values.
    pub ini_items: Vec<(String, PhpString)>,
}
