//! DOM's computed properties, ported from php-src's property handler
//! tables (`php_dom.c`'s `DOM_REGISTER_PROP_HANDLER` lists) and their
//! read and write functions in `node.c`, `document.c`, `element.c`,
//! `attr.c`, `characterdata.c`, `text.c`, `documenttype.c`, `entity.c`,
//! `notation.c`, `processinginstruction.c`, `entityreference.c` and
//! `parentnode/tree.c`.
//!
//! Each class family has its table in php-src's order (the class's own
//! properties, then the ones merged in from `DOMNode`), which is the
//! order `var_dump()` shows them in.

use std::sync::OnceLock;

use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativePropertyHandler,
    NativeResult, ObjectHandle, PhpString, PhpValue, PropertyCheckKind,
};
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlAttr, xmlDoc, xmlDtd, xmlEntity, xmlNode};

use crate::dom_object::{
    ClassFamily, DomObject, INVALID_STATE_ERR, NAMESPACE_ERR, XML_NAMESPACE_URI,
    XMLNS_NAMESPACE_URI, create_node_value, make_c_text, make_nullable_text, make_text_value,
    raise_dom_error, read_text, take_text,
};
use crate::node_list::{ListKind, create_list_object, read_list_length};
use crate::tree_edit::{remove_all_children, set_attribute_value};

mod modern_table;

/// The handlers the engine calls for every DOM object.
pub(crate) static DOM_PROPERTY_HANDLER: NativePropertyHandler = NativePropertyHandler {
    read_property: read_dom_property,
    write_property: write_dom_property,
    has_property: check_dom_property,
    unset_property: unset_dom_property,
    collect_debug_items: collect_debug_property_items,
    read_dimension: Some(crate::node_list::read_list_dimension),
    replaces_shown_properties: false,
    ..NativePropertyHandler::EMPTY_HANDLER
};

type PropertyGetter = fn(&mut dyn NativeContext, &DomObject) -> NativeResult;
type PropertySetter = fn(&mut dyn NativeContext, &DomObject, PhpValue) -> Result<(), NativeError>;

/// The declared type a written value is checked against (php-src's
/// `zend_verify_property_type()` on the virtual property).
#[derive(Clone, Copy, PartialEq, Eq)]
enum WriteType {
    StringType,
    NullableString,
    BoolType,
    /// `?Dom\\HTMLElement` (`Dom\\Document::$body`).
    NullableHtmlElement,
}

#[derive(Clone, Copy)]
struct PropertyEntry {
    property_name: &'static str,
    /// The class that declares it, as type errors name it.
    declaring_class: &'static str,
    read_value: PropertyGetter,
    write_value: Option<(WriteType, PropertySetter)>,
}

const fn make_entry(
    property_name: &'static str,
    declaring_class: &'static str,
    read_value: PropertyGetter,
) -> PropertyEntry {
    PropertyEntry {
        property_name,
        declaring_class,
        read_value,
        write_value: None,
    }
}

const fn make_writable_entry(
    property_name: &'static str,
    declaring_class: &'static str,
    read_value: PropertyGetter,
    write_type: WriteType,
    write_value: PropertySetter,
) -> PropertyEntry {
    PropertyEntry {
        property_name,
        declaring_class,
        read_value,
        write_value: Some((write_type, write_value)),
    }
}

const NODE_ENTRY_ITEMS: &[PropertyEntry] = &[
    make_entry("nodeName", "DOMNode", read_node_name),
    make_writable_entry(
        "nodeValue",
        "DOMNode",
        read_node_value,
        WriteType::NullableString,
        write_node_value,
    ),
    make_entry("nodeType", "DOMNode", read_node_type),
    make_entry("parentNode", "DOMNode", read_parent_node),
    make_entry("parentElement", "DOMNode", read_parent_element),
    make_entry("childNodes", "DOMNode", read_child_nodes),
    make_entry("firstChild", "DOMNode", read_first_child),
    make_entry("lastChild", "DOMNode", read_last_child),
    make_entry("previousSibling", "DOMNode", read_previous_sibling),
    make_entry("nextSibling", "DOMNode", read_next_sibling),
    make_entry("attributes", "DOMNode", read_node_attributes),
    make_entry("isConnected", "DOMNode", read_is_connected),
    make_entry("ownerDocument", "DOMNode", read_owner_document),
    make_entry("namespaceURI", "DOMNode", read_namespace_uri),
    make_writable_entry(
        "prefix",
        "DOMNode",
        read_node_prefix,
        WriteType::StringType,
        write_node_prefix,
    ),
    make_entry("localName", "DOMNode", read_local_name),
    make_entry("baseURI", "DOMNode", read_base_uri),
    make_writable_entry(
        "textContent",
        "DOMNode",
        read_text_content,
        WriteType::StringType,
        write_text_content,
    ),
];

const NAMESPACE_NODE_ENTRY_ITEMS: &[PropertyEntry] = &[
    make_entry("nodeName", "DOMNameSpaceNode", read_node_name),
    make_entry("nodeValue", "DOMNameSpaceNode", read_node_value),
    make_entry("nodeType", "DOMNameSpaceNode", read_node_type),
    make_entry("prefix", "DOMNameSpaceNode", read_node_prefix),
    make_entry("localName", "DOMNameSpaceNode", read_local_name),
    make_entry("namespaceURI", "DOMNameSpaceNode", read_namespace_uri),
    make_entry("isConnected", "DOMNameSpaceNode", read_is_connected),
    make_entry("ownerDocument", "DOMNameSpaceNode", read_owner_document),
    make_entry("parentNode", "DOMNameSpaceNode", read_parent_node),
    make_entry("parentElement", "DOMNameSpaceNode", read_parent_element),
];

const FRAGMENT_OWN_ITEMS: &[PropertyEntry] = &[
    make_entry(
        "firstElementChild",
        "DOMDocumentFragment",
        read_first_element_child,
    ),
    make_entry(
        "lastElementChild",
        "DOMDocumentFragment",
        read_last_element_child,
    ),
    make_entry(
        "childElementCount",
        "DOMDocumentFragment",
        read_child_element_count,
    ),
];

const DOCUMENT_OWN_ITEMS: &[PropertyEntry] = &[
    make_entry("doctype", "DOMDocument", read_document_doctype),
    make_entry("implementation", "DOMDocument", read_implementation),
    make_entry("documentElement", "DOMDocument", read_document_element),
    make_entry("actualEncoding", "DOMDocument", read_actual_encoding),
    make_writable_entry(
        "encoding",
        "DOMDocument",
        read_document_encoding,
        WriteType::NullableString,
        write_document_encoding,
    ),
    make_entry("xmlEncoding", "DOMDocument", read_document_encoding),
    make_writable_entry(
        "standalone",
        "DOMDocument",
        read_document_standalone,
        WriteType::BoolType,
        write_document_standalone,
    ),
    make_writable_entry(
        "xmlStandalone",
        "DOMDocument",
        read_document_standalone,
        WriteType::BoolType,
        write_document_standalone,
    ),
    make_writable_entry(
        "version",
        "DOMDocument",
        read_document_version,
        WriteType::NullableString,
        write_document_version,
    ),
    make_writable_entry(
        "xmlVersion",
        "DOMDocument",
        read_document_version,
        WriteType::NullableString,
        write_document_version,
    ),
    make_writable_entry(
        "strictErrorChecking",
        "DOMDocument",
        read_strict_error_checking,
        WriteType::BoolType,
        write_strict_error_checking,
    ),
    make_writable_entry(
        "documentURI",
        "DOMDocument",
        read_document_uri,
        WriteType::NullableString,
        write_document_uri,
    ),
    make_entry("config", "DOMDocument", read_document_config),
    make_writable_entry(
        "formatOutput",
        "DOMDocument",
        read_format_output,
        WriteType::BoolType,
        write_format_output,
    ),
    make_writable_entry(
        "validateOnParse",
        "DOMDocument",
        read_validate_on_parse,
        WriteType::BoolType,
        write_validate_on_parse,
    ),
    make_writable_entry(
        "resolveExternals",
        "DOMDocument",
        read_resolve_externals,
        WriteType::BoolType,
        write_resolve_externals,
    ),
    make_writable_entry(
        "preserveWhiteSpace",
        "DOMDocument",
        read_preserve_white_space,
        WriteType::BoolType,
        write_preserve_white_space,
    ),
    make_writable_entry(
        "recover",
        "DOMDocument",
        read_recover_errors,
        WriteType::BoolType,
        write_recover_errors,
    ),
    make_writable_entry(
        "substituteEntities",
        "DOMDocument",
        read_substitute_entities,
        WriteType::BoolType,
        write_substitute_entities,
    ),
    make_entry("firstElementChild", "DOMDocument", read_first_element_child),
    make_entry("lastElementChild", "DOMDocument", read_last_element_child),
    make_entry("childElementCount", "DOMDocument", read_child_element_count),
];

const LIST_ENTRY_ITEMS: &[PropertyEntry] =
    &[make_entry("length", "DOMNodeList", read_list_length_value)];

const MAP_ENTRY_ITEMS: &[PropertyEntry] = &[make_entry(
    "length",
    "DOMNamedNodeMap",
    read_list_length_value,
)];

const CHARACTER_DATA_OWN_ITEMS: &[PropertyEntry] = &[
    make_writable_entry(
        "data",
        "DOMCharacterData",
        read_character_data,
        WriteType::StringType,
        write_character_data,
    ),
    make_entry("length", "DOMCharacterData", read_character_length),
    make_entry(
        "previousElementSibling",
        "DOMCharacterData",
        read_previous_element_sibling,
    ),
    make_entry(
        "nextElementSibling",
        "DOMCharacterData",
        read_next_element_sibling,
    ),
];

const ATTR_OWN_ITEMS: &[PropertyEntry] = &[
    make_entry("name", "DOMAttr", read_attr_name),
    make_entry("specified", "DOMAttr", read_attr_specified),
    make_writable_entry(
        "value",
        "DOMAttr",
        read_attr_value,
        WriteType::StringType,
        write_attr_value,
    ),
    make_entry("ownerElement", "DOMAttr", read_owner_element),
    make_entry("schemaTypeInfo", "DOMAttr", read_null_value),
];

const ELEMENT_OWN_ITEMS: &[PropertyEntry] = &[
    make_entry("tagName", "DOMElement", read_tag_name),
    make_writable_entry(
        "className",
        "DOMElement",
        read_class_name,
        WriteType::StringType,
        write_class_name,
    ),
    make_writable_entry(
        "id",
        "DOMElement",
        read_element_id,
        WriteType::StringType,
        write_element_id,
    ),
    make_entry("schemaTypeInfo", "DOMElement", read_null_value),
    make_entry("firstElementChild", "DOMElement", read_first_element_child),
    make_entry("lastElementChild", "DOMElement", read_last_element_child),
    make_entry("childElementCount", "DOMElement", read_child_element_count),
    make_entry(
        "previousElementSibling",
        "DOMElement",
        read_previous_element_sibling,
    ),
    make_entry(
        "nextElementSibling",
        "DOMElement",
        read_next_element_sibling,
    ),
];

const TEXT_OWN_ITEMS: &[PropertyEntry] = &[make_entry("wholeText", "DOMText", read_whole_text)];

const DOCUMENT_TYPE_OWN_ITEMS: &[PropertyEntry] = &[
    make_entry("name", "DOMDocumentType", read_doctype_name),
    make_entry("entities", "DOMDocumentType", read_doctype_entities),
    make_entry("notations", "DOMDocumentType", read_doctype_notations),
    make_entry("publicId", "DOMDocumentType", read_doctype_public_id),
    make_entry("systemId", "DOMDocumentType", read_doctype_system_id),
    make_entry("internalSubset", "DOMDocumentType", read_internal_subset),
];

const NOTATION_OWN_ITEMS: &[PropertyEntry] = &[
    make_entry("publicId", "DOMNotation", read_notation_public_id),
    make_entry("systemId", "DOMNotation", read_notation_system_id),
];

const ENTITY_OWN_ITEMS: &[PropertyEntry] = &[
    make_entry("publicId", "DOMEntity", read_entity_public_id),
    make_entry("systemId", "DOMEntity", read_entity_system_id),
    make_entry("notationName", "DOMEntity", read_entity_notation_name),
    make_entry("actualEncoding", "DOMEntity", read_entity_actual_encoding),
    make_entry("encoding", "DOMEntity", read_entity_encoding),
    make_entry("version", "DOMEntity", read_entity_version),
];

const PROCESSING_INSTRUCTION_OWN_ITEMS: &[PropertyEntry] = &[
    make_entry("target", "DOMProcessingInstruction", read_pi_target),
    make_writable_entry(
        "data",
        "DOMProcessingInstruction",
        read_character_data,
        WriteType::StringType,
        write_character_data,
    ),
];

const XPATH_ENTRY_ITEMS: &[PropertyEntry] = &[
    make_entry("document", "DOMXPath", crate::xpath::read_xpath_document),
    make_writable_entry(
        "registerNodeNamespaces",
        "DOMXPath",
        crate::xpath::read_register_node_namespaces,
        WriteType::BoolType,
        crate::xpath::write_register_node_namespaces,
    ),
];

/// php-src's `zend_hash_merge()`: the own entries, then the inherited
/// ones they don't have.
fn merge_entry_items(
    own_items: &[PropertyEntry],
    inherited_items: &[PropertyEntry],
) -> Vec<PropertyEntry> {
    let mut merged_items = own_items.to_vec();
    for inherited_entry in inherited_items {
        if !merged_items
            .iter()
            .any(|own_entry| own_entry.property_name == inherited_entry.property_name)
        {
            merged_items.push(*inherited_entry);
        }
    }
    merged_items
}

/// The property table of an object: its class family's, the modern
/// one for `Dom\\` classes.
fn find_object_table(dom_object: &DomObject) -> &'static [PropertyEntry] {
    let dom_payload = dom_object.read_payload();
    if dom_payload.is_modern {
        return modern_table::find_modern_table(dom_payload.class_family, dom_object.get_node());
    }
    find_entry_table(dom_payload.class_family)
}

/// The property table of a class family.
fn find_entry_table(class_family: ClassFamily) -> &'static [PropertyEntry] {
    static FRAGMENT_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    static DOCUMENT_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    static CHARACTER_DATA_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    static ATTR_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    static ELEMENT_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    static TEXT_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    static DOCUMENT_TYPE_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    static NOTATION_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    static ENTITY_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    static ENTITY_REFERENCE_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    static PROCESSING_INSTRUCTION_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    match class_family {
        ClassFamily::Node => NODE_ENTRY_ITEMS,
        ClassFamily::NamespaceNode => NAMESPACE_NODE_ENTRY_ITEMS,
        ClassFamily::DocumentFragment => {
            FRAGMENT_TABLE.get_or_init(|| merge_entry_items(FRAGMENT_OWN_ITEMS, NODE_ENTRY_ITEMS))
        }
        ClassFamily::Document => {
            DOCUMENT_TABLE.get_or_init(|| merge_entry_items(DOCUMENT_OWN_ITEMS, NODE_ENTRY_ITEMS))
        }
        ClassFamily::NodeList => LIST_ENTRY_ITEMS,
        ClassFamily::NamedNodeMap => MAP_ENTRY_ITEMS,
        ClassFamily::CharacterData => CHARACTER_DATA_TABLE
            .get_or_init(|| merge_entry_items(CHARACTER_DATA_OWN_ITEMS, NODE_ENTRY_ITEMS)),
        ClassFamily::Attr => {
            ATTR_TABLE.get_or_init(|| merge_entry_items(ATTR_OWN_ITEMS, NODE_ENTRY_ITEMS))
        }
        ClassFamily::Element => {
            ELEMENT_TABLE.get_or_init(|| merge_entry_items(ELEMENT_OWN_ITEMS, NODE_ENTRY_ITEMS))
        }
        ClassFamily::Text => TEXT_TABLE.get_or_init(|| {
            let character_items = merge_entry_items(CHARACTER_DATA_OWN_ITEMS, NODE_ENTRY_ITEMS);
            merge_entry_items(TEXT_OWN_ITEMS, &character_items)
        }),
        ClassFamily::DocumentType => DOCUMENT_TYPE_TABLE
            .get_or_init(|| merge_entry_items(DOCUMENT_TYPE_OWN_ITEMS, NODE_ENTRY_ITEMS)),
        ClassFamily::Notation => {
            NOTATION_TABLE.get_or_init(|| merge_entry_items(NOTATION_OWN_ITEMS, NODE_ENTRY_ITEMS))
        }
        ClassFamily::Entity => {
            ENTITY_TABLE.get_or_init(|| merge_entry_items(ENTITY_OWN_ITEMS, NODE_ENTRY_ITEMS))
        }
        ClassFamily::EntityReference => ENTITY_REFERENCE_TABLE.get_or_init(|| {
            NODE_ENTRY_ITEMS
                .iter()
                .map(|node_entry| match node_entry.property_name {
                    "firstChild" | "lastChild" => {
                        make_entry(node_entry.property_name, "DOMNode", read_reference_child)
                    }
                    "textContent" => make_entry("textContent", "DOMNode", read_reference_text),
                    "childNodes" => make_entry("childNodes", "DOMNode", read_reference_child_nodes),
                    _ => *node_entry,
                })
                .collect()
        }),
        ClassFamily::ProcessingInstruction => PROCESSING_INSTRUCTION_TABLE
            .get_or_init(|| merge_entry_items(PROCESSING_INSTRUCTION_OWN_ITEMS, NODE_ENTRY_ITEMS)),
        ClassFamily::XPath => XPATH_ENTRY_ITEMS,
        ClassFamily::Implementation | ClassFamily::TokenList => &[],
    }
}

fn find_property_entry(
    object_handle: &ObjectHandle,
    property_name: &PhpString,
) -> Option<(DomObject, PropertyEntry)> {
    let dom_object = DomObject::find_dom_object(object_handle)?;
    let entry_table = find_object_table(&dom_object);
    let property_entry = *entry_table.iter().find(|property_entry| {
        property_entry.property_name.as_bytes() == property_name.get_byte_slice()
    })?;
    dom_object.register_node_link();
    Some((dom_object, property_entry))
}

fn read_dom_property(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    property_name: &PhpString,
) -> Option<NativeResult> {
    let (dom_object, property_entry) = find_property_entry(object_handle, property_name)?;
    Some((property_entry.read_value)(native_context, &dom_object))
}

fn write_dom_property(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    property_name: &PhpString,
    new_value: PhpValue,
) -> Option<Result<(), NativeError>> {
    let (dom_object, property_entry) = find_property_entry(object_handle, property_name)?;
    let Some((write_type, write_value)) = property_entry.write_value else {
        return Some(Err(NativeError::create_throw(
            "Error",
            format!(
                "Cannot modify readonly property {}::${}",
                object_handle.get_display_class_name(),
                property_entry.property_name
            ),
        )));
    };
    Some(
        coerce_written_value(native_context, &property_entry, write_type, new_value)
            .and_then(|checked_value| write_value(native_context, &dom_object, checked_value)),
    )
}

/// php-src's `zend_verify_property_type()` for the property's type.
fn coerce_written_value(
    native_context: &mut dyn NativeContext,
    property_entry: &PropertyEntry,
    write_type: WriteType,
    new_value: PhpValue,
) -> Result<PhpValue, NativeError> {
    let new_value = new_value.resolve_reference();
    let type_text = match write_type {
        WriteType::StringType => "string",
        WriteType::NullableString => "?string",
        WriteType::BoolType => "bool",
        WriteType::NullableHtmlElement => "?Dom\\HTMLElement",
    };
    let is_strict = native_context.is_caller_strict();
    let make_type_error = |given_text: &str| {
        NativeError::create_type_error(format!(
            "Cannot assign {given_text} to property {}::${} of type {type_text}",
            property_entry.declaring_class, property_entry.property_name
        ))
    };
    if write_type == WriteType::NullableHtmlElement {
        return match &new_value {
            PhpValue::Null => Ok(PhpValue::Null),
            PhpValue::Object(object_handle)
                if native_context.is_instance_of(object_handle, "Dom\\HTMLElement") =>
            {
                Ok(new_value)
            }
            PhpValue::Object(object_handle) => {
                Err(make_type_error(&object_handle.get_display_class_name()))
            }
            PhpValue::Array(_) => Err(make_type_error("array")),
            scalar_value => Err(make_type_error(describe_scalar_type(scalar_value))),
        };
    }
    match (write_type, &new_value) {
        (WriteType::NullableString, PhpValue::Null) => Ok(PhpValue::Null),
        (WriteType::StringType | WriteType::NullableString, PhpValue::String(_)) => Ok(new_value),
        (WriteType::BoolType, PhpValue::Bool(_)) => Ok(new_value),
        (_, PhpValue::Null) => Err(make_type_error("null")),
        (_, PhpValue::Array(_)) => Err(make_type_error("array")),
        (WriteType::StringType | WriteType::NullableString, PhpValue::Object(object_handle)) => {
            if is_strict || !native_context.has_method(object_handle, "__tostring") {
                return Err(make_type_error(&object_handle.get_display_class_name()));
            }
            Ok(PhpValue::String(
                native_context.convert_to_string(&new_value)?,
            ))
        }
        (WriteType::BoolType | WriteType::NullableHtmlElement, PhpValue::Object(object_handle)) => {
            Err(make_type_error(&object_handle.get_display_class_name()))
        }
        (WriteType::StringType | WriteType::NullableString, scalar_value) => {
            if is_strict {
                return Err(make_type_error(describe_scalar_type(scalar_value)));
            }
            Ok(PhpValue::String(
                native_context.convert_to_string(scalar_value)?,
            ))
        }
        (WriteType::BoolType | WriteType::NullableHtmlElement, scalar_value) => {
            if is_strict {
                return Err(make_type_error(describe_scalar_type(scalar_value)));
            }
            Ok(PhpValue::Bool(native_context.convert_to_bool(scalar_value)))
        }
    }
}

fn describe_scalar_type(scalar_value: &PhpValue) -> &'static str {
    match scalar_value {
        PhpValue::Int(_) => "int",
        PhpValue::Float(_) => "float",
        PhpValue::Bool(_) => "bool",
        PhpValue::String(_) => "string",
        _ => "mixed",
    }
}

fn check_dom_property(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    property_name: &PhpString,
    check_kind: PropertyCheckKind,
) -> Option<Result<bool, NativeError>> {
    let (dom_object, property_entry) = find_property_entry(object_handle, property_name)?;
    Some(
        (property_entry.read_value)(native_context, &dom_object).map(|property_value| {
            match check_kind {
                PropertyCheckKind::IsSet => !matches!(property_value, PhpValue::Null),
                PropertyCheckKind::NotEmpty => native_context.convert_to_bool(&property_value),
            }
        }),
    )
}

fn unset_dom_property(
    _native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    property_name: &PhpString,
) -> Option<Result<(), NativeError>> {
    let (_, property_entry) = find_property_entry(object_handle, property_name)?;
    Some(Err(NativeError::create_throw(
        "Error",
        format!(
            "Cannot unset {}::${}",
            object_handle.get_class_name().convert_to_lossy_text(),
            property_entry.property_name
        ),
    )))
}

thread_local! {
    /// php-src's `DOM_G(suppress_warnings)`: deprecated properties stay
    /// quiet while `var_dump()` reads every property.
    static ARE_WARNINGS_SUPPRESSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// php-src's `dom_get_debug_info_helper()`.
fn collect_debug_property_items(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
) -> Option<Vec<(ArrayKey, PhpValue)>> {
    let dom_object = DomObject::find_dom_object(object_handle)?;
    if native_context.has_method(object_handle, "__debuginfo") {
        return None;
    }
    dom_object.register_node_link();
    let entry_table = find_object_table(&dom_object);
    let mut debug_items = Vec::with_capacity(entry_table.len());
    ARE_WARNINGS_SUPPRESSED.with(|are_suppressed| are_suppressed.set(true));
    let mut first_error = None;
    for property_entry in entry_table {
        if property_entry.property_name == "ownerDocument" && is_documentless(&dom_object) {
            // php-src's read fails without an exception: no entry.
            continue;
        }
        let property_value = match (property_entry.read_value)(native_context, &dom_object) {
            Ok(property_value) => property_value,
            Err(native_error) => {
                if first_error.is_none() {
                    first_error = Some(native_error);
                }
                continue;
            }
        };
        let shown_value = match property_value {
            PhpValue::Object(_) => PhpValue::String(PhpString::from("(object value omitted)")),
            other_value => other_value,
        };
        debug_items.push((
            ArrayKey::String(PhpString::from(property_entry.property_name)),
            shown_value,
        ));
    }
    ARE_WARNINGS_SUPPRESSED.with(|are_suppressed| are_suppressed.set(false));
    if let Some(native_error) = first_error {
        native_context.keep_pending_error(native_error);
    }
    Some(debug_items)
}

/// Whether the object's node has no document (its `ownerDocument` read
/// fails silently in php-src).
fn is_documentless(dom_object: &DomObject) -> bool {
    let node_pointer = dom_object.get_node();
    if node_pointer.is_null() {
        return false;
    }
    // SAFETY: a live node.
    unsafe {
        let node_type = (*node_pointer).type_;
        node_type != libxml2_sys::XML_DOCUMENT_NODE
            && node_type != libxml2_sys::XML_HTML_DOCUMENT_NODE
            && (*node_pointer).doc.is_null()
    }
}

/// php-src's `PHP_DOM_DEPRECATED_PROPERTY()`.
fn report_deprecated_property(native_context: &mut dyn NativeContext, deprecation_text: &str) {
    if !ARE_WARNINGS_SUPPRESSED.with(std::cell::Cell::get) {
        native_context.report_diagnostic(
            nphp_ext_api::DiagnosticLevel::Deprecated,
            deprecation_text.to_string(),
        );
    }
}

/// php-src's `DOM_PROP_NODE()`: the node, or an "Invalid State Error"
/// `DOMException`.
fn read_property_node(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> Result<*mut xmlNode, NativeError> {
    let node_pointer = dom_object.get_node();
    if node_pointer.is_null() {
        raise_dom_error(native_context, INVALID_STATE_ERR, true)?;
    }
    Ok(node_pointer)
}

// ---- helpers shared with the methods ----

/// php-src's `dom_node_get_node_name_attribute_or_element()`.
pub(crate) fn make_qualified_name(node_pointer: *const xmlNode) -> Vec<u8> {
    // SAFETY: the caller passes a live node.
    unsafe {
        let local_name = read_text((*node_pointer).name);
        let namespace_pointer = (*node_pointer).ns;
        if !namespace_pointer.is_null() && !(*namespace_pointer).prefix.is_null() {
            let mut qualified_name = read_text((*namespace_pointer).prefix).to_vec();
            qualified_name.push(b':');
            qualified_name.extend_from_slice(local_name);
            qualified_name
        } else {
            local_name.to_vec()
        }
    }
}

/// php-src's `php_dom_get_content_into_zval()`.
pub(crate) fn read_node_content(
    node_pointer: *const xmlNode,
    is_null_on_failure: bool,
) -> PhpValue {
    // SAFETY: the caller passes a live node.
    unsafe {
        match (*node_pointer).type_ {
            libxml2_sys::XML_TEXT_NODE
            | libxml2_sys::XML_CDATA_SECTION_NODE
            | libxml2_sys::XML_PI_NODE
            | libxml2_sys::XML_COMMENT_NODE => {
                if !(*node_pointer).content.is_null() {
                    return make_text_value((*node_pointer).content);
                }
            }
            libxml2_sys::XML_ATTRIBUTE_NODE => {
                return PhpValue::String(PhpString::from(nphp_ext_libxml::read_attribute_value(
                    node_pointer.cast::<xmlAttr>(),
                )));
            }
            _ => {
                if let Some(content_bytes) = take_text(libxml2_sys::xmlNodeGetContent(node_pointer))
                {
                    return PhpValue::String(PhpString::from(content_bytes));
                }
            }
        }
    }
    if is_null_on_failure {
        PhpValue::Null
    } else {
        PhpValue::String(PhpString::create_empty())
    }
}

/// php-src's `dom_node_children_valid()`.
pub(crate) fn has_valid_children(node_pointer: *const xmlNode) -> bool {
    // SAFETY: the caller passes a live node.
    !matches!(
        unsafe { (*node_pointer).type_ },
        libxml2_sys::XML_DOCUMENT_TYPE_NODE
            | libxml2_sys::XML_DTD_NODE
            | libxml2_sys::XML_PI_NODE
            | libxml2_sys::XML_COMMENT_NODE
            | libxml2_sys::XML_TEXT_NODE
            | libxml2_sys::XML_CDATA_SECTION_NODE
            | libxml2_sys::XML_NOTATION_NODE
    )
}

/// php-src's `php_dom_is_node_connected()`.
pub(crate) fn is_node_connected(mut node_pointer: *const xmlNode) -> bool {
    while !node_pointer.is_null() {
        // SAFETY: walking up the parents of a live node.
        unsafe {
            let node_type = (*node_pointer).type_;
            if node_type == libxml2_sys::XML_DOCUMENT_NODE
                || node_type == libxml2_sys::XML_HTML_DOCUMENT_NODE
            {
                return true;
            }
            node_pointer = (*node_pointer).parent;
        }
    }
    false
}

/// php-src's `dom_entity_reference_fetch_and_sync_declaration()`.
pub(crate) fn sync_entity_declaration(reference_node: *mut xmlNode) -> *mut xmlEntity {
    // SAFETY: the caller passes a live entity reference node.
    unsafe {
        let entity_pointer =
            libxml2_sys::xmlGetDocEntity((*reference_node).doc, (*reference_node).name);
        (*reference_node).children = entity_pointer.cast();
        (*reference_node).last = entity_pointer.cast();
        (*reference_node).content = if entity_pointer.is_null() {
            std::ptr::null_mut()
        } else {
            (*entity_pointer).content
        };
        entity_pointer
    }
}

// ---- DOMNode ----

fn read_node_name(native_context: &mut dyn NativeContext, dom_object: &DomObject) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    // SAFETY: a live node.
    let name_bytes: Vec<u8> = unsafe {
        match (*node_pointer).type_ {
            libxml2_sys::XML_ELEMENT_NODE | libxml2_sys::XML_ATTRIBUTE_NODE => {
                make_element_name(dom_object, node_pointer)
            }
            libxml2_sys::XML_NAMESPACE_DECL => {
                let namespace_pointer = (*node_pointer).ns;
                if !namespace_pointer.is_null() && !(*namespace_pointer).prefix.is_null() {
                    let mut name_bytes = b"xmlns:".to_vec();
                    name_bytes.extend_from_slice(read_text((*namespace_pointer).prefix));
                    name_bytes
                } else {
                    read_text((*node_pointer).name).to_vec()
                }
            }
            libxml2_sys::XML_DOCUMENT_TYPE_NODE
            | libxml2_sys::XML_DTD_NODE
            | libxml2_sys::XML_PI_NODE
            | libxml2_sys::XML_ENTITY_DECL
            | libxml2_sys::XML_ENTITY_REF_NODE
            | libxml2_sys::XML_NOTATION_NODE => read_text((*node_pointer).name).to_vec(),
            libxml2_sys::XML_CDATA_SECTION_NODE => b"#cdata-section".to_vec(),
            libxml2_sys::XML_COMMENT_NODE => b"#comment".to_vec(),
            libxml2_sys::XML_HTML_DOCUMENT_NODE | libxml2_sys::XML_DOCUMENT_NODE => {
                b"#document".to_vec()
            }
            libxml2_sys::XML_DOCUMENT_FRAG_NODE => b"#document-fragment".to_vec(),
            libxml2_sys::XML_TEXT_NODE => b"#text".to_vec(),
            _ => Vec::new(),
        }
    };
    Ok(PhpValue::String(PhpString::from(name_bytes)))
}

/// php-src's `dom_node_get_node_name_attribute_or_element()`, uppercase
/// for the modern DOM's HTML elements of HTML documents.
fn make_element_name(dom_object: &DomObject, node_pointer: *mut xmlNode) -> Vec<u8> {
    let mut name_bytes = make_qualified_name(node_pointer);
    // SAFETY: a live node.
    if dom_object.read_payload().is_modern
        && unsafe { (*node_pointer).type_ } == libxml2_sys::XML_ELEMENT_NODE
        && crate::namespace_map::is_html_in_html_document(node_pointer)
    {
        name_bytes.make_ascii_uppercase();
    }
    name_bytes
}

fn read_node_value(native_context: &mut dyn NativeContext, dom_object: &DomObject) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    // SAFETY: a live node.
    unsafe {
        Ok(match (*node_pointer).type_ {
            libxml2_sys::XML_ELEMENT_NODE if dom_object.read_payload().is_modern => PhpValue::Null,
            libxml2_sys::XML_ELEMENT_NODE
            | libxml2_sys::XML_ATTRIBUTE_NODE
            | libxml2_sys::XML_TEXT_NODE
            | libxml2_sys::XML_COMMENT_NODE
            | libxml2_sys::XML_CDATA_SECTION_NODE
            | libxml2_sys::XML_PI_NODE => read_node_content(node_pointer, true),
            libxml2_sys::XML_NAMESPACE_DECL => {
                match take_text(libxml2_sys::xmlNodeGetContent((*node_pointer).children)) {
                    Some(content_bytes) => PhpValue::String(PhpString::from(content_bytes)),
                    None => PhpValue::Null,
                }
            }
            _ => PhpValue::Null,
        })
    }
}

fn write_node_value(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    let node_pointer = read_property_node(native_context, dom_object)?;
    let value_bytes = match &new_value {
        PhpValue::String(value_text) => value_text.get_byte_slice().to_vec(),
        _ => Vec::new(),
    };
    // SAFETY: a live node.
    unsafe {
        let node_type = (*node_pointer).type_;
        if node_type == libxml2_sys::XML_ATTRIBUTE_NODE {
            prepare_attribute_change(dom_object, node_pointer.cast());
        }
        match node_type {
            libxml2_sys::XML_ATTRIBUTE_NODE if dom_object.read_payload().is_modern => {
                remove_all_children(node_pointer);
                libxml2_sys::xmlAddChild(
                    node_pointer,
                    libxml2_sys::xmlNewDocTextLen(
                        (*node_pointer).doc,
                        crate::dom_object::read_byte_pointer(&value_bytes),
                        value_bytes.len() as i32,
                    ),
                );
            }
            libxml2_sys::XML_ATTRIBUTE_NODE | libxml2_sys::XML_ELEMENT_NODE => {
                remove_all_children(node_pointer);
                libxml2_sys::xmlNodeSetContentLen(
                    node_pointer,
                    crate::dom_object::read_byte_pointer(&value_bytes),
                    value_bytes.len() as i32,
                );
            }
            libxml2_sys::XML_TEXT_NODE
            | libxml2_sys::XML_COMMENT_NODE
            | libxml2_sys::XML_CDATA_SECTION_NODE
            | libxml2_sys::XML_PI_NODE => {
                libxml2_sys::xmlNodeSetContentLen(
                    node_pointer,
                    crate::dom_object::read_byte_pointer(&value_bytes),
                    value_bytes.len() as i32,
                );
            }
            _ => {}
        }
    }
    dom_object.invalidate_list_cache();
    Ok(())
}

fn read_node_type(native_context: &mut dyn NativeContext, dom_object: &DomObject) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    // SAFETY: a live node.
    let node_type = unsafe { (*node_pointer).type_ };
    Ok(PhpValue::Int(if node_type == libxml2_sys::XML_DTD_NODE {
        libxml2_sys::XML_DOCUMENT_TYPE_NODE as i64
    } else {
        node_type as i64
    }))
}

fn read_parent_object(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    is_element_only: bool,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    // SAFETY: a live node.
    let parent_pointer = unsafe { (*node_pointer).parent };
    // SAFETY: the parent of a live node is live.
    if parent_pointer.is_null()
        || (is_element_only && unsafe { (*parent_pointer).type_ } != libxml2_sys::XML_ELEMENT_NODE)
    {
        return Ok(PhpValue::Null);
    }
    create_node_value(native_context, parent_pointer, Some(dom_object))
}

fn read_parent_node(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    read_parent_object(native_context, dom_object, false)
}

fn read_parent_element(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    read_parent_object(native_context, dom_object, true)
}

fn read_child_nodes(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    read_property_node(native_context, dom_object)?;
    create_list_object(native_context, dom_object, ListKind::ChildNodes)
}

fn read_first_child(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    let first_child = if has_valid_children(node_pointer) {
        // SAFETY: a live node.
        unsafe { (*node_pointer).children }
    } else {
        std::ptr::null_mut()
    };
    create_node_value(native_context, first_child, Some(dom_object))
}

fn read_last_child(native_context: &mut dyn NativeContext, dom_object: &DomObject) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    let last_child = if has_valid_children(node_pointer) {
        // SAFETY: a live node.
        unsafe { (*node_pointer).last }
    } else {
        std::ptr::null_mut()
    };
    create_node_value(native_context, last_child, Some(dom_object))
}

fn read_previous_sibling(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    // SAFETY: a live node.
    let previous_node = unsafe { (*node_pointer).prev };
    create_node_value(native_context, previous_node, Some(dom_object))
}

fn read_next_sibling(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    // SAFETY: a live node.
    let next_node = unsafe { (*node_pointer).next };
    create_node_value(native_context, next_node, Some(dom_object))
}

fn read_previous_element_sibling(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    // SAFETY: walking the siblings of a live node.
    let sibling_node = unsafe {
        let mut sibling_node = (*node_pointer).prev;
        while !sibling_node.is_null() && (*sibling_node).type_ != libxml2_sys::XML_ELEMENT_NODE {
            sibling_node = (*sibling_node).prev;
        }
        sibling_node
    };
    create_node_value(native_context, sibling_node, Some(dom_object))
}

fn read_next_element_sibling(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    // SAFETY: walking the siblings of a live node.
    let sibling_node = unsafe {
        let mut sibling_node = (*node_pointer).next;
        while !sibling_node.is_null() && (*sibling_node).type_ != libxml2_sys::XML_ELEMENT_NODE {
            sibling_node = (*sibling_node).next;
        }
        sibling_node
    };
    create_node_value(native_context, sibling_node, Some(dom_object))
}

fn read_node_attributes(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    // SAFETY: a live node.
    if unsafe { (*node_pointer).type_ } == libxml2_sys::XML_ELEMENT_NODE {
        create_list_object(native_context, dom_object, ListKind::Attributes)
    } else {
        Ok(PhpValue::Null)
    }
}

fn read_is_connected(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    Ok(PhpValue::Bool(is_node_connected(node_pointer)))
}

fn read_owner_document(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    // SAFETY: a live node.
    let (node_type, document_pointer) = unsafe { ((*node_pointer).type_, (*node_pointer).doc) };
    if node_type == libxml2_sys::XML_DOCUMENT_NODE
        || node_type == libxml2_sys::XML_HTML_DOCUMENT_NODE
    {
        return Ok(PhpValue::Null);
    }
    if document_pointer.is_null() {
        // php-src's read fails without an exception: the property reads
        // as null.
        return Ok(PhpValue::Null);
    }
    create_node_value(native_context, document_pointer.cast(), Some(dom_object))
}

fn read_namespace_uri(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    // SAFETY: a live node.
    unsafe {
        match (*node_pointer).type_ {
            libxml2_sys::XML_ELEMENT_NODE
            | libxml2_sys::XML_ATTRIBUTE_NODE
            | libxml2_sys::XML_NAMESPACE_DECL
                if !(*node_pointer).ns.is_null() =>
            {
                Ok(make_nullable_text((*(*node_pointer).ns).href))
            }
            _ => Ok(PhpValue::Null),
        }
    }
}

fn read_node_prefix(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    // SAFETY: a live node.
    unsafe {
        match (*node_pointer).type_ {
            libxml2_sys::XML_ELEMENT_NODE
            | libxml2_sys::XML_ATTRIBUTE_NODE
            | libxml2_sys::XML_NAMESPACE_DECL
                if !(*node_pointer).ns.is_null() && !(*(*node_pointer).ns).prefix.is_null() =>
            {
                Ok(make_text_value((*(*node_pointer).ns).prefix))
            }
            _ => Ok(PhpValue::String(PhpString::create_empty())),
        }
    }
}

fn write_node_prefix(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    let node_pointer = read_property_node(native_context, dom_object)?;
    let prefix_bytes = match &new_value {
        PhpValue::String(prefix_text) => prefix_text.get_byte_slice().to_vec(),
        _ => Vec::new(),
    };
    // SAFETY: a live node and its namespaces.
    unsafe {
        let node_type = (*node_pointer).type_;
        if node_type != libxml2_sys::XML_ELEMENT_NODE
            && node_type != libxml2_sys::XML_ATTRIBUTE_NODE
        {
            return Ok(());
        }
        let mut namespace_node = if node_type == libxml2_sys::XML_ELEMENT_NODE {
            node_pointer
        } else {
            (*node_pointer).parent
        };
        if namespace_node.is_null() {
            namespace_node = libxml2_sys::xmlDocGetRootElement((*node_pointer).doc);
        }
        let prefix_c = make_c_text(&prefix_bytes);
        let prefix_pointer = if prefix_bytes.is_empty() {
            std::ptr::null()
        } else {
            prefix_c.as_ptr().cast::<u8>()
        };
        let node_namespace = (*node_pointer).ns;
        if namespace_node.is_null()
            || node_namespace.is_null()
            || libxml2_sys::xmlStrEqual((*node_namespace).prefix, prefix_pointer) != 0
        {
            return Ok(());
        }
        let uri_bytes = read_text((*node_namespace).href);
        if (*node_namespace).href.is_null()
            || (prefix_bytes == b"xml" && uri_bytes != XML_NAMESPACE_URI)
            || (node_type == libxml2_sys::XML_ATTRIBUTE_NODE
                && prefix_bytes == b"xmlns"
                && uri_bytes != XMLNS_NAMESPACE_URI)
            || (node_type == libxml2_sys::XML_ATTRIBUTE_NODE
                && read_text((*node_pointer).name) == b"xmlns")
        {
            return raise_dom_error(native_context, NAMESPACE_ERR, dom_object.is_strict_error());
        }
        let mut found_namespace = std::ptr::null_mut();
        let mut current_namespace = (*namespace_node).nsDef;
        while !current_namespace.is_null() {
            if libxml2_sys::xmlStrEqual(prefix_pointer, (*current_namespace).prefix) != 0
                && libxml2_sys::xmlStrEqual((*node_namespace).href, (*current_namespace).href) != 0
            {
                found_namespace = current_namespace;
                break;
            }
            current_namespace = (*current_namespace).next;
        }
        if found_namespace.is_null() {
            found_namespace =
                libxml2_sys::xmlNewNs(namespace_node, (*node_namespace).href, prefix_pointer);
            if found_namespace.is_null() {
                return raise_dom_error(native_context, NAMESPACE_ERR, true);
            }
        }
        libxml2_sys::xmlSetNs(node_pointer, found_namespace);
    }
    Ok(())
}

fn read_local_name(native_context: &mut dyn NativeContext, dom_object: &DomObject) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    // SAFETY: a live node.
    unsafe {
        match (*node_pointer).type_ {
            libxml2_sys::XML_ELEMENT_NODE
            | libxml2_sys::XML_ATTRIBUTE_NODE
            | libxml2_sys::XML_NAMESPACE_DECL => Ok(make_text_value((*node_pointer).name)),
            _ => Ok(PhpValue::Null),
        }
    }
}

fn read_base_uri(native_context: &mut dyn NativeContext, dom_object: &DomObject) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    // SAFETY: a live node.
    let base_bytes =
        take_text(unsafe { libxml2_sys::xmlNodeGetBase((*node_pointer).doc, node_pointer) });
    Ok(match base_bytes {
        Some(base_bytes) => PhpValue::String(PhpString::from(base_bytes)),
        None => PhpValue::Null,
    })
}

/// php-src's `dom_skip_text_content()`: the modern DOM's `textContent`
/// is null (and can't change) for documents, doctypes and the like.
fn skips_text_content(dom_object: &DomObject, node_pointer: *mut xmlNode) -> bool {
    // SAFETY: a live node.
    dom_object.read_payload().is_modern
        && !matches!(
            unsafe { (*node_pointer).type_ },
            libxml2_sys::XML_DOCUMENT_FRAG_NODE
                | libxml2_sys::XML_ELEMENT_NODE
                | libxml2_sys::XML_ATTRIBUTE_NODE
                | libxml2_sys::XML_TEXT_NODE
                | libxml2_sys::XML_CDATA_SECTION_NODE
                | libxml2_sys::XML_COMMENT_NODE
                | libxml2_sys::XML_PI_NODE
        )
}

fn read_text_content(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    if skips_text_content(dom_object, node_pointer) {
        return Ok(PhpValue::Null);
    }
    Ok(read_node_content(node_pointer, false))
}

fn write_text_content(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    let node_pointer = read_property_node(native_context, dom_object)?;
    dom_object.invalidate_list_cache();
    if skips_text_content(dom_object, node_pointer) {
        return Ok(());
    }
    let value_bytes = match &new_value {
        PhpValue::String(value_text) => value_text.get_byte_slice().to_vec(),
        _ => Vec::new(),
    };
    // SAFETY: a live node.
    unsafe {
        let node_type = (*node_pointer).type_;
        if node_type == libxml2_sys::XML_DOCUMENT_FRAG_NODE
            || node_type == libxml2_sys::XML_ELEMENT_NODE
            || node_type == libxml2_sys::XML_ATTRIBUTE_NODE
        {
            remove_all_children(node_pointer);
            let text_node = libxml2_sys::xmlNewDocTextLen(
                (*node_pointer).doc,
                crate::dom_object::read_byte_pointer(&value_bytes),
                value_bytes.len() as i32,
            );
            libxml2_sys::xmlAddChild(node_pointer, text_node);
        } else {
            let value_c = make_c_text(&value_bytes);
            libxml2_sys::xmlNodeSetContent(node_pointer, value_c.as_ptr().cast());
        }
    }
    Ok(())
}

// ---- ParentNode ----

fn read_first_element_child(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    // SAFETY: walking the children of a live node.
    let child_node = unsafe {
        let mut child_node = (*node_pointer).children;
        while !child_node.is_null() && (*child_node).type_ != libxml2_sys::XML_ELEMENT_NODE {
            child_node = (*child_node).next;
        }
        child_node
    };
    create_node_value(native_context, child_node, Some(dom_object))
}

fn read_last_element_child(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    // SAFETY: walking the children of a live node.
    let child_node = unsafe {
        let mut child_node = (*node_pointer).last;
        while !child_node.is_null() && (*child_node).type_ != libxml2_sys::XML_ELEMENT_NODE {
            child_node = (*child_node).prev;
        }
        child_node
    };
    create_node_value(native_context, child_node, Some(dom_object))
}

fn read_child_element_count(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    let mut element_count = 0;
    // SAFETY: walking the children of a live node.
    unsafe {
        let mut child_node = (*node_pointer).children;
        while !child_node.is_null() {
            if (*child_node).type_ == libxml2_sys::XML_ELEMENT_NODE {
                element_count += 1;
            }
            child_node = (*child_node).next;
        }
    }
    Ok(PhpValue::Int(element_count))
}

// ---- DOMDocument ----

fn read_document_pointer(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> Result<*mut xmlDoc, NativeError> {
    read_property_node(native_context, dom_object).map(|node_pointer| node_pointer.cast())
}

fn read_document_doctype(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let document_pointer = read_document_pointer(native_context, dom_object)?;
    // SAFETY: a live document.
    let dtd_pointer = unsafe { libxml2_sys::xmlGetIntSubset(document_pointer) };
    create_node_value(native_context, dtd_pointer.cast(), Some(dom_object))
}

fn read_implementation(
    native_context: &mut dyn NativeContext,
    _dom_object: &DomObject,
) -> NativeResult {
    Ok(PhpValue::Object(
        native_context.create_bare_object("DOMImplementation")?,
    ))
}

fn read_document_element(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let document_pointer = read_document_pointer(native_context, dom_object)?;
    // SAFETY: a live document.
    let root_node = unsafe { libxml2_sys::xmlDocGetRootElement(document_pointer) };
    create_node_value(native_context, root_node, Some(dom_object))
}

fn read_document_encoding(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let document_pointer = read_document_pointer(native_context, dom_object)?;
    // SAFETY: a live document.
    Ok(make_nullable_text(unsafe { (*document_pointer).encoding }))
}

fn read_actual_encoding(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    report_deprecated_property(
        native_context,
        "Property DOMDocument::$actualEncoding is deprecated",
    );
    read_document_encoding(native_context, dom_object)
}

fn write_document_encoding(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    let document_pointer = read_document_pointer(native_context, dom_object)?;
    let PhpValue::String(encoding_text) = new_value else {
        return Err(NativeError::create_value_error("Invalid document encoding"));
    };
    let encoding_c = make_c_text(encoding_text.get_byte_slice());
    // SAFETY: plain libxml2 calls on a live document.
    unsafe {
        let encoding_handler = libxml2_sys::xmlFindCharEncodingHandler(encoding_c.as_ptr());
        if encoding_handler.is_null() {
            return Err(NativeError::create_value_error("Invalid document encoding"));
        }
        libxml2_sys::xmlCharEncCloseFunc(encoding_handler);
        if !(*document_pointer).encoding.is_null() {
            libxml2_sys::nphp_xml_free((*document_pointer).encoding as *mut _);
        }
        (*document_pointer).encoding = libxml2_sys::xmlStrdup(encoding_c.as_ptr().cast());
    }
    Ok(())
}

fn read_document_standalone(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let document_pointer = read_document_pointer(native_context, dom_object)?;
    // SAFETY: a live document.
    Ok(PhpValue::Bool(
        unsafe { (*document_pointer).standalone } > 0,
    ))
}

fn write_document_standalone(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    let document_pointer = read_document_pointer(native_context, dom_object)?;
    // SAFETY: a live document.
    unsafe {
        (*document_pointer).standalone = matches!(new_value, PhpValue::Bool(true)) as i32;
    }
    Ok(())
}

fn read_document_version(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let document_pointer = read_document_pointer(native_context, dom_object)?;
    // SAFETY: a live document.
    Ok(make_nullable_text(unsafe { (*document_pointer).version }))
}

fn write_document_version(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    let document_pointer = read_document_pointer(native_context, dom_object)?;
    let version_bytes = match &new_value {
        PhpValue::String(version_text) => version_text.get_byte_slice().to_vec(),
        _ => Vec::new(),
    };
    if dom_object.read_payload().is_modern && version_bytes != b"1.0" && version_bytes != b"1.1" {
        return Err(NativeError::create_value_error("Invalid XML version"));
    }
    let version_c = make_c_text(&version_bytes);
    // SAFETY: a live document.
    unsafe {
        if !(*document_pointer).version.is_null() {
            libxml2_sys::nphp_xml_free((*document_pointer).version as *mut _);
        }
        (*document_pointer).version = libxml2_sys::xmlStrdup(version_c.as_ptr().cast());
    }
    Ok(())
}

fn read_document_uri(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let document_pointer = read_document_pointer(native_context, dom_object)?;
    // SAFETY: a live document.
    let url_pointer = unsafe { (*document_pointer).URL };
    if url_pointer.is_null() && dom_object.read_payload().is_modern {
        return Ok(PhpValue::String(PhpString::from("about:blank")));
    }
    Ok(make_nullable_text(url_pointer))
}

fn write_document_uri(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    let document_pointer = read_document_pointer(native_context, dom_object)?;
    let uri_bytes = match &new_value {
        PhpValue::String(uri_text) => uri_text.get_byte_slice().to_vec(),
        _ => Vec::new(),
    };
    let uri_c = make_c_text(&uri_bytes);
    // SAFETY: a live document.
    unsafe {
        if !(*document_pointer).URL.is_null() {
            libxml2_sys::nphp_xml_free((*document_pointer).URL as *mut _);
        }
        (*document_pointer).URL = libxml2_sys::xmlStrdup(uri_c.as_ptr().cast());
    }
    Ok(())
}

fn read_document_config(
    native_context: &mut dyn NativeContext,
    _dom_object: &DomObject,
) -> NativeResult {
    report_deprecated_property(
        native_context,
        "Property DOMDocument::$config is deprecated",
    );
    Ok(PhpValue::Null)
}

/// Reads one of the document's settings (php-src's
/// `dom_get_doc_props_read_only()`).
fn read_document_flag(
    dom_object: &DomObject,
    read_flag: impl FnOnce(&crate::dom_object::DocumentProps) -> bool,
) -> NativeResult {
    Ok(PhpValue::Bool(read_flag(
        &dom_object.read_payload().read_props(),
    )))
}

/// Changes one of the document's settings, if the object has a document.
fn write_document_flag(
    dom_object: &DomObject,
    new_value: &PhpValue,
    write_flag: impl FnOnce(&mut crate::dom_object::DocumentProps, bool),
) -> Result<(), NativeError> {
    if let Some(document_holder) = dom_object.read_holder() {
        write_flag(
            &mut document_holder.document_props.borrow_mut(),
            matches!(new_value, PhpValue::Bool(true)),
        );
    }
    Ok(())
}

fn read_strict_error_checking(_: &mut dyn NativeContext, dom_object: &DomObject) -> NativeResult {
    read_document_flag(dom_object, |document_props| {
        document_props.strict_error_checking
    })
}

fn write_strict_error_checking(
    _: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    write_document_flag(dom_object, &new_value, |document_props, flag_value| {
        document_props.strict_error_checking = flag_value;
    })
}

fn read_format_output(_: &mut dyn NativeContext, dom_object: &DomObject) -> NativeResult {
    read_document_flag(dom_object, |document_props| document_props.format_output)
}

fn write_format_output(
    _: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    write_document_flag(dom_object, &new_value, |document_props, flag_value| {
        document_props.format_output = flag_value;
    })
}

fn read_validate_on_parse(_: &mut dyn NativeContext, dom_object: &DomObject) -> NativeResult {
    read_document_flag(dom_object, |document_props| {
        document_props.validate_on_parse
    })
}

fn write_validate_on_parse(
    _: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    write_document_flag(dom_object, &new_value, |document_props, flag_value| {
        document_props.validate_on_parse = flag_value;
    })
}

fn read_resolve_externals(_: &mut dyn NativeContext, dom_object: &DomObject) -> NativeResult {
    read_document_flag(dom_object, |document_props| {
        document_props.resolve_externals
    })
}

fn write_resolve_externals(
    _: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    write_document_flag(dom_object, &new_value, |document_props, flag_value| {
        document_props.resolve_externals = flag_value;
    })
}

fn read_preserve_white_space(_: &mut dyn NativeContext, dom_object: &DomObject) -> NativeResult {
    read_document_flag(dom_object, |document_props| {
        document_props.preserve_white_space
    })
}

fn write_preserve_white_space(
    _: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    write_document_flag(dom_object, &new_value, |document_props, flag_value| {
        document_props.preserve_white_space = flag_value;
    })
}

fn read_recover_errors(_: &mut dyn NativeContext, dom_object: &DomObject) -> NativeResult {
    read_document_flag(dom_object, |document_props| document_props.recover_errors)
}

fn write_recover_errors(
    _: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    write_document_flag(dom_object, &new_value, |document_props, flag_value| {
        document_props.recover_errors = flag_value;
    })
}

fn read_substitute_entities(_: &mut dyn NativeContext, dom_object: &DomObject) -> NativeResult {
    read_document_flag(dom_object, |document_props| {
        document_props.substitute_entities
    })
}

fn write_substitute_entities(
    _: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    write_document_flag(dom_object, &new_value, |document_props, flag_value| {
        document_props.substitute_entities = flag_value;
    })
}

// ---- lists ----

fn read_list_length_value(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    Ok(PhpValue::Int(read_list_length(native_context, dom_object)))
}

// ---- DOMCharacterData, DOMText, DOMProcessingInstruction ----

fn read_character_data(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    Ok(read_node_content(node_pointer, false))
}

fn write_character_data(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    let node_pointer = read_property_node(native_context, dom_object)?;
    let data_bytes = match &new_value {
        PhpValue::String(data_text) => data_text.get_byte_slice().to_vec(),
        _ => Vec::new(),
    };
    // SAFETY: a live node.
    unsafe {
        libxml2_sys::xmlNodeSetContentLen(
            node_pointer,
            crate::dom_object::read_byte_pointer(&data_bytes),
            data_bytes.len() as i32,
        );
    }
    Ok(())
}

/// libxml2's `xmlUTF8Strlen()`: UTF-8 characters, counting each lead
/// byte.
pub(crate) fn count_utf8_chars(text_bytes: &[u8]) -> i64 {
    text_bytes
        .iter()
        .filter(|text_byte| (**text_byte & 0xC0) != 0x80)
        .count() as i64
}

fn read_character_length(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    // SAFETY: a live node.
    Ok(PhpValue::Int(count_utf8_chars(read_text(unsafe {
        (*node_pointer).content
    }))))
}

fn read_whole_text(native_context: &mut dyn NativeContext, dom_object: &DomObject) -> NativeResult {
    let mut node_pointer = read_property_node(native_context, dom_object)?;
    let is_text_type = |node_pointer: *mut xmlNode| {
        // SAFETY: a live node.
        let node_type = unsafe { (*node_pointer).type_ };
        node_type == libxml2_sys::XML_TEXT_NODE || node_type == libxml2_sys::XML_CDATA_SECTION_NODE
    };
    let mut whole_bytes = Vec::new();
    // SAFETY: walking the siblings of a live node.
    unsafe {
        while !(*node_pointer).prev.is_null() && is_text_type((*node_pointer).prev) {
            node_pointer = (*node_pointer).prev;
        }
        while !node_pointer.is_null() && is_text_type(node_pointer) {
            whole_bytes.extend_from_slice(read_text((*node_pointer).content));
            node_pointer = (*node_pointer).next;
        }
    }
    Ok(PhpValue::String(PhpString::from(whole_bytes)))
}

fn read_pi_target(native_context: &mut dyn NativeContext, dom_object: &DomObject) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    // SAFETY: a live node.
    Ok(make_text_value(unsafe { (*node_pointer).name }))
}

// ---- DOMAttr ----

fn read_attr_name(native_context: &mut dyn NativeContext, dom_object: &DomObject) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    if dom_object.read_payload().is_modern {
        return Ok(PhpValue::String(PhpString::from(make_qualified_name(
            node_pointer,
        ))));
    }
    // SAFETY: a live node.
    Ok(make_text_value(unsafe { (*node_pointer).name }))
}

fn read_attr_specified(_: &mut dyn NativeContext, _dom_object: &DomObject) -> NativeResult {
    Ok(PhpValue::Bool(true))
}

fn read_null_value(_: &mut dyn NativeContext, _dom_object: &DomObject) -> NativeResult {
    Ok(PhpValue::Null)
}

fn read_attr_value(native_context: &mut dyn NativeContext, dom_object: &DomObject) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    Ok(read_node_content(node_pointer, false))
}

/// php-src's `dom_attr_value_will_change()`.
pub(crate) fn prepare_attribute_change(dom_object: &DomObject, attribute_pointer: *mut xmlAttr) {
    // SAFETY: a live attribute.
    unsafe {
        if (*attribute_pointer).atype == libxml2_sys::XML_ATTRIBUTE_ID {
            libxml2_sys::xmlRemoveID((*attribute_pointer).doc, attribute_pointer);
            (*attribute_pointer).atype = libxml2_sys::XML_ATTRIBUTE_ID;
        }
    }
    mark_ids_modified(dom_object);
}

/// php-src's `dom_mark_ids_modified()`.
pub(crate) fn mark_ids_modified(dom_object: &DomObject) {
    if let Some(document_holder) = dom_object.read_holder() {
        let modification_number = document_holder.modification_number.get().max(3);
        document_holder.modification_number.set(modification_number);
    }
}

fn write_attr_value(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    let node_pointer = read_property_node(native_context, dom_object)?;
    prepare_attribute_change(dom_object, node_pointer.cast());
    let value_bytes = match &new_value {
        PhpValue::String(value_text) => value_text.get_byte_slice().to_vec(),
        _ => Vec::new(),
    };
    // SAFETY: a live attribute.
    unsafe {
        remove_all_children(node_pointer);
        if dom_object.read_payload().is_modern {
            libxml2_sys::xmlAddChild(
                node_pointer,
                libxml2_sys::xmlNewDocTextLen(
                    (*node_pointer).doc,
                    crate::dom_object::read_byte_pointer(&value_bytes),
                    value_bytes.len() as i32,
                ),
            );
            return Ok(());
        }
        libxml2_sys::xmlNodeSetContentLen(
            node_pointer,
            crate::dom_object::read_byte_pointer(&value_bytes),
            value_bytes.len() as i32,
        );
    }
    Ok(())
}

fn read_owner_element(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    // SAFETY: a live node.
    let parent_pointer = unsafe { (*node_pointer).parent };
    create_node_value(native_context, parent_pointer, Some(dom_object))
}

// ---- DOMElement ----

fn read_tag_name(native_context: &mut dyn NativeContext, dom_object: &DomObject) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    Ok(PhpValue::String(PhpString::from(make_element_name(
        dom_object,
        node_pointer,
    ))))
}

fn read_reflected_attribute(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    attribute_name: &[u8],
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    let name_c = make_c_text(attribute_name);
    // SAFETY: a live node.
    let content_bytes =
        take_text(unsafe { libxml2_sys::xmlGetNoNsProp(node_pointer, name_c.as_ptr().cast()) });
    Ok(PhpValue::String(PhpString::from(
        content_bytes.unwrap_or_default(),
    )))
}

fn write_reflected_attribute(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: &PhpValue,
    attribute_name: &[u8],
) -> Result<*mut xmlAttr, NativeError> {
    let node_pointer = read_property_node(native_context, dom_object)?;
    dom_object.invalidate_list_cache();
    let value_bytes = match new_value {
        PhpValue::String(value_text) => value_text.get_byte_slice().to_vec(),
        _ => Vec::new(),
    };
    Ok(set_attribute_value(
        node_pointer,
        std::ptr::null_mut(),
        attribute_name,
        &value_bytes,
    ))
}

fn read_class_name(native_context: &mut dyn NativeContext, dom_object: &DomObject) -> NativeResult {
    read_reflected_attribute(native_context, dom_object, b"class")
}

fn write_class_name(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    write_reflected_attribute(native_context, dom_object, &new_value, b"class").map(|_| ())
}

fn read_element_id(native_context: &mut dyn NativeContext, dom_object: &DomObject) -> NativeResult {
    read_reflected_attribute(native_context, dom_object, b"id")
}

fn write_element_id(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    let attribute_pointer =
        write_reflected_attribute(native_context, dom_object, &new_value, b"id")?;
    if !attribute_pointer.is_null() {
        crate::element::set_attribute_id(dom_object, attribute_pointer, true);
    }
    Ok(())
}

// ---- DOMDocumentType, DOMNotation, DOMEntity ----

fn read_dtd_pointer(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> Result<*mut xmlDtd, NativeError> {
    read_property_node(native_context, dom_object).map(|node_pointer| node_pointer.cast())
}

fn read_doctype_name(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let dtd_pointer = read_dtd_pointer(native_context, dom_object)?;
    // SAFETY: a live DTD.
    Ok(make_text_value(unsafe { (*dtd_pointer).name }))
}

fn read_doctype_entities(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    read_dtd_pointer(native_context, dom_object)?;
    create_list_object(native_context, dom_object, ListKind::Entities)
}

fn read_doctype_notations(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    read_dtd_pointer(native_context, dom_object)?;
    create_list_object(native_context, dom_object, ListKind::Notations)
}

fn read_doctype_public_id(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let dtd_pointer = read_dtd_pointer(native_context, dom_object)?;
    // SAFETY: a live DTD.
    Ok(make_text_value(unsafe { (*dtd_pointer).ExternalID }))
}

fn read_doctype_system_id(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let dtd_pointer = read_dtd_pointer(native_context, dom_object)?;
    // SAFETY: a live DTD.
    Ok(make_text_value(unsafe { (*dtd_pointer).SystemID }))
}

fn read_internal_subset(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let dtd_pointer = read_dtd_pointer(native_context, dom_object)?;
    // SAFETY: a live DTD and its document.
    unsafe {
        if (*dtd_pointer).doc.is_null() {
            return Ok(PhpValue::Null);
        }
        let internal_subset = libxml2_sys::xmlGetIntSubset((*dtd_pointer).doc);
        if internal_subset.is_null() {
            return Ok(PhpValue::Null);
        }
        let mut subset_bytes = Vec::new();
        let mut has_output = false;
        let mut child_node = (*internal_subset).children;
        while !child_node.is_null() {
            let output_buffer = libxml2_sys::xmlBufferCreate();
            if !output_buffer.is_null() {
                libxml2_sys::xmlNodeDump(output_buffer, std::ptr::null_mut(), child_node, 0, 0);
                let dumped_length = libxml2_sys::xmlBufferLength(output_buffer).max(0) as usize;
                let dumped_pointer = libxml2_sys::xmlBufferContent(output_buffer);
                if !dumped_pointer.is_null() {
                    subset_bytes.extend_from_slice(std::slice::from_raw_parts(
                        dumped_pointer,
                        dumped_length,
                    ));
                }
                has_output = true;
                libxml2_sys::xmlBufferFree(output_buffer);
            }
            child_node = (*child_node).next;
        }
        if has_output {
            Ok(PhpValue::String(PhpString::from(subset_bytes)))
        } else {
            Ok(PhpValue::Null)
        }
    }
}

fn read_entity_pointer(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> Result<*mut xmlEntity, NativeError> {
    read_property_node(native_context, dom_object).map(|node_pointer| node_pointer.cast())
}

fn read_notation_public_id(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let entity_pointer = read_entity_pointer(native_context, dom_object)?;
    // SAFETY: a live notation.
    Ok(make_text_value(unsafe { (*entity_pointer).ExternalID }))
}

fn read_notation_system_id(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let entity_pointer = read_entity_pointer(native_context, dom_object)?;
    // SAFETY: a live notation.
    Ok(make_text_value(unsafe { (*entity_pointer).SystemID }))
}

fn read_entity_public_id(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let entity_pointer = read_entity_pointer(native_context, dom_object)?;
    // SAFETY: a live entity.
    unsafe {
        if (*entity_pointer).etype != libxml2_sys::XML_EXTERNAL_GENERAL_UNPARSED_ENTITY
            || (*entity_pointer).ExternalID.is_null()
        {
            Ok(PhpValue::Null)
        } else {
            Ok(make_text_value((*entity_pointer).ExternalID))
        }
    }
}

fn read_entity_system_id(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let entity_pointer = read_entity_pointer(native_context, dom_object)?;
    // SAFETY: a live entity.
    unsafe {
        if (*entity_pointer).etype != libxml2_sys::XML_EXTERNAL_GENERAL_UNPARSED_ENTITY {
            Ok(PhpValue::Null)
        } else {
            Ok(make_text_value((*entity_pointer).SystemID))
        }
    }
}

fn read_entity_notation_name(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let entity_pointer = read_entity_pointer(native_context, dom_object)?;
    // SAFETY: a live entity.
    unsafe {
        if (*entity_pointer).etype != libxml2_sys::XML_EXTERNAL_GENERAL_UNPARSED_ENTITY {
            Ok(PhpValue::Null)
        } else {
            Ok(make_text_value((*entity_pointer).content))
        }
    }
}

fn read_entity_actual_encoding(
    native_context: &mut dyn NativeContext,
    _dom_object: &DomObject,
) -> NativeResult {
    report_deprecated_property(
        native_context,
        "Property DOMEntity::$actualEncoding is deprecated",
    );
    Ok(PhpValue::Null)
}

fn read_entity_encoding(
    native_context: &mut dyn NativeContext,
    _dom_object: &DomObject,
) -> NativeResult {
    report_deprecated_property(
        native_context,
        "Property DOMEntity::$encoding is deprecated",
    );
    Ok(PhpValue::Null)
}

fn read_entity_version(
    native_context: &mut dyn NativeContext,
    _dom_object: &DomObject,
) -> NativeResult {
    report_deprecated_property(native_context, "Property DOMEntity::$version is deprecated");
    Ok(PhpValue::Null)
}

// ---- DOMEntityReference ----

fn read_reference_child(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    let entity_pointer = sync_entity_declaration(node_pointer);
    create_node_value(native_context, entity_pointer.cast(), Some(dom_object))
}

fn read_reference_text(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    sync_entity_declaration(node_pointer);
    read_text_content(native_context, dom_object)
}

fn read_reference_child_nodes(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    sync_entity_declaration(node_pointer);
    read_child_nodes(native_context, dom_object)
}
