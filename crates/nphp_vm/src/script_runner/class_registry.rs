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

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use nphp_compiler::bytecode::{ClassFlavor, CompiledClass, MemberVisibility};
use nphp_runtime::{PhpArray, PhpReference, PhpString, PhpValue};

use super::FunctionHandle;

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
    /// Methods by lowercase name, inherited ones included.
    pub(super) method_map: HashMap<Vec<u8>, Rc<RuntimeMethod>>,
    /// Lowercase method names in declaration order (parents first).
    pub(super) method_order_items: Vec<Vec<u8>>,
    /// Class constants by name (case-sensitive).
    pub(super) constant_map: HashMap<Vec<u8>, Rc<RuntimeConstant>>,
    /// Instance properties by name, inherited ones included (a parent's
    /// private property too, which other classes see as undeclared).
    pub(super) property_map: HashMap<Vec<u8>, Rc<RuntimeProperty>>,
    /// The instance properties in the order a new object has them.
    pub(super) layout_items: Vec<Rc<RuntimeProperty>>,
    /// Static properties by name; an inherited one is shared with the
    /// parent.
    pub(super) static_property_map: HashMap<Vec<u8>, Rc<RuntimeStaticProperty>>,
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
    pub(super) function_handle: FunctionHandle,
    pub(super) declaring_class_id: u32,
    pub(super) declaring_class_name: PhpString,
    /// The class of the first declaration this method overrides (itself
    /// when it overrides nothing): `protected` is checked against it.
    pub(super) root_class_id: u32,
    pub(super) visibility: MemberVisibility,
    pub(super) is_static: bool,
    pub(super) is_abstract: bool,
    pub(super) is_final: bool,
}

pub(super) struct RuntimeProperty {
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
}

pub(super) struct RuntimeStaticProperty {
    pub(super) declaring_class_id: u32,
    /// The property's position among its class's declarations.
    pub(super) declaration_index: usize,
    pub(super) visibility: MemberVisibility,
    /// The value; `A::$x = &$y` binds it to another cell.
    pub(super) value_cell: RefCell<PhpReference>,
    pub(super) initializer_handle: Option<FunctionHandle>,
}

pub(super) struct RuntimeConstant {
    pub(super) declaring_class_id: u32,
    pub(super) declaring_class_name: PhpString,
    pub(super) visibility: MemberVisibility,
    pub(super) is_final: bool,
    pub(super) value_state: RefCell<ConstantState>,
    pub(super) initializer_handle: FunctionHandle,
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
}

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

    pub(super) fn get_name_text(&self) -> String {
        self.class_name.convert_to_lossy_text()
    }
}

/// The predefined `stdClass`: no members, dynamic properties allowed.
pub(super) fn create_standard_class(class_id: u32) -> RuntimeClass {
    RuntimeClass {
        class_id,
        class_name: PhpString::from("stdClass"),
        lower_name: b"stdclass".to_vec(),
        class_flavor: ClassFlavor::Class,
        is_abstract: false,
        is_final: false,
        allows_dynamic_properties: true,
        parent_class: None,
        ancestor_name_set: HashSet::from([b"stdclass".to_vec()]),
        method_map: HashMap::new(),
        method_order_items: Vec::new(),
        constant_map: HashMap::new(),
        property_map: HashMap::new(),
        layout_items: Vec::new(),
        static_property_map: HashMap::new(),
        default_table: RefCell::new(Some(PhpArray::create_empty())),
        is_initialized: Cell::new(true),
        source_key: (0, u32::MAX),
        declared_path: Rc::from(""),
        declared_line: 0,
        magic_method_set: MagicMethodSet::default(),
    }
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

/// Resolves a class's inheritance, as php-src's `zend_do_inheritance`
/// and interface binding do.
pub(super) fn link_class(link_input: ClassLinkInput<'_>) -> Result<RuntimeClass, LinkFailure> {
    let compiled_class = link_input.compiled_class;
    let class_id = link_input.class_id;
    let class_name = PhpString::from(&compiled_class.class_name[..]);
    let class_text = class_name.convert_to_lossy_text();
    let class_line = compiled_class.declared_line;
    let lower_name = compiled_class.class_name.to_ascii_lowercase();
    let make_failure = |error_message: String, line_number: u32| LinkFailure {
        error_message,
        line_number,
    };
    let parent_class = link_input.parent_class.clone();
    let mut ancestor_name_set = HashSet::from([lower_name.clone()]);
    let mut method_map = HashMap::new();
    let mut method_order_items = Vec::new();
    let mut constant_map = HashMap::new();
    let mut property_map = HashMap::new();
    let mut layout_items = Vec::new();
    let mut static_property_map = HashMap::new();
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

    // Constants.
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
        constant_map.insert(
            constant_name,
            Rc::new(RuntimeConstant {
                declaring_class_id: class_id,
                declaring_class_name: class_name.clone(),
                visibility: constant_info.visibility,
                is_final: constant_info.is_final,
                value_state: RefCell::new(ConstantState::Pending),
                initializer_handle: (link_input.make_function_handle)(
                    constant_info.initializer_index,
                ),
            }),
        );
    }
    for interface_class in &link_input.interface_items {
        for (constant_name, runtime_constant) in &interface_class.constant_map {
            constant_map
                .entry(constant_name.clone())
                .or_insert_with(|| runtime_constant.clone());
        }
    }

    // Properties.
    for (declaration_index, property_info) in compiled_class.property_items.iter().enumerate() {
        let property_name = property_info.property_name.to_vec();
        let property_text = String::from_utf8_lossy(&property_name).into_owned();
        let initializer_handle = property_info
            .initializer_index
            .map(|initializer_index| (link_input.make_function_handle)(initializer_index));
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
                if property_info.is_static {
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
                if !property_info.is_static {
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
            && is_visibility_narrower(property_info.visibility, *parent_visibility)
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
        if property_info.is_static {
            static_property_map.insert(
                property_name,
                Rc::new(RuntimeStaticProperty {
                    declaring_class_id: class_id,
                    declaration_index,
                    visibility: property_info.visibility,
                    value_cell: RefCell::new(PhpReference::create_reference(PhpValue::Null)),
                    initializer_handle,
                }),
            );
            continue;
        }
        let runtime_property = Rc::new(RuntimeProperty {
            table_key: make_table_key(
                &property_name,
                property_info.visibility,
                &compiled_class.class_name,
            ),
            declaring_class_id: class_id,
            declaring_class_name: class_name.clone(),
            root_class_id: parent_instance
                .as_ref()
                .map_or(class_id, |parent_property| parent_property.root_class_id),
            visibility: property_info.visibility,
            initializer_handle,
        });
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

    // Methods.
    for method_info in &compiled_class.method_items {
        let lower_method = method_info.method_name.to_ascii_lowercase();
        let function_handle = (link_input.make_function_handle)(method_info.function_index);
        let method_line = function_handle.get_function().declared_line;
        let root_class_id = method_map
            .get(&lower_method)
            .filter(|parent_method: &&Rc<RuntimeMethod>| {
                parent_method.visibility != MemberVisibility::Private
            })
            .map_or(class_id, |parent_method| parent_method.root_class_id);
        let runtime_method = Rc::new(RuntimeMethod {
            method_name: PhpString::from(&method_info.method_name[..]),
            function_handle,
            declaring_class_id: class_id,
            declaring_class_name: class_name.clone(),
            root_class_id,
            visibility: method_info.visibility,
            is_static: method_info.is_static,
            is_abstract: method_info.is_abstract,
            is_final: method_info.is_final,
        });
        match method_map.get(&lower_method) {
            Some(parent_method) => {
                check_method_override(parent_method, &runtime_method, &class_text)
                    .map_err(|error_message| make_failure(error_message, method_line))?;
            }
            None => method_order_items.push(lower_method.clone()),
        }
        method_map.insert(lower_method, runtime_method);
    }
    for interface_class in &link_input.interface_items {
        for lower_method in &interface_class.method_order_items {
            let interface_method = &interface_class.method_map[lower_method];
            match method_map.get(lower_method) {
                Some(class_method) => {
                    if !Rc::ptr_eq(class_method, interface_method) {
                        let method_line = class_method.function_handle.get_function().declared_line;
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
    if compiled_class.class_flavor == ClassFlavor::Class && !compiled_class.is_abstract {
        let abstract_name_items: Vec<String> = method_order_items
            .iter()
            .map(|lower_method| &method_map[lower_method])
            .filter(|runtime_method| runtime_method.is_abstract)
            .map(|runtime_method| {
                format!(
                    "{}::{}",
                    runtime_method.declaring_class_name.convert_to_lossy_text(),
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
            return Err(make_failure(
                format!(
                    "Class {class_text} contains {abstract_count} abstract method{plural_suffix} and must therefore be declared abstract or implement the remaining method{plural_suffix} ({listed_text})"
                ),
                class_line,
            ));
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
        method_map,
        method_order_items,
        constant_map,
        property_map,
        layout_items,
        static_property_map,
        default_table: RefCell::new(None),
        is_initialized: Cell::new(false),
        source_key: link_input.source_key,
        declared_path: link_input.declared_path,
        declared_line: class_line,
        magic_method_set,
    })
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
    if is_visibility_narrower(child_method.visibility, parent_method.visibility) {
        return Err(format!(
            "Access level to {}::{}() must be {} (as in class {parent_text}){}",
            child_method.declaring_class_name.convert_to_lossy_text(),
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
