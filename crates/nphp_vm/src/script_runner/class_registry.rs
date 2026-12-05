//! Classes at run time.
//!
//! Declaring a class *links* it: everything it inherits from its parent
//! and its interfaces is resolved once (methods, constants, properties),
//! with the checks PHP makes then ("Cannot override final method",
//! "Access level to B::f() must be public", ...). Objects and calls then
//! find members with one lookup.
//!
//! Members refer to the class that declares them by its id (its index in
//! the runner's class list), so a class never holds a reference to
//! itself.
//!
//! A trait's members are copied into each class that uses it: the class
//! is their declaring class (`self`, `__CLASS__`, private access), with
//! its own static properties and static variables.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use nphp_compiler::bytecode::{
    ClassFlavor, CompiledClass, EnumBacking, MemberVisibility, TraitRule, TypeDecl,
};
use nphp_runtime::fast_hash::FastHashMap;
use nphp_runtime::{ArrayKey, PhpArray, PhpReference, PhpString, PhpValue};

use super::{CallTarget, FunctionHandle};
use crate::builtin_registry::BuiltinFunction;

/// A declared class (or interface) with its inherited members resolved.
pub(super) struct RuntimeClass {
    pub(super) class_id: u32,
    /// The name as declared (with its namespace).
    pub(super) class_name: PhpString,
    pub(super) lower_name: Vec<u8>,
    pub(super) class_flavor: ClassFlavor,
    pub(super) is_abstract: bool,
    pub(super) is_final: bool,
    pub(super) allows_dynamic_properties: bool,
    pub(super) parent_class: Option<Rc<RuntimeClass>>,
    /// The lowercase names of this class, its parents and all the
    /// interfaces they implement, for `instanceof`.
    pub(super) ancestor_name_set: HashSet<Vec<u8>>,
    /// The declared names of every interface the class implements, in
    /// PHP's order (`class_implements()`): the parent's, then the class's
    /// own, then the interfaces those extend.
    pub(super) interface_name_items: Vec<PhpString>,
    /// The declared names of the traits the class itself uses, in `use`
    /// order (`class_uses()`).
    pub(super) trait_name_items: Vec<PhpString>,
    /// Methods by lowercase name, inherited ones included.
    pub(super) method_map: FastHashMap<Vec<u8>, Rc<RuntimeMethod>>,
    /// Lowercase method names in declaration order (parents first).
    pub(super) method_order_items: Vec<Vec<u8>>,
    /// Class constants by name (case-sensitive).
    pub(super) constant_map: FastHashMap<Vec<u8>, Rc<RuntimeConstant>>,
    /// Instance properties by name, inherited ones included (a parent's
    /// private property too, which other classes see as undeclared).
    pub(super) property_map: FastHashMap<Vec<u8>, Rc<RuntimeProperty>>,
    /// The instance properties in the order a new object has them.
    pub(super) layout_items: Vec<Rc<RuntimeProperty>>,
    /// Static properties by name; an inherited one is shared with the
    /// parent.
    pub(super) static_property_map: FastHashMap<Vec<u8>, Rc<RuntimeStaticProperty>>,
    /// The default values of a new object's properties, computed the
    /// first time the class is used.
    pub(super) default_table: RefCell<Option<PhpArray>>,
    pub(super) is_initialized: Cell<bool>,
    /// The compiled class this was declared from: the unit's address and
    /// the class index, to recognize a declaration that already ran.
    pub(super) source_key: (usize, u32),
    pub(super) declared_path: Rc<str>,
    pub(super) declared_line: u32,
    pub(super) magic_method_set: MagicMethodSet,
    /// For a backed enum, its backing type.
    pub(super) enum_backing: Option<EnumBacking>,
    /// An enum's case names, in declaration order (`cases()`).
    pub(super) enum_case_items: Vec<Vec<u8>>,
    /// Whether a backed enum's cases were all created and their backing
    /// values checked (php-src's `ZEND_ACC_CONSTANTS_UPDATED` and backed
    /// enum table).
    pub(super) case_table_state: Cell<CaseTableState>,
    /// Some property has hooks (`foreach` over such objects isn't
    /// supported yet).
    pub(super) has_hooked_property: bool,
    /// `readonly class`: no dynamic properties.
    pub(super) is_readonly: bool,
}

/// The magic methods a class has, found once when it is linked.
#[derive(Default)]
pub(super) struct MagicMethodSet {
    pub(super) constructor_method: Option<Rc<RuntimeMethod>>,
    pub(super) destructor_method: Option<Rc<RuntimeMethod>>,
    pub(super) get_method: Option<Rc<RuntimeMethod>>,
    pub(super) set_method: Option<Rc<RuntimeMethod>>,
    pub(super) isset_method: Option<Rc<RuntimeMethod>>,
    pub(super) unset_method: Option<Rc<RuntimeMethod>>,
    pub(super) call_method: Option<Rc<RuntimeMethod>>,
    pub(super) call_static_method: Option<Rc<RuntimeMethod>>,
    pub(super) to_string_method: Option<Rc<RuntimeMethod>>,
    pub(super) clone_method: Option<Rc<RuntimeMethod>>,
}

pub(super) struct RuntimeMethod {
    pub(super) method_name: PhpString,
    pub(super) method_body: MethodBody,
    /// Which class's static variables the method uses: a trait method
    /// copied into a class has its own (php-src copies the method); an
    /// inherited method shares them with its parent.
    pub(super) static_scope_id: u32,
    pub(super) declaring_class_id: u32,
    pub(super) declaring_class_name: PhpString,
    /// The class of the first declaration this method overrides (itself
    /// when it overrides nothing): `protected` is checked against it.
    pub(super) root_class_id: u32,
    pub(super) visibility: MemberVisibility,
    pub(super) is_static: bool,
    pub(super) is_abstract: bool,
    pub(super) is_final: bool,
    /// `#[\Override]`: checked in each class the method ends up in.
    pub(super) has_override_attribute: bool,
    /// For a property hook: the property's name (inside its own hooks,
    /// `$this->name` is the stored value).
    pub(super) hooked_property_name: Option<PhpString>,
}

impl RuntimeMethod {
    /// Whether the method is built in (an extension's or the engine's),
    /// not PHP code: a class that keeps a built-in `offsetGet()` keeps
    /// its internal element access.
    pub(super) fn is_internal_method(&self) -> bool {
        match &self.method_body {
            MethodBody::Compiled(function_handle) => function_handle.get_function().is_internal,
            MethodBody::Builtin(_) => true,
        }
    }
}

/// What a method runs: compiled PHP code, or a built-in (an enum's
/// `cases()`, `from()` and `tryFrom()`).
#[derive(Clone)]
pub(super) enum MethodBody {
    Compiled(FunctionHandle),
    Builtin(BuiltinFunction),
}

pub(super) struct RuntimeProperty {
    pub(super) property_name: PhpString,
    /// The property's position among its class's declarations.
    pub(super) declaration_index: usize,
    /// The key in an object's property table: `name` when public,
    /// `\0*\0name` when protected, `\0Class\0name` when private (as in
    /// PHP, which `var_dump` and `(array)` casts show).
    pub(super) table_key: PhpString,
    pub(super) declaring_class_id: u32,
    pub(super) declaring_class_name: PhpString,
    /// The class of the first declaration of the property (it may be
    /// redeclared below it): `protected` is checked against it.
    pub(super) root_class_id: u32,
    pub(super) visibility: MemberVisibility,
    pub(super) initializer_handle: Option<FunctionHandle>,
    /// Property hooks (PHP 8.4), own or inherited.
    pub(super) get_hook: Option<Rc<RuntimeMethod>>,
    pub(super) set_hook: Option<Rc<RuntimeMethod>>,
    /// Hooked, with no storage (no hook uses `$this->name`).
    pub(super) is_virtual: bool,
    pub(super) is_final: bool,
    pub(super) is_abstract: bool,
    /// The declared type; a typed property starts uninitialized.
    pub(super) property_type: Option<TypeDecl>,
    pub(super) is_readonly: bool,
    /// Who may write it, when narrower than `visibility`.
    pub(super) set_visibility: Option<MemberVisibility>,
    /// `#[\Override]`.
    pub(super) has_override_attribute: bool,
}

impl RuntimeProperty {
    pub(super) fn has_hook(&self) -> bool {
        self.get_hook.is_some() || self.set_hook.is_some()
    }
}

pub(super) struct RuntimeStaticProperty {
    pub(super) declaring_class_id: u32,
    /// The property's position among its class's declarations.
    pub(super) declaration_index: usize,
    pub(super) visibility: MemberVisibility,
    /// The value; `A::$x = &$y` binds it to another cell.
    pub(super) value_cell: RefCell<PhpReference>,
    pub(super) initializer_handle: Option<FunctionHandle>,
    /// The declared type.
    pub(super) property_type: Option<TypeDecl>,
    /// The class that declares it (`self` in its type).
    pub(super) declaring_class_name: PhpString,
    /// The property's name, without `$`.
    pub(super) property_name: Vec<u8>,
}

pub(super) struct RuntimeConstant {
    pub(super) constant_name: PhpString,
    pub(super) declaring_class_id: u32,
    pub(super) declaring_class_name: PhpString,
    pub(super) visibility: MemberVisibility,
    pub(super) is_final: bool,
    pub(super) value_state: RefCell<ConstantState>,
    /// What computes the value; for an enum case, its backing value (none
    /// for a pure enum).
    pub(super) initializer_handle: Option<FunctionHandle>,
    /// An enum case: the value is the case object.
    pub(super) is_enum_case: bool,
    /// A typed class constant's type (PHP 8.3).
    pub(super) constant_type: Option<TypeDecl>,
    /// `#[\Deprecated]`.
    pub(super) deprecation_note: Option<nphp_compiler::bytecode::DeprecationNote>,
}

/// Where a backed enum is in creating its cases.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CaseTableState {
    Pending,
    /// Being built: a case's backing value reading a constant of the enum
    /// doesn't start it again (php-src reads a constant in a constant
    /// expression without updating the class).
    Building,
    Built,
}

/// A class constant's value is computed the first time it is read.
pub(super) enum ConstantState {
    Pending,
    /// Being computed: reading it again is a self-reference.
    Computing,
    Ready(PhpValue),
}

/// What declaring the class needs besides the compiled class.
pub(super) struct ClassLinkInput<'link> {
    pub(super) class_id: u32,
    pub(super) compiled_class: &'link CompiledClass,
    /// Makes the handle of one of the unit's functions.
    pub(super) make_function_handle: &'link dyn Fn(u32) -> FunctionHandle,
    pub(super) source_key: (usize, u32),
    pub(super) declared_path: Rc<str>,
    pub(super) parent_class: Option<Rc<RuntimeClass>>,
    pub(super) interface_items: Vec<Rc<RuntimeClass>>,
    /// The traits the class uses, in `use` order.
    pub(super) trait_items: Vec<Rc<RuntimeClass>>,
    /// Finds a declared class by name (for `as` and `insteadof` rules
    /// that name something other than a used trait).
    pub(super) find_class_name: &'link ClassNameFinder<'link>,
}

/// Finds a declared class by name: its display name and flavor.
pub(super) type ClassNameFinder<'finder> = dyn Fn(&[u8]) -> Option<(String, ClassFlavor)> + 'finder;

/// A failed declaration: the fatal error and its line.
pub(super) struct LinkFailure {
    pub(super) error_message: String,
    pub(super) line_number: u32,
}

impl RuntimeClass {
    /// Whether this class is `ancestor_class` or extends or implements it.
    pub(super) fn is_subclass_of(&self, ancestor_class: &RuntimeClass) -> bool {
        self.class_id == ancestor_class.class_id
            || self.ancestor_name_set.contains(&ancestor_class.lower_name)
    }

    /// The name as messages show it: an anonymous class's name stops at
    /// its NUL byte (`class@anonymous`), as in PHP.
    pub(super) fn get_name_text(&self) -> String {
        get_display_class_name(&self.class_name)
    }
}

impl RuntimeMethod {
    /// What a call to this method goes to.
    pub(super) fn get_call_target(&self) -> CallTarget {
        match &self.method_body {
            MethodBody::Compiled(function_handle) => CallTarget::User(function_handle.clone()),
            MethodBody::Builtin(builtin_function) => CallTarget::Builtin(*builtin_function),
        }
    }

    fn get_declared_line(&self) -> u32 {
        match &self.method_body {
            MethodBody::Compiled(function_handle) => function_handle.get_function().declared_line,
            MethodBody::Builtin(_) => 0,
        }
    }
}

/// A class name up to its first NUL byte (anonymous classes).
pub(super) fn get_display_class_name(class_name: &PhpString) -> String {
    let name_bytes = class_name.get_byte_slice();
    let display_end = name_bytes
        .iter()
        .position(|name_byte| *name_byte == 0)
        .unwrap_or(name_bytes.len());
    String::from_utf8_lossy(&name_bytes[..display_end]).into_owned()
}

/// A predefined class or interface without members: `stdClass` (which
/// allows dynamic properties), `Stringable`, `UnitEnum` and `BackedEnum`.
pub(super) fn create_builtin_class(
    class_id: u32,
    class_name: &str,
    class_flavor: ClassFlavor,
    ancestor_name_items: &[&str],
) -> RuntimeClass {
    let lower_name = class_name.to_ascii_lowercase().into_bytes();
    let mut ancestor_name_set = HashSet::from([lower_name.clone()]);
    ancestor_name_set.extend(
        ancestor_name_items
            .iter()
            .map(|ancestor_name| ancestor_name.to_ascii_lowercase().into_bytes()),
    );
    RuntimeClass {
        class_id,
        class_name: PhpString::from(class_name),
        lower_name,
        class_flavor,
        is_abstract: false,
        // The attribute classes are final, as in PHP.
        is_final: class_name != "stdClass",
        allows_dynamic_properties: true,
        parent_class: None,
        ancestor_name_set,
        interface_name_items: ancestor_name_items
            .iter()
            .map(|ancestor_name| PhpString::from(*ancestor_name))
            .collect(),
        trait_name_items: Vec::new(),
        method_map: FastHashMap::default(),
        method_order_items: Vec::new(),
        constant_map: FastHashMap::default(),
        property_map: FastHashMap::default(),
        layout_items: Vec::new(),
        static_property_map: FastHashMap::default(),
        default_table: RefCell::new(Some(PhpArray::create_empty())),
        is_initialized: Cell::new(true),
        case_table_state: Cell::new(CaseTableState::Pending),
        source_key: (0, u32::MAX),
        declared_path: Rc::from(""),
        declared_line: 0,
        magic_method_set: MagicMethodSet::default(),
        enum_backing: None,
        enum_case_items: Vec::new(),
        has_hooked_property: false,
        is_readonly: false,
    }
}

/// Adds a built-in method to a built-in class (the `Closure` methods).
pub(super) fn add_builtin_method(
    runtime_class: &mut RuntimeClass,
    method_name: &str,
    builtin_function: BuiltinFunction,
    is_static: bool,
    is_final: bool,
) {
    let lower_method = method_name.to_ascii_lowercase().into_bytes();
    // It may take the place of an interface's abstract method
    // (`Stringable::__toString()`).
    if !runtime_class.method_map.contains_key(&lower_method) {
        runtime_class.method_order_items.push(lower_method.clone());
    }
    runtime_class.method_map.insert(
        lower_method,
        Rc::new(RuntimeMethod {
            method_name: PhpString::from(method_name),
            method_body: MethodBody::Builtin(builtin_function),
            static_scope_id: u32::MAX,
            declaring_class_id: runtime_class.class_id,
            declaring_class_name: runtime_class.class_name.clone(),
            root_class_id: runtime_class.class_id,
            visibility: MemberVisibility::Public,
            is_static,
            is_abstract: false,
            is_final,
            has_override_attribute: false,
            hooked_property_name: None,
        }),
    );
}

/// Adds a property to a built-in class (`Exception`'s `message`, ...),
/// with its default value in `default_table`.
pub(super) fn add_builtin_property(
    runtime_class: &mut RuntimeClass,
    default_table: &mut PhpArray,
    property_name: &str,
    visibility: MemberVisibility,
    default_value: PhpValue,
) {
    let table_key = make_table_key(
        property_name.as_bytes(),
        visibility,
        runtime_class.class_name.get_byte_slice(),
    );
    let declaration_index = runtime_class
        .layout_items
        .iter()
        .filter(|runtime_property| runtime_property.declaring_class_id == runtime_class.class_id)
        .count();
    let runtime_property = Rc::new(RuntimeProperty {
        property_name: PhpString::from(property_name),
        declaration_index,
        table_key: table_key.clone(),
        declaring_class_id: runtime_class.class_id,
        declaring_class_name: runtime_class.class_name.clone(),
        root_class_id: runtime_class.class_id,
        visibility,
        initializer_handle: None,
        get_hook: None,
        set_hook: None,
        is_virtual: false,
        is_final: false,
        is_abstract: false,
        property_type: None,
        is_readonly: false,
        set_visibility: None,
        has_override_attribute: false,
    });
    runtime_class
        .property_map
        .insert(property_name.as_bytes().to_vec(), runtime_property.clone());
    runtime_class.layout_items.push(runtime_property);
    default_table.set_value(ArrayKey::String(table_key), default_value);
}

/// The table key of a property (see [`RuntimeProperty::table_key`]).
pub(super) fn make_table_key(
    property_name: &[u8],
    visibility: MemberVisibility,
    class_name: &[u8],
) -> PhpString {
    match visibility {
        MemberVisibility::Public => PhpString::from(property_name),
        MemberVisibility::Protected => PhpString::from(&[b"\0*\0", property_name].concat()[..]),
        MemberVisibility::Private => {
            PhpString::from(&[b"\0", class_name, b"\0", property_name].concat()[..])
        }
    }
}

pub(super) fn get_visibility_word(visibility: MemberVisibility) -> &'static str {
    match visibility {
        MemberVisibility::Public => "public",
        MemberVisibility::Protected => "protected",
        MemberVisibility::Private => "private",
    }
}

/// A property declaration to add to the class being linked: its own, or
/// one copied from a trait.
struct PropertyDeclaration {
    /// The class or trait that declares it, for messages.
    origin_text: String,
    property_name: Vec<u8>,
    visibility: MemberVisibility,
    is_static: bool,
    initializer_handle: Option<FunctionHandle>,
    get_hook: Option<HookDeclaration>,
    set_hook: Option<HookDeclaration>,
    is_virtual: bool,
    is_final: bool,
    is_abstract: bool,
    property_type: Option<TypeDecl>,
    is_readonly: bool,
    set_visibility: Option<MemberVisibility>,
    has_override_attribute: bool,
}

/// A property hook to add with its property.
#[derive(Clone)]
struct HookDeclaration {
    method_body: MethodBody,
    is_abstract: bool,
    is_final: bool,
}

/// A trait method that may be copied into the class being linked.
struct TraitMethodCandidate {
    lower_name: Vec<u8>,
    method_name: PhpString,
    trait_class: Rc<RuntimeClass>,
    source_method: Rc<RuntimeMethod>,
    visibility: MemberVisibility,
    is_final: bool,
}

/// The interfaces of a class being linked, in the order php-src's
/// `zend_do_implement_interfaces` gives them: the parent's, then the ones
/// the class names (an enum's `UnitEnum` and `BackedEnum`, and the
/// `Stringable` a class declaring `__toString` gets, come after those),
/// then the interfaces each of those extends.
fn collect_interface_names(
    link_input: &ClassLinkInput<'_>,
    compiled_class: &CompiledClass,
) -> Vec<PhpString> {
    let mut interface_name_items = link_input
        .parent_class
        .as_ref()
        .map(|parent_class| parent_class.interface_name_items.clone())
        .unwrap_or_default();
    let add_interface_name =
        |interface_name_items: &mut Vec<PhpString>, interface_name: &PhpString| {
            let lower_name = interface_name.get_byte_slice().to_ascii_lowercase();
            if !interface_name_items.iter().any(|existing_name| {
                existing_name.get_byte_slice().to_ascii_lowercase() == lower_name
            }) {
                interface_name_items.push(interface_name.clone());
            }
        };
    let mut direct_interface_items: Vec<&Rc<RuntimeClass>> =
        link_input.interface_items.iter().collect();
    if compiled_class.class_flavor == ClassFlavor::Enum {
        let enum_interface_count = if compiled_class.enum_backing.is_some() {
            2
        } else {
            1
        };
        let rotate_count = enum_interface_count.min(direct_interface_items.len());
        direct_interface_items.rotate_left(rotate_count);
    }
    for interface_class in &direct_interface_items {
        add_interface_name(&mut interface_name_items, &interface_class.class_name);
    }
    // `Stringable` itself (the engine's stub declares it) doesn't.
    let declares_to_string = !compiled_class
        .class_name
        .eq_ignore_ascii_case(b"Stringable")
        && compiled_class
            .method_items
            .iter()
            .any(|method_info| method_info.method_name.eq_ignore_ascii_case(b"__tostring"));
    if declares_to_string {
        add_interface_name(&mut interface_name_items, &PhpString::from("Stringable"));
    }
    for interface_class in &direct_interface_items {
        for inherited_name in &interface_class.interface_name_items {
            add_interface_name(&mut interface_name_items, inherited_name);
        }
    }
    interface_name_items
}

/// Resolves a class's inheritance, as php-src's `zend_do_inheritance`,
/// trait binding and interface binding do.
pub(super) fn link_class(link_input: ClassLinkInput<'_>) -> Result<RuntimeClass, LinkFailure> {
    let compiled_class = link_input.compiled_class;
    let class_id = link_input.class_id;
    let class_name = PhpString::from(&compiled_class.class_name[..]);
    let class_text = get_display_class_name(&class_name);
    let class_line = compiled_class.declared_line;
    let lower_name = compiled_class.class_name.to_ascii_lowercase();
    let make_failure = |error_message: String, line_number: u32| LinkFailure {
        error_message,
        line_number,
    };
    let parent_class = link_input.parent_class.clone();
    let mut ancestor_name_set = HashSet::from([lower_name.clone()]);
    let mut method_map = FastHashMap::default();
    let mut method_order_items = Vec::new();
    let mut constant_map = FastHashMap::default();
    let mut property_map = FastHashMap::default();
    let mut layout_items = Vec::new();
    let mut static_property_map = FastHashMap::default();
    let mut allows_dynamic_properties = compiled_class.allows_dynamic_properties;
    if let Some(parent_class) = &parent_class {
        ancestor_name_set.extend(parent_class.ancestor_name_set.iter().cloned());
        method_map = parent_class.method_map.clone();
        method_order_items = parent_class.method_order_items.clone();
        for (constant_name, runtime_constant) in &parent_class.constant_map {
            if runtime_constant.visibility != MemberVisibility::Private {
                constant_map.insert(constant_name.clone(), runtime_constant.clone());
            }
        }
        property_map = parent_class.property_map.clone();
        layout_items = parent_class.layout_items.clone();
        static_property_map = parent_class.static_property_map.clone();
        allows_dynamic_properties |= parent_class.allows_dynamic_properties;
    }
    for interface_class in &link_input.interface_items {
        ancestor_name_set.extend(interface_class.ancestor_name_set.iter().cloned());
    }
    if compiled_class.class_flavor == ClassFlavor::Enum {
        for interface_name in &compiled_class.interface_name_items {
            let lower_interface = interface_name.to_ascii_lowercase();
            if lower_interface == b"backedenum" && compiled_class.enum_backing.is_none() {
                return Err(make_failure(
                    format!("Non-backed enum {class_text} cannot implement interface BackedEnum"),
                    class_line,
                ));
            }
            if lower_interface == b"unitenum" || lower_interface == b"backedenum" {
                return Err(make_failure(
                    format!(
                        "Enum {class_text} cannot implement previously implemented interface {}",
                        if lower_interface == b"unitenum" {
                            "UnitEnum"
                        } else {
                            "BackedEnum"
                        }
                    ),
                    class_line,
                ));
            }
        }
        if compiled_class.enum_backing.is_none() && ancestor_name_set.contains(&b"backedenum"[..]) {
            return Err(make_failure(
                format!("Non-backed enum {class_text} cannot implement interface BackedEnum"),
                class_line,
            ));
        }
    } else if compiled_class.class_flavor != ClassFlavor::Interface
        && ancestor_name_set.contains(&b"unitenum"[..])
    {
        let interface_text = if ancestor_name_set.contains(&b"backedenum"[..]) {
            "BackedEnum"
        } else {
            "UnitEnum"
        };
        return Err(make_failure(
            format!("Non-enum class {class_text} cannot implement interface {interface_text}"),
            class_line,
        ));
    }

    // Constants (and enum cases), then the ones from traits.
    let mut enum_case_items = Vec::new();
    for constant_info in &compiled_class.constant_items {
        let constant_name = constant_info.constant_name.to_vec();
        if let Some(parent_constant) = constant_map.get(&constant_name) {
            let constant_text = String::from_utf8_lossy(&constant_name).into_owned();
            let parent_text = parent_constant.declaring_class_name.convert_to_lossy_text();
            if parent_constant.is_final {
                return Err(make_failure(
                    format!(
                        "{class_text}::{constant_text} cannot override final constant {parent_text}::{constant_text}"
                    ),
                    class_line,
                ));
            }
            if is_visibility_narrower(constant_info.visibility, parent_constant.visibility) {
                return Err(make_failure(
                    format!(
                        "Access level to {class_text}::{constant_text} must be {} (as in class {parent_text}){}",
                        get_visibility_word(parent_constant.visibility),
                        get_weaker_suffix(parent_constant.visibility)
                    ),
                    class_line,
                ));
            }
        }
        if constant_info.is_enum_case {
            enum_case_items.push(constant_name.clone());
        }
        constant_map.insert(
            constant_name,
            Rc::new(RuntimeConstant {
                constant_name: PhpString::from(&constant_info.constant_name[..]),
                declaring_class_id: class_id,
                declaring_class_name: class_name.clone(),
                visibility: constant_info.visibility,
                is_final: constant_info.is_final,
                value_state: RefCell::new(ConstantState::Pending),
                initializer_handle: constant_info
                    .initializer_index
                    .map(|initializer_index| (link_input.make_function_handle)(initializer_index)),
                is_enum_case: constant_info.is_enum_case,
                constant_type: constant_info.constant_type.clone(),
                deprecation_note: constant_info.deprecation_note.clone(),
            }),
        );
    }
    let mut constant_origin_map: HashMap<Vec<u8>, String> = compiled_class
        .constant_items
        .iter()
        .map(|constant_info| (constant_info.constant_name.to_vec(), class_text.clone()))
        .collect();
    for trait_class in &link_input.trait_items {
        let mut trait_constant_items: Vec<(&Vec<u8>, &Rc<RuntimeConstant>)> = trait_class
            .constant_map
            .iter()
            .filter(|(_, runtime_constant)| {
                runtime_constant.declaring_class_id == trait_class.class_id
            })
            .collect();
        trait_constant_items.sort_by(|first_item, second_item| first_item.0.cmp(second_item.0));
        for (constant_name, runtime_constant) in trait_constant_items {
            if let Some(origin_text) = constant_origin_map.get(constant_name) {
                let existing_constant = &constant_map[constant_name];
                if existing_constant.is_enum_case {
                    return Err(make_failure(
                        format!(
                            "Cannot use trait {trait_text}, because {trait_text}::{constant_text} conflicts with enum case {class_text}::{constant_text}",
                            trait_text = trait_class.get_name_text(),
                            constant_text = String::from_utf8_lossy(constant_name)
                        ),
                        class_line,
                    ));
                }
                let is_compatible = existing_constant.visibility == runtime_constant.visibility
                    && existing_constant.is_final == runtime_constant.is_final
                    && is_same_default(
                        existing_constant.initializer_handle.as_ref(),
                        runtime_constant.initializer_handle.as_ref(),
                    );
                if !is_compatible {
                    return Err(make_failure(
                        format!(
                            "{origin_text} and {} define the same constant ({}) in the composition of {class_text}. However, the definition differs and is considered incompatible. Class was composed",
                            trait_class.get_name_text(),
                            String::from_utf8_lossy(constant_name)
                        ),
                        class_line,
                    ));
                }
                continue;
            }
            constant_origin_map.insert(constant_name.clone(), trait_class.get_name_text());
            constant_map.insert(
                constant_name.clone(),
                Rc::new(RuntimeConstant {
                    constant_name: runtime_constant.constant_name.clone(),
                    declaring_class_id: class_id,
                    declaring_class_name: class_name.clone(),
                    visibility: runtime_constant.visibility,
                    is_final: runtime_constant.is_final,
                    value_state: RefCell::new(ConstantState::Pending),
                    initializer_handle: runtime_constant.initializer_handle.clone(),
                    is_enum_case: false,
                    constant_type: runtime_constant.constant_type.clone(),
                    deprecation_note: runtime_constant.deprecation_note.clone(),
                }),
            );
        }
    }
    for interface_class in &link_input.interface_items {
        for (constant_name, runtime_constant) in &interface_class.constant_map {
            constant_map
                .entry(constant_name.clone())
                .or_insert_with(|| runtime_constant.clone());
        }
    }

    // Properties: the class's own, then the ones its traits add.
    let mut declaration_items: Vec<PropertyDeclaration> = compiled_class
        .property_items
        .iter()
        .map(|property_info| {
            let make_hook =
                |hook_info: &nphp_compiler::bytecode::PropertyHookInfo| HookDeclaration {
                    method_body: MethodBody::Compiled((link_input.make_function_handle)(
                        hook_info.function_index,
                    )),
                    is_abstract: hook_info.is_abstract,
                    is_final: hook_info.is_final,
                };
            PropertyDeclaration {
                origin_text: class_text.clone(),
                property_name: property_info.property_name.to_vec(),
                visibility: property_info.visibility,
                is_static: property_info.is_static,
                initializer_handle: property_info
                    .initializer_index
                    .map(|initializer_index| (link_input.make_function_handle)(initializer_index)),
                get_hook: property_info.get_hook.as_ref().map(make_hook),
                set_hook: property_info.set_hook.as_ref().map(make_hook),
                is_virtual: property_info.is_virtual,
                is_final: property_info.is_final,
                is_abstract: property_info.is_abstract,
                property_type: property_info.property_type.clone(),
                is_readonly: property_info.is_readonly,
                set_visibility: property_info.set_visibility,
                has_override_attribute: property_info.has_override_attribute,
            }
        })
        .collect();
    for trait_class in &link_input.trait_items {
        let trait_text = trait_class.get_name_text();
        let mut trait_declaration_items = Vec::new();
        let mut trait_property_items: Vec<&Rc<RuntimeProperty>> = trait_class
            .property_map
            .values()
            .filter(|runtime_property| runtime_property.declaring_class_id == trait_class.class_id)
            .collect();
        trait_property_items.sort_by_key(|runtime_property| runtime_property.declaration_index);
        for runtime_property in trait_property_items {
            {
                let copy_hook = |hook_method: &Rc<RuntimeMethod>| HookDeclaration {
                    method_body: hook_method.method_body.clone(),
                    is_abstract: hook_method.is_abstract,
                    is_final: hook_method.is_final,
                };
                trait_declaration_items.push(PropertyDeclaration {
                    origin_text: trait_text.clone(),
                    property_name: runtime_property.property_name.get_byte_slice().to_vec(),
                    visibility: runtime_property.visibility,
                    is_static: false,
                    initializer_handle: runtime_property.initializer_handle.clone(),
                    get_hook: runtime_property.get_hook.as_ref().map(copy_hook),
                    set_hook: runtime_property.set_hook.as_ref().map(copy_hook),
                    is_virtual: runtime_property.is_virtual,
                    is_final: runtime_property.is_final,
                    is_abstract: runtime_property.is_abstract,
                    property_type: runtime_property.property_type.clone(),
                    is_readonly: runtime_property.is_readonly,
                    set_visibility: runtime_property.set_visibility,
                    has_override_attribute: runtime_property.has_override_attribute,
                });
            }
        }
        let mut static_items: Vec<(&Vec<u8>, &Rc<RuntimeStaticProperty>)> = trait_class
            .static_property_map
            .iter()
            .filter(|(_, static_property)| {
                static_property.declaring_class_id == trait_class.class_id
            })
            .collect();
        static_items.sort_by_key(|(_, static_property)| static_property.declaration_index);
        for (property_name, static_property) in static_items {
            trait_declaration_items.push(PropertyDeclaration {
                origin_text: trait_text.clone(),
                property_name: property_name.clone(),
                visibility: static_property.visibility,
                is_static: true,
                initializer_handle: static_property.initializer_handle.clone(),
                get_hook: None,
                set_hook: None,
                is_virtual: false,
                is_final: false,
                is_abstract: false,
                property_type: static_property.property_type.clone(),
                is_readonly: false,
                set_visibility: None,
                has_override_attribute: false,
            });
        }
        for trait_declaration in trait_declaration_items {
            match declaration_items.iter().find(|existing_declaration| {
                existing_declaration.property_name == trait_declaration.property_name
            }) {
                Some(existing_declaration)
                    if existing_declaration.get_hook.is_some()
                        || existing_declaration.set_hook.is_some()
                        || trait_declaration.get_hook.is_some()
                        || trait_declaration.set_hook.is_some() =>
                {
                    return Err(make_failure(
                        format!(
                            "{} and {trait_text} define the same hooked property (${}) in the composition of {class_text}. Conflict resolution between hooked properties is currently not supported. Class was composed",
                            existing_declaration.origin_text,
                            String::from_utf8_lossy(&trait_declaration.property_name)
                        ),
                        class_line,
                    ));
                }
                Some(existing_declaration) => {
                    if !is_same_property_declaration(existing_declaration, &trait_declaration) {
                        return Err(make_failure(
                            format!(
                                "{} and {trait_text} define the same property (${}) in the composition of {class_text}. However, the definition differs and is considered incompatible. Class was composed",
                                existing_declaration.origin_text,
                                String::from_utf8_lossy(&trait_declaration.property_name)
                            ),
                            class_line,
                        ));
                    }
                }
                None => declaration_items.push(trait_declaration),
            }
        }
    }
    let mut hook_method_items: Vec<(Vec<u8>, Rc<RuntimeMethod>)> = Vec::new();
    for (declaration_index, property_declaration) in declaration_items.into_iter().enumerate() {
        let property_name = property_declaration.property_name;
        let property_text = String::from_utf8_lossy(&property_name).into_owned();
        let initializer_handle = property_declaration.initializer_handle;
        let parent_instance = property_map
            .get(&property_name)
            .filter(|parent_property: &&Rc<RuntimeProperty>| {
                parent_property.visibility != MemberVisibility::Private
            })
            .cloned();
        let parent_static = static_property_map
            .get(&property_name)
            .filter(|parent_property: &&Rc<RuntimeStaticProperty>| {
                parent_property.visibility != MemberVisibility::Private
            })
            .cloned();
        let parent_visibility = match (&parent_instance, &parent_static) {
            (Some(parent_property), _) => {
                if property_declaration.is_static {
                    return Err(make_failure(
                        format!(
                            "Cannot redeclare non static {}::${property_text} as static {class_text}::${property_text}",
                            parent_property.declaring_class_name.convert_to_lossy_text()
                        ),
                        class_line,
                    ));
                }
                Some((
                    parent_property.visibility,
                    parent_property.declaring_class_name.convert_to_lossy_text(),
                ))
            }
            (None, Some(parent_property)) => {
                let parent_text = link_input
                    .parent_class
                    .as_ref()
                    .map(|parent_class| find_static_owner_name(parent_class, parent_property))
                    .unwrap_or_default();
                if !property_declaration.is_static {
                    return Err(make_failure(
                        format!(
                            "Cannot redeclare static {parent_text}::${property_text} as non static {class_text}::${property_text}"
                        ),
                        class_line,
                    ));
                }
                Some((parent_property.visibility, parent_text))
            }
            (None, None) => None,
        };
        if let Some((parent_visibility, parent_text)) = &parent_visibility
            && is_visibility_narrower(property_declaration.visibility, *parent_visibility)
        {
            return Err(make_failure(
                format!(
                    "Access level to {class_text}::${property_text} must be {} (as in class {parent_text}){}",
                    get_visibility_word(*parent_visibility),
                    get_weaker_suffix(*parent_visibility)
                ),
                class_line,
            ));
        }
        // A redeclared property keeps its parent's type and readonly-ness.
        if let Some((_, parent_text)) = &parent_visibility {
            let parent_type = parent_instance
                .as_ref()
                .map(|parent_property| parent_property.property_type.clone())
                .or_else(|| {
                    parent_static
                        .as_ref()
                        .map(|parent_property| parent_property.property_type.clone())
                })
                .flatten();
            let format_parent_type = |type_decl: &TypeDecl| {
                type_decl.format_type(&|type_name| match type_name {
                    b"self" => parent_text.clone(),
                    _ => String::from_utf8_lossy(type_name).into_owned(),
                })
            };
            let type_error = match (&parent_type, &property_declaration.property_type) {
                (Some(parent_type), Some(own_type)) if parent_type != own_type => Some(format!(
                    "Type of {class_text}::${property_text} must be {} (as in class {parent_text})",
                    format_parent_type(parent_type)
                )),
                (Some(parent_type), None) => Some(format!(
                    "Type of {class_text}::${property_text} must be {} (as in class {parent_text})",
                    format_parent_type(parent_type)
                )),
                (None, Some(_)) => Some(format!(
                    "Type of {class_text}::${property_text} must not be defined (as in class {parent_text})"
                )),
                _ => None,
            };
            if let Some(type_error) = type_error {
                return Err(make_failure(type_error, class_line));
            }
            if let Some(parent_property) = &parent_instance
                && parent_property.is_readonly != property_declaration.is_readonly
            {
                let (old_word, new_word) = if parent_property.is_readonly {
                    ("readonly", "non-readonly")
                } else {
                    ("non-readonly", "readonly")
                };
                return Err(make_failure(
                    format!(
                        "Cannot redeclare {old_word} property {parent_text}::${property_text} as {new_word} {class_text}::${property_text}"
                    ),
                    class_line,
                ));
            }
        }
        if property_declaration.is_static {
            static_property_map.insert(
                property_name.clone(),
                Rc::new(RuntimeStaticProperty {
                    declaring_class_id: class_id,
                    declaration_index,
                    visibility: property_declaration.visibility,
                    // A typed property without a default starts
                    // uninitialized.
                    value_cell: RefCell::new(PhpReference::create_reference(
                        if property_declaration.property_type.is_some()
                            && initializer_handle.is_none()
                        {
                            PhpValue::Uninitialized
                        } else {
                            PhpValue::Null
                        },
                    )),
                    initializer_handle,
                    property_type: property_declaration.property_type.clone(),
                    declaring_class_name: class_name.clone(),
                    property_name: property_name.clone(),
                }),
            );
            continue;
        }
        // Hooks: the property's own, else the inherited ones.
        if let Some(parent_property) = &parent_instance {
            let parent_text = parent_property.declaring_class_name.convert_to_lossy_text();
            if parent_property.is_final {
                return Err(make_failure(
                    format!("Cannot override final property {parent_text}::${property_text}"),
                    class_line,
                ));
            }
            for (own_hook, parent_hook, hook_word) in [
                (
                    &property_declaration.get_hook,
                    &parent_property.get_hook,
                    "get",
                ),
                (
                    &property_declaration.set_hook,
                    &parent_property.set_hook,
                    "set",
                ),
            ] {
                if own_hook.is_some() && parent_hook.as_ref().is_some_and(|hook| hook.is_final) {
                    return Err(make_failure(
                        format!(
                            "Cannot override final property hook {parent_text}::${property_text}::{hook_word}()"
                        ),
                        class_line,
                    ));
                }
            }
        }
        let make_hook_method = |hook_declaration: &HookDeclaration, hook_word: &str| {
            Rc::new(RuntimeMethod {
                method_name: PhpString::from(format!("${property_text}::{hook_word}").as_str()),
                method_body: hook_declaration.method_body.clone(),
                static_scope_id: class_id << 16,
                declaring_class_id: class_id,
                declaring_class_name: class_name.clone(),
                root_class_id: class_id,
                visibility: property_declaration.visibility,
                is_static: false,
                is_abstract: hook_declaration.is_abstract,
                is_final: hook_declaration.is_final,
                has_override_attribute: false,
                hooked_property_name: Some(PhpString::from(&property_name[..])),
            })
        };
        let get_hook = match &property_declaration.get_hook {
            Some(hook_declaration) => Some(make_hook_method(hook_declaration, "get")),
            // An abstract hook is implemented by the redeclaration.
            None => parent_instance
                .as_ref()
                .and_then(|parent_property| parent_property.get_hook.clone())
                .filter(|parent_hook| !parent_hook.is_abstract),
        };
        let set_hook = match &property_declaration.set_hook {
            Some(hook_declaration) => Some(make_hook_method(hook_declaration, "set")),
            // An abstract hook is implemented by the redeclaration.
            None => parent_instance
                .as_ref()
                .and_then(|parent_property| parent_property.set_hook.clone())
                .filter(|parent_hook| !parent_hook.is_abstract),
        };
        // Abstract hooks must be implemented, like abstract methods.
        for hook_method in get_hook.iter().chain(set_hook.iter()) {
            if hook_method.is_abstract {
                hook_method_items.push((
                    hook_method
                        .method_name
                        .get_byte_slice()
                        .to_ascii_lowercase(),
                    hook_method.clone(),
                ));
            }
        }
        let is_virtual = property_declaration.is_virtual
            && parent_instance
                .as_ref()
                .is_none_or(|parent_property| parent_property.is_virtual);
        if is_virtual && initializer_handle.is_some() {
            return Err(make_failure(
                format!(
                    "Cannot specify default value for virtual hooked property {class_text}::${property_text}"
                ),
                class_line,
            ));
        }
        let runtime_property = Rc::new(RuntimeProperty {
            property_name: PhpString::from(&property_name[..]),
            declaration_index,
            table_key: make_table_key(
                &property_name,
                property_declaration.visibility,
                &compiled_class.class_name,
            ),
            declaring_class_id: class_id,
            declaring_class_name: class_name.clone(),
            root_class_id: parent_instance
                .as_ref()
                .map_or(class_id, |parent_property| parent_property.root_class_id),
            visibility: property_declaration.visibility,
            initializer_handle,
            get_hook,
            set_hook,
            is_virtual,
            is_final: property_declaration.is_final,
            is_abstract: property_declaration.is_abstract,
            property_type: property_declaration.property_type.clone(),
            is_readonly: property_declaration.is_readonly,
            set_visibility: property_declaration.set_visibility,
            has_override_attribute: property_declaration.has_override_attribute,
        });
        // An interface's hooked property is only a promise of hooks, which
        // reflection shows; like a virtual property, it has no place in
        // an object.
        if is_virtual || compiled_class.class_flavor == ClassFlavor::Interface {
            property_map.insert(property_name, runtime_property);
            continue;
        }
        // A redeclared property keeps its parent's place in the object.
        match parent_instance.and_then(|parent_property| {
            layout_items
                .iter()
                .position(|layout_property: &Rc<RuntimeProperty>| {
                    layout_property.table_key == parent_property.table_key
                })
        }) {
            Some(layout_position) => layout_items[layout_position] = runtime_property.clone(),
            None => layout_items.push(runtime_property.clone()),
        }
        property_map.insert(property_name, runtime_property);
    }

    // Methods: the class's own, then its traits', then an enum's
    // built-ins, then its interfaces'.
    let parent_method_map = method_map.clone();
    let mut own_name_set = HashSet::new();
    for method_info in &compiled_class.method_items {
        let lower_method = method_info.method_name.to_ascii_lowercase();
        let function_handle = (link_input.make_function_handle)(method_info.function_index);
        let method_line = function_handle.get_function().declared_line;
        let runtime_method = Rc::new(RuntimeMethod {
            method_name: PhpString::from(&method_info.method_name[..]),
            method_body: MethodBody::Compiled(function_handle),
            static_scope_id: class_id << 16,
            declaring_class_id: class_id,
            declaring_class_name: class_name.clone(),
            root_class_id: find_root_class_id(&method_map, &lower_method, class_id),
            visibility: method_info.visibility,
            is_static: method_info.is_static,
            is_abstract: method_info.is_abstract,
            is_final: method_info.is_final,
            has_override_attribute: method_info.has_override_attribute,
            hooked_property_name: None,
        });
        insert_method(
            &mut method_map,
            &mut method_order_items,
            lower_method.clone(),
            runtime_method,
            &class_text,
        )
        .map_err(|error_message| make_failure(error_message, method_line))?;
        own_name_set.insert(lower_method);
    }
    for (lower_method, hook_method) in hook_method_items {
        if !method_map.contains_key(&lower_method) {
            method_order_items.push(lower_method.clone());
        }
        method_map.insert(lower_method, hook_method);
    }
    let mut trait_method_map: HashMap<Vec<u8>, TraitMethodCandidate> = HashMap::new();
    let mut trait_order_items = Vec::new();
    check_trait_rule_items(
        compiled_class,
        &link_input.trait_items,
        &class_text,
        link_input.find_class_name,
    )
    .map_err(|error_message| make_failure(error_message, class_line))?;
    for trait_method in collect_trait_methods(compiled_class, &link_input.trait_items) {
        if own_name_set.contains(&trait_method.lower_name) {
            continue;
        }
        match trait_method_map.get(&trait_method.lower_name) {
            Some(existing_method)
                if !is_same_body(
                    &existing_method.source_method.method_body,
                    &trait_method.source_method.method_body,
                ) =>
            {
                if trait_method.source_method.is_abstract {
                    continue;
                }
                if !existing_method.source_method.is_abstract {
                    return Err(make_failure(
                        format!(
                            "Trait method {}::{} has not been applied as {class_text}::{}, because of collision with {}::{}",
                            trait_method.trait_class.get_name_text(),
                            trait_method.method_name.convert_to_lossy_text(),
                            trait_method.method_name.convert_to_lossy_text(),
                            existing_method.trait_class.get_name_text(),
                            existing_method.method_name.convert_to_lossy_text()
                        ),
                        class_line,
                    ));
                }
                trait_method_map.insert(trait_method.lower_name.clone(), trait_method);
            }
            Some(_) => {}
            None => {
                trait_order_items.push(trait_method.lower_name.clone());
                trait_method_map.insert(trait_method.lower_name.clone(), trait_method);
            }
        }
    }
    for (copy_index, lower_method) in trait_order_items.into_iter().enumerate() {
        let trait_method = &trait_method_map[&lower_method];
        let source_method = &trait_method.source_method;
        // An abstract trait method doesn't replace an inherited one.
        if source_method.is_abstract
            && method_map
                .get(&lower_method)
                .is_some_and(|inherited_method: &Rc<RuntimeMethod>| !inherited_method.is_abstract)
        {
            continue;
        }
        let runtime_method = Rc::new(RuntimeMethod {
            method_name: trait_method.method_name.clone(),
            method_body: source_method.method_body.clone(),
            // Each copy (an alias too) has its own static variables.
            static_scope_id: (class_id << 16) | (copy_index as u32 + 1),
            declaring_class_id: class_id,
            declaring_class_name: class_name.clone(),
            root_class_id: find_root_class_id(&method_map, &lower_method, class_id),
            visibility: trait_method.visibility,
            is_static: source_method.is_static,
            is_abstract: source_method.is_abstract,
            is_final: trait_method.is_final,
            has_override_attribute: source_method.has_override_attribute,
            hooked_property_name: None,
        });
        insert_method(
            &mut method_map,
            &mut method_order_items,
            lower_method,
            runtime_method,
            &class_text,
        )
        .map_err(|error_message| make_failure(error_message, class_line))?;
    }
    if compiled_class.class_flavor == ClassFlavor::Enum {
        let mut builtin_items = vec![(&b"cases"[..], BuiltinFunction::EnumCases)];
        if compiled_class.enum_backing.is_some() {
            builtin_items.push((b"from", BuiltinFunction::EnumFrom));
            builtin_items.push((b"tryFrom", BuiltinFunction::EnumTryFrom));
        }
        for (method_name, builtin_function) in builtin_items {
            let lower_method = method_name.to_ascii_lowercase();
            if method_map.contains_key(&lower_method) {
                return Err(make_failure(
                    format!(
                        "Cannot redeclare {class_text}::{}()",
                        String::from_utf8_lossy(method_name)
                    ),
                    class_line,
                ));
            }
            method_order_items.push(lower_method.clone());
            method_map.insert(
                lower_method,
                Rc::new(RuntimeMethod {
                    method_name: PhpString::from(method_name),
                    method_body: MethodBody::Builtin(builtin_function),
                    static_scope_id: class_id,
                    declaring_class_id: class_id,
                    declaring_class_name: class_name.clone(),
                    root_class_id: class_id,
                    visibility: MemberVisibility::Public,
                    is_static: true,
                    is_abstract: false,
                    is_final: false,
                    has_override_attribute: false,
                    hooked_property_name: None,
                }),
            );
        }
    }
    let mut interface_method_set = HashSet::new();
    for interface_class in &link_input.interface_items {
        for lower_method in &interface_class.method_order_items {
            interface_method_set.insert(lower_method.clone());
            let interface_method = &interface_class.method_map[lower_method];
            match method_map.get(lower_method) {
                Some(class_method) => {
                    if !Rc::ptr_eq(class_method, interface_method) {
                        let method_line = class_method.get_declared_line();
                        check_method_override(interface_method, class_method, &class_text)
                            .map_err(|error_message| make_failure(error_message, method_line))?;
                    }
                }
                None => {
                    method_order_items.push(lower_method.clone());
                    method_map.insert(lower_method.clone(), interface_method.clone());
                }
            }
        }
    }
    // `#[\Override]` needs a parent or interface method of that name (a
    // trait's methods are checked in the class that uses the trait).
    for lower_method in &method_order_items {
        let runtime_method = &method_map[lower_method];
        if !runtime_method.has_override_attribute
            || runtime_method.declaring_class_id != class_id
            || compiled_class.class_flavor == ClassFlavor::Trait
        {
            continue;
        }
        let lower_method = lower_method.clone();
        // A constructor overrides only an abstract or interface one.
        let is_constructor = lower_method == b"__construct";
        let has_parent_method = parent_method_map
            .get(&lower_method)
            .is_some_and(|parent_method| {
                parent_method.visibility != MemberVisibility::Private
                    && (!is_constructor || parent_method.is_abstract)
            })
            || interface_method_set.contains(&lower_method)
            // A class with `__toString()` implements `Stringable`, whose
            // method it is.
            || lower_method == b"__tostring";
        if !has_parent_method {
            return Err(make_failure(
                format!(
                    "{class_text}::{}() has #[\\Override] attribute, but no matching parent method exists",
                    runtime_method.method_name.convert_to_lossy_text()
                ),
                method_map[&lower_method].get_declared_line(),
            ));
        }
    }
    if compiled_class.class_flavor != ClassFlavor::Interface
        && compiled_class.class_flavor != ClassFlavor::Trait
        && !compiled_class.is_abstract
    {
        let abstract_name_items: Vec<String> = method_order_items
            .iter()
            .map(|lower_method| &method_map[lower_method])
            .filter(|runtime_method| {
                runtime_method.is_abstract && !is_hook_implemented(runtime_method, &property_map)
            })
            .map(|runtime_method| {
                format!(
                    "{}::{}",
                    get_display_class_name(&runtime_method.declaring_class_name),
                    runtime_method.method_name.convert_to_lossy_text()
                )
            })
            .collect();
        if !abstract_name_items.is_empty() {
            let abstract_count = abstract_name_items.len();
            let plural_suffix = if abstract_count == 1 { "" } else { "s" };
            let mut listed_text = abstract_name_items
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            if abstract_count > 3 {
                listed_text.push_str(", ...");
            }
            // An enum or an anonymous class can't be declared abstract.
            let error_message = if compiled_class.class_flavor == ClassFlavor::Enum {
                format!(
                    "Enum {class_text} must implement {abstract_count} abstract method{plural_suffix} ({listed_text})"
                )
            } else if compiled_class.is_anonymous {
                format!(
                    "Class {class_text} must implement {abstract_count} abstract method{plural_suffix} ({listed_text})"
                )
            } else {
                format!(
                    "Class {class_text} contains {abstract_count} abstract method{plural_suffix} and must therefore be declared abstract or implement the remaining method{plural_suffix} ({listed_text})"
                )
            };
            return Err(make_failure(error_message, class_line));
        }
    }
    let find_magic = |lower_method: &[u8]| -> Option<Rc<RuntimeMethod>> {
        method_map.get(lower_method).cloned()
    };
    let magic_method_set = MagicMethodSet {
        constructor_method: find_magic(b"__construct"),
        destructor_method: find_magic(b"__destruct"),
        get_method: find_magic(b"__get"),
        set_method: find_magic(b"__set"),
        isset_method: find_magic(b"__isset"),
        unset_method: find_magic(b"__unset"),
        call_method: find_magic(b"__call"),
        call_static_method: find_magic(b"__callstatic"),
        to_string_method: find_magic(b"__tostring"),
        clone_method: find_magic(b"__clone"),
    };
    if compiled_class.class_flavor == ClassFlavor::Enum {
        for forbidden_name in [
            &b"__construct"[..],
            b"__destruct",
            b"__clone",
            b"__get",
            b"__set",
            b"__unset",
            b"__isset",
            b"__tostring",
            b"__debuginfo",
            b"__serialize",
            b"__unserialize",
            b"__sleep",
            b"__wakeup",
            b"__set_state",
        ] {
            if let Some(forbidden_method) = method_map.get(forbidden_name) {
                return Err(make_failure(
                    format!(
                        "Enum {class_text} cannot include magic method {}",
                        forbidden_method.method_name.convert_to_lossy_text()
                    ),
                    class_line,
                ));
            }
        }
    }
    // A class with `__toString` implements `Stringable` (PHP 8).
    if magic_method_set.to_string_method.is_some()
        && !compiled_class
            .class_name
            .eq_ignore_ascii_case(b"Stringable")
    {
        ancestor_name_set.insert(b"stringable".to_vec());
    }
    let interface_name_items = collect_interface_names(&link_input, compiled_class);
    let trait_name_items = link_input
        .trait_items
        .iter()
        .map(|trait_class| trait_class.class_name.clone())
        .collect();
    let has_hooked_property = property_map
        .values()
        .any(|runtime_property| runtime_property.has_hook());
    if let Some(parent_class) = &parent_class
        && parent_class.is_readonly != compiled_class.is_readonly
    {
        let (own_word, parent_word) = if compiled_class.is_readonly {
            ("Readonly", "non-readonly")
        } else {
            ("Non-readonly", "readonly")
        };
        return Err(make_failure(
            format!(
                "{own_word} class {class_text} cannot extend {parent_word} class {}",
                parent_class.get_name_text()
            ),
            class_line,
        ));
    }
    Ok(RuntimeClass {
        class_id,
        class_name,
        lower_name,
        class_flavor: compiled_class.class_flavor,
        is_abstract: compiled_class.is_abstract,
        is_final: compiled_class.is_final,
        allows_dynamic_properties,
        parent_class,
        ancestor_name_set,
        interface_name_items,
        trait_name_items,
        method_map,
        method_order_items,
        constant_map,
        property_map,
        layout_items,
        static_property_map,
        default_table: RefCell::new(None),
        is_initialized: Cell::new(false),
        case_table_state: Cell::new(CaseTableState::Pending),
        source_key: link_input.source_key,
        declared_path: link_input.declared_path,
        declared_line: class_line,
        magic_method_set,
        enum_backing: compiled_class.enum_backing,
        enum_case_items,
        has_hooked_property,
        is_readonly: compiled_class.is_readonly,
    })
}

/// PHP's checks on `insteadof` and `as` rules
/// (`zend_traits_init_trait_structures`).
fn check_trait_rule_items(
    compiled_class: &CompiledClass,
    trait_items: &[Rc<RuntimeClass>],
    class_text: &str,
    find_class_name: &ClassNameFinder<'_>,
) -> Result<(), String> {
    let find_used_trait = |trait_name: &[u8]| -> Result<Rc<RuntimeClass>, String> {
        if let Some(trait_class) = trait_items
            .iter()
            .find(|trait_class| trait_class.lower_name.eq_ignore_ascii_case(trait_name))
        {
            return Ok(trait_class.clone());
        }
        Err(match find_class_name(trait_name) {
            None => format!(
                "Could not find trait {}",
                String::from_utf8_lossy(trait_name)
            ),
            Some((found_text, ClassFlavor::Trait)) => {
                format!("Required Trait {found_text} wasn't added to {class_text}")
            }
            Some((found_text, _)) => format!(
                "Class {found_text} is not a trait, Only traits may be used in 'as' and 'insteadof' statements"
            ),
        })
    };
    let mut excluded_pair_set = HashSet::new();
    for rule_item in compiled_class
        .trait_use_items
        .iter()
        .flat_map(|trait_use_info| trait_use_info.rule_items.iter())
    {
        match rule_item {
            TraitRule::Exclude {
                trait_name,
                method_name,
                excluded_trait_items,
            } => {
                for excluded_name in excluded_trait_items {
                    if !excluded_pair_set.insert((
                        excluded_name.to_ascii_lowercase(),
                        method_name.to_ascii_lowercase(),
                    )) {
                        return Err(format!(
                            "Failed to evaluate a trait precedence ({}). Method of trait {} was defined to be excluded multiple times",
                            String::from_utf8_lossy(method_name),
                            String::from_utf8_lossy(excluded_name)
                        ));
                    }
                }
                let trait_class = find_used_trait(trait_name)?;
                let method_text = String::from_utf8_lossy(method_name);
                if !trait_class
                    .method_map
                    .contains_key(&method_name.to_ascii_lowercase())
                {
                    return Err(format!(
                        "A precedence rule was defined for {}::{method_text} but this method does not exist",
                        trait_class.get_name_text()
                    ));
                }
                for excluded_name in excluded_trait_items {
                    let excluded_class = find_used_trait(excluded_name)?;
                    if excluded_class.class_id == trait_class.class_id {
                        return Err(format!(
                            "Inconsistent insteadof definition. The method {method_text} is to be used from {}, but {} is also on the exclude list",
                            trait_class.get_name_text(),
                            trait_class.get_name_text()
                        ));
                    }
                }
            }
            TraitRule::Alias {
                trait_name,
                method_name,
                alias_name,
                ..
            } => {
                let lower_method = method_name.to_ascii_lowercase();
                let method_text = String::from_utf8_lossy(method_name);
                if let Some(trait_name) = trait_name {
                    let trait_class = find_used_trait(trait_name)?;
                    if !trait_class.method_map.contains_key(&lower_method) {
                        return Err(format!(
                            "An alias was defined for {}::{method_text} but this method does not exist",
                            trait_class.get_name_text()
                        ));
                    }
                    continue;
                }
                let owner_items: Vec<&Rc<RuntimeClass>> = trait_items
                    .iter()
                    .filter(|trait_class| trait_class.method_map.contains_key(&lower_method))
                    .collect();
                match owner_items.as_slice() {
                    [] => {
                        return Err(match alias_name {
                            Some(alias_name) => format!(
                                "An alias ({}) was defined for method {method_text}(), but this method does not exist",
                                String::from_utf8_lossy(alias_name)
                            ),
                            None => format!(
                                "The modifiers of the trait method {method_text}() are changed, but this method does not exist. Error"
                            ),
                        });
                    }
                    [_] => {}
                    [first_owner, second_owner, ..] => {
                        let first_text = first_owner.get_name_text();
                        let second_text = second_owner.get_name_text();
                        return Err(format!(
                            "An alias was defined for method {method_text}(), which exists in both {first_text} and {second_text}. Use {first_text}::{method_text} or {second_text}::{method_text} to resolve the ambiguity"
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

/// The methods the class's traits bring, after `insteadof` and `as`
/// rules: each with the name it gets and its visibility.
fn collect_trait_methods(
    compiled_class: &CompiledClass,
    trait_items: &[Rc<RuntimeClass>],
) -> Vec<TraitMethodCandidate> {
    let rule_items: Vec<&TraitRule> = compiled_class
        .trait_use_items
        .iter()
        .flat_map(|trait_use_info| trait_use_info.rule_items.iter())
        .collect();
    let mut candidate_items = Vec::new();
    for trait_class in trait_items {
        for lower_method in &trait_class.method_order_items {
            let source_method = &trait_class.method_map[lower_method];
            let is_rule_target = |trait_name: Option<&[u8]>, method_name: &[u8]| {
                method_name.eq_ignore_ascii_case(lower_method)
                    && trait_name.is_none_or(|trait_name| {
                        trait_name.eq_ignore_ascii_case(&trait_class.lower_name)
                    })
            };
            let mut visibility = source_method.visibility;
            let mut is_final_method = source_method.is_final;
            for rule_item in &rule_items {
                if let TraitRule::Alias {
                    trait_name,
                    method_name,
                    alias_name,
                    alias_visibility,
                    is_final,
                } = rule_item
                    && is_rule_target(trait_name.as_deref(), method_name)
                {
                    match alias_name {
                        Some(alias_name) => candidate_items.push(TraitMethodCandidate {
                            lower_name: alias_name.to_ascii_lowercase(),
                            method_name: PhpString::from(&alias_name[..]),
                            trait_class: trait_class.clone(),
                            source_method: source_method.clone(),
                            visibility: alias_visibility.unwrap_or(source_method.visibility),
                            is_final: *is_final || source_method.is_final,
                        }),
                        None => {
                            if let Some(alias_visibility) = alias_visibility {
                                visibility = *alias_visibility;
                            }
                            is_final_method |= *is_final;
                        }
                    }
                }
            }
            let is_excluded = rule_items.iter().any(|rule_item| {
                matches!(rule_item, TraitRule::Exclude {
                    method_name,
                    excluded_trait_items,
                    ..
                } if method_name.eq_ignore_ascii_case(lower_method)
                    && excluded_trait_items.iter().any(|excluded_trait| {
                        excluded_trait.eq_ignore_ascii_case(&trait_class.lower_name)
                    }))
            });
            if !is_excluded {
                candidate_items.push(TraitMethodCandidate {
                    lower_name: lower_method.clone(),
                    method_name: source_method.method_name.clone(),
                    trait_class: trait_class.clone(),
                    source_method: source_method.clone(),
                    visibility,
                    is_final: is_final_method,
                });
            }
        }
    }
    candidate_items
}

/// Adds a method, checking it against the one it overrides.
fn insert_method(
    method_map: &mut FastHashMap<Vec<u8>, Rc<RuntimeMethod>>,
    method_order_items: &mut Vec<Vec<u8>>,
    lower_method: Vec<u8>,
    runtime_method: Rc<RuntimeMethod>,
    class_text: &str,
) -> Result<(), String> {
    match method_map.get(&lower_method) {
        Some(parent_method) => check_method_override(parent_method, &runtime_method, class_text)?,
        None => method_order_items.push(lower_method.clone()),
    }
    method_map.insert(lower_method, runtime_method);
    Ok(())
}

/// The root class of a method that may override an inherited one.
fn find_root_class_id(
    method_map: &FastHashMap<Vec<u8>, Rc<RuntimeMethod>>,
    lower_method: &[u8],
    class_id: u32,
) -> u32 {
    method_map
        .get(lower_method)
        .filter(|parent_method| parent_method.visibility != MemberVisibility::Private)
        .map_or(class_id, |parent_method| parent_method.root_class_id)
}

/// Whether an abstract property hook (`$name::get`) is implemented: the
/// class has a non-abstract property of that name with storage, or with
/// that hook.
fn is_hook_implemented(
    runtime_method: &RuntimeMethod,
    property_map: &FastHashMap<Vec<u8>, Rc<RuntimeProperty>>,
) -> bool {
    let method_name = runtime_method.method_name.get_byte_slice();
    let Some(name_rest) = method_name.strip_prefix(b"$") else {
        return false;
    };
    let Some(split_index) = name_rest
        .windows(2)
        .rposition(|name_pair| name_pair == b"::")
    else {
        return false;
    };
    let (property_name, hook_word) = (&name_rest[..split_index], &name_rest[split_index + 2..]);
    let Some(runtime_property) = property_map.get(property_name) else {
        return false;
    };
    if runtime_property.is_abstract {
        return false;
    }
    let hook_method = if hook_word.eq_ignore_ascii_case(b"get") {
        &runtime_property.get_hook
    } else {
        &runtime_property.set_hook
    };
    !runtime_property.is_virtual || hook_method.as_ref().is_some_and(|hook| !hook.is_abstract)
}

/// Whether two method bodies are the same code (a trait used through two
/// other traits brings the same method twice).
fn is_same_body(first_body: &MethodBody, second_body: &MethodBody) -> bool {
    match (first_body, second_body) {
        (MethodBody::Compiled(first_handle), MethodBody::Compiled(second_handle)) => {
            first_handle.get_cache_key() == second_handle.get_cache_key()
        }
        (MethodBody::Builtin(first_function), MethodBody::Builtin(second_function)) => {
            first_function == second_function
        }
        _ => false,
    }
}

/// Whether a class's property and a trait's property of the same name are
/// compatible: same visibility, same kind and the same default.
fn is_same_property_declaration(
    first_declaration: &PropertyDeclaration,
    second_declaration: &PropertyDeclaration,
) -> bool {
    first_declaration.visibility == second_declaration.visibility
        && first_declaration.is_static == second_declaration.is_static
        && is_same_default(
            first_declaration.initializer_handle.as_ref(),
            second_declaration.initializer_handle.as_ref(),
        )
}

/// Whether two defaults are the same. Only literals can be compared
/// before the code runs (PHP evaluates constants here); other
/// expressions are taken as the same.
fn is_same_default(
    first_handle: Option<&FunctionHandle>,
    second_handle: Option<&FunctionHandle>,
) -> bool {
    let read_literal = |initializer_handle: Option<&FunctionHandle>| {
        let Some(initializer_handle) = initializer_handle else {
            return Some(None);
        };
        let compiled_function = initializer_handle.get_function();
        match compiled_function.instruction_items.as_slice() {
            [
                nphp_compiler::bytecode::Instruction::Return {
                    value_operand: Some(nphp_compiler::bytecode::Operand::Constant(constant_index)),
                },
            ] => Some(Some(
                compiled_function.constant_items[*constant_index as usize].clone(),
            )),
            _ => None,
        }
    };
    match (read_literal(first_handle), read_literal(second_handle)) {
        (Some(first_literal), Some(second_literal)) => first_literal == second_literal,
        _ => true,
    }
}

/// The checks for a method that overrides (or implements) another.
fn check_method_override(
    parent_method: &RuntimeMethod,
    child_method: &RuntimeMethod,
    class_text: &str,
) -> Result<(), String> {
    // A private method isn't inherited, so it can't be overridden.
    if parent_method.visibility == MemberVisibility::Private {
        return Ok(());
    }
    let parent_text = parent_method.declaring_class_name.convert_to_lossy_text();
    let method_text = parent_method.method_name.convert_to_lossy_text();
    if parent_method.is_final {
        return Err(format!(
            "Cannot override final method {parent_text}::{method_text}()"
        ));
    }
    if parent_method.is_static && !child_method.is_static {
        return Err(format!(
            "Cannot make static method {parent_text}::{method_text}() non static in class {class_text}"
        ));
    }
    if !parent_method.is_static && child_method.is_static {
        return Err(format!(
            "Cannot make non static method {parent_text}::{method_text}() static in class {class_text}"
        ));
    }
    if !parent_method.is_abstract && child_method.is_abstract {
        return Err(format!(
            "Cannot make non abstract method {parent_text}::{method_text}() abstract in class {class_text}"
        ));
    }
    // A constructor may restrict a non-abstract parent constructor's
    // access (php-src's `do_inheritance_check_on_method()`).
    let is_free_constructor = child_method
        .method_name
        .get_byte_slice()
        .eq_ignore_ascii_case(b"__construct")
        && !parent_method.is_abstract;
    if !is_free_constructor
        && is_visibility_narrower(child_method.visibility, parent_method.visibility)
    {
        return Err(format!(
            "Access level to {}::{}() must be {} (as in class {parent_text}){}",
            get_display_class_name(&child_method.declaring_class_name),
            child_method.method_name.convert_to_lossy_text(),
            get_visibility_word(parent_method.visibility),
            get_weaker_suffix(parent_method.visibility)
        ));
    }
    Ok(())
}

/// Whether `child_visibility` is more restrictive than
/// `parent_visibility`.
fn is_visibility_narrower(
    child_visibility: MemberVisibility,
    parent_visibility: MemberVisibility,
) -> bool {
    let rank_visibility = |visibility: MemberVisibility| match visibility {
        MemberVisibility::Public => 0,
        MemberVisibility::Protected => 1,
        MemberVisibility::Private => 2,
    };
    rank_visibility(child_visibility) > rank_visibility(parent_visibility)
}

fn get_weaker_suffix(parent_visibility: MemberVisibility) -> &'static str {
    if parent_visibility == MemberVisibility::Public {
        ""
    } else {
        " or weaker"
    }
}

/// The name of the class that declared an inherited static property.
fn find_static_owner_name(
    parent_class: &RuntimeClass,
    static_property: &RuntimeStaticProperty,
) -> String {
    let mut current_class = Some(parent_class);
    while let Some(candidate_class) = current_class {
        if candidate_class.class_id == static_property.declaring_class_id {
            return candidate_class.get_name_text();
        }
        current_class = candidate_class.parent_class.as_deref();
    }
    parent_class.get_name_text()
}
