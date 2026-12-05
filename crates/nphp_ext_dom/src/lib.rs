//! PHP's `dom` extension, the classic DOM (`DOMDocument`, `DOMElement`,
//! `DOMXPath`, ...), ported from php-src's `ext/dom` (PHP 8.5.13) on the
//! vendored libxml2. PHP 8.4's spec-compliant `Dom\` namespace isn't
//! built yet.
//!
//! Each DOM object carries a [`dom_object::DomPayload`]; its properties
//! are computed (`property_handler`), as php-src's object handlers do.

use std::rc::Rc;

use nphp_ext_api::{ExtensionModule, NativeClass, NativeHandler, ObjectPayload};

mod document;
mod dom_object;
mod element;
mod node_list;
mod node_method;
mod property_handler;
mod tree_edit;
mod tree_method;
mod xpath;

use dom_object::{ClassFamily, DomPayload};

/// The `dom` extension.
pub static DOM_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "dom",
    extension_version: "20031129",
    stub_source: include_str!("dom.stub.php"),
    function_items: &[("dom_import_simplexml", dom_object::run_import_simplexml)],
    method_items: DOM_METHOD_ITEMS,
    class_items: DOM_CLASS_ITEMS,
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

macro_rules! define_payload_maker {
    ($maker_name:ident, $class_family:expr) => {
        fn $maker_name() -> Rc<dyn ObjectPayload> {
            Rc::new(DomPayload::create_payload($class_family))
        }
    };
}

define_payload_maker!(make_node_payload, ClassFamily::Node);
define_payload_maker!(make_namespace_payload, ClassFamily::NamespaceNode);
define_payload_maker!(make_implementation_payload, ClassFamily::Implementation);
define_payload_maker!(make_fragment_payload, ClassFamily::DocumentFragment);
define_payload_maker!(make_document_payload, ClassFamily::Document);
define_payload_maker!(make_list_payload, ClassFamily::NodeList);
define_payload_maker!(make_map_payload, ClassFamily::NamedNodeMap);
define_payload_maker!(make_character_payload, ClassFamily::CharacterData);
define_payload_maker!(make_attr_payload, ClassFamily::Attr);
define_payload_maker!(make_element_payload, ClassFamily::Element);
define_payload_maker!(make_text_payload, ClassFamily::Text);
define_payload_maker!(make_doctype_payload, ClassFamily::DocumentType);
define_payload_maker!(make_notation_payload, ClassFamily::Notation);
define_payload_maker!(make_entity_payload, ClassFamily::Entity);
define_payload_maker!(make_reference_payload, ClassFamily::EntityReference);
define_payload_maker!(make_instruction_payload, ClassFamily::ProcessingInstruction);
define_payload_maker!(make_xpath_payload, ClassFamily::XPath);

const fn make_native_class(
    class_name: &'static str,
    create_payload: fn() -> Rc<dyn ObjectPayload>,
) -> NativeClass {
    NativeClass {
        class_name,
        create_payload: Some(create_payload),
    }
}

const DOM_CLASS_ITEMS: &[NativeClass] = &[
    make_native_class("DOMNode", make_node_payload),
    make_native_class("DOMNameSpaceNode", make_namespace_payload),
    make_native_class("DOMImplementation", make_implementation_payload),
    make_native_class("DOMDocumentFragment", make_fragment_payload),
    make_native_class("DOMDocument", make_document_payload),
    make_native_class("DOMNodeList", make_list_payload),
    make_native_class("DOMNamedNodeMap", make_map_payload),
    make_native_class("DOMCharacterData", make_character_payload),
    make_native_class("DOMAttr", make_attr_payload),
    make_native_class("DOMElement", make_element_payload),
    make_native_class("DOMText", make_text_payload),
    make_native_class("DOMComment", make_character_payload),
    make_native_class("DOMCdataSection", make_text_payload),
    make_native_class("DOMDocumentType", make_doctype_payload),
    make_native_class("DOMNotation", make_notation_payload),
    make_native_class("DOMEntity", make_entity_payload),
    make_native_class("DOMEntityReference", make_reference_payload),
    make_native_class("DOMProcessingInstruction", make_instruction_payload),
    make_native_class("DOMXPath", make_xpath_payload),
];

const DOM_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    (
        "DOMImplementation",
        "hasFeature",
        node_method::run_implementation_has_feature,
    ),
    (
        "DOMImplementation",
        "createDocumentType",
        node_method::run_implementation_create_document_type,
    ),
    (
        "DOMImplementation",
        "createDocument",
        node_method::run_implementation_create_document,
    ),
    ("DOMNode", "appendChild", node_method::run_node_append_child),
    ("DOMNode", "C14N", node_method::run_node_c14n),
    ("DOMNode", "C14NFile", node_method::run_node_c14n_file),
    ("DOMNode", "cloneNode", node_method::run_node_clone_node),
    ("DOMNode", "getLineNo", node_method::run_node_get_line_no),
    (
        "DOMNode",
        "getNodePath",
        node_method::run_node_get_node_path,
    ),
    (
        "DOMNode",
        "hasAttributes",
        node_method::run_node_has_attributes,
    ),
    (
        "DOMNode",
        "hasChildNodes",
        node_method::run_node_has_child_nodes,
    ),
    (
        "DOMNode",
        "insertBefore",
        node_method::run_node_insert_before,
    ),
    (
        "DOMNode",
        "isDefaultNamespace",
        node_method::run_node_is_default_namespace,
    ),
    ("DOMNode", "isSameNode", node_method::run_node_is_same_node),
    (
        "DOMNode",
        "isEqualNode",
        node_method::run_node_is_equal_node,
    ),
    ("DOMNode", "isSupported", node_method::run_node_is_supported),
    (
        "DOMNode",
        "lookupNamespaceURI",
        node_method::run_node_lookup_namespace_uri,
    ),
    (
        "DOMNode",
        "lookupPrefix",
        node_method::run_node_lookup_prefix,
    ),
    ("DOMNode", "normalize", node_method::run_node_normalize),
    ("DOMNode", "removeChild", node_method::run_node_remove_child),
    (
        "DOMNode",
        "replaceChild",
        node_method::run_node_replace_child,
    ),
    ("DOMNode", "contains", node_method::run_node_contains),
    (
        "DOMNode",
        "getRootNode",
        node_method::run_node_get_root_node,
    ),
    (
        "DOMNode",
        "compareDocumentPosition",
        node_method::run_node_compare_document_position,
    ),
    ("DOMNode", "__sleep", node_method::run_node_sleep),
    ("DOMNode", "__wakeup", node_method::run_node_wakeup),
    ("DOMNameSpaceNode", "__sleep", node_method::run_node_sleep),
    ("DOMNameSpaceNode", "__wakeup", node_method::run_node_wakeup),
    (
        "DOMDocumentFragment",
        "__construct",
        node_method::run_fragment_construct,
    ),
    (
        "DOMDocumentFragment",
        "appendXML",
        node_method::run_fragment_append_xml,
    ),
    (
        "DOMDocumentFragment",
        "append",
        tree_method::run_parent_append,
    ),
    (
        "DOMDocumentFragment",
        "prepend",
        tree_method::run_parent_prepend,
    ),
    (
        "DOMDocumentFragment",
        "replaceChildren",
        tree_method::run_parent_replace_children,
    ),
    (
        "DOMDocument",
        "__construct",
        document::run_document_construct,
    ),
    (
        "DOMDocument",
        "createAttribute",
        document::run_document_create_attribute,
    ),
    (
        "DOMDocument",
        "createAttributeNS",
        document::run_document_create_attribute_ns,
    ),
    (
        "DOMDocument",
        "createCDATASection",
        document::run_document_create_cdata_section,
    ),
    (
        "DOMDocument",
        "createComment",
        document::run_document_create_comment,
    ),
    (
        "DOMDocument",
        "createDocumentFragment",
        document::run_document_create_document_fragment,
    ),
    (
        "DOMDocument",
        "createElement",
        document::run_document_create_element,
    ),
    (
        "DOMDocument",
        "createElementNS",
        document::run_document_create_element_ns,
    ),
    (
        "DOMDocument",
        "createEntityReference",
        document::run_document_create_entity_reference,
    ),
    (
        "DOMDocument",
        "createProcessingInstruction",
        document::run_document_create_processing_instruction,
    ),
    (
        "DOMDocument",
        "createTextNode",
        document::run_document_create_text_node,
    ),
    (
        "DOMDocument",
        "getElementById",
        document::run_document_get_element_by_id,
    ),
    (
        "DOMDocument",
        "getElementsByTagName",
        node_list::run_get_elements_by_tag_name,
    ),
    (
        "DOMDocument",
        "getElementsByTagNameNS",
        node_list::run_get_elements_by_tag_name_ns,
    ),
    (
        "DOMDocument",
        "importNode",
        document::run_document_import_node,
    ),
    ("DOMDocument", "load", document::run_document_load),
    ("DOMDocument", "loadXML", document::run_document_load_xml),
    (
        "DOMDocument",
        "normalizeDocument",
        document::run_document_normalize_document,
    ),
    (
        "DOMDocument",
        "registerNodeClass",
        document::run_document_register_node_class,
    ),
    ("DOMDocument", "save", document::run_document_save),
    ("DOMDocument", "loadHTML", document::run_document_load_html),
    (
        "DOMDocument",
        "loadHTMLFile",
        document::run_document_load_html_file,
    ),
    ("DOMDocument", "saveHTML", document::run_document_save_html),
    (
        "DOMDocument",
        "saveHTMLFile",
        document::run_document_save_html_file,
    ),
    ("DOMDocument", "saveXML", document::run_document_save_xml),
    (
        "DOMDocument",
        "schemaValidate",
        document::run_document_schema_validate,
    ),
    (
        "DOMDocument",
        "schemaValidateSource",
        document::run_document_schema_validate_source,
    ),
    (
        "DOMDocument",
        "relaxNGValidate",
        document::run_document_relaxng_validate,
    ),
    (
        "DOMDocument",
        "relaxNGValidateSource",
        document::run_document_relaxng_validate_source,
    ),
    ("DOMDocument", "validate", document::run_document_validate),
    ("DOMDocument", "xinclude", document::run_document_xinclude),
    (
        "DOMDocument",
        "adoptNode",
        document::run_document_adopt_node,
    ),
    ("DOMDocument", "append", tree_method::run_parent_append),
    ("DOMDocument", "prepend", tree_method::run_parent_prepend),
    (
        "DOMDocument",
        "replaceChildren",
        tree_method::run_parent_replace_children,
    ),
    ("DOMNodeList", "count", node_list::run_list_count),
    (
        "DOMNodeList",
        "getIterator",
        node_list::run_list_get_iterator,
    ),
    ("DOMNodeList", "item", node_list::run_list_item),
    (
        "DOMNamedNodeMap",
        "getNamedItem",
        node_list::run_map_get_named_item,
    ),
    (
        "DOMNamedNodeMap",
        "getNamedItemNS",
        node_list::run_map_get_named_item_ns,
    ),
    ("DOMNamedNodeMap", "item", node_list::run_map_item),
    ("DOMNamedNodeMap", "count", node_list::run_list_count),
    (
        "DOMNamedNodeMap",
        "getIterator",
        node_list::run_list_get_iterator,
    ),
    (
        "DOMCharacterData",
        "appendData",
        node_method::run_character_data_append_data,
    ),
    (
        "DOMCharacterData",
        "substringData",
        node_method::run_character_data_substring_data,
    ),
    (
        "DOMCharacterData",
        "insertData",
        node_method::run_character_data_insert_data,
    ),
    (
        "DOMCharacterData",
        "deleteData",
        node_method::run_character_data_delete_data,
    ),
    (
        "DOMCharacterData",
        "replaceData",
        node_method::run_character_data_replace_data,
    ),
    (
        "DOMCharacterData",
        "replaceWith",
        tree_method::run_child_replace_with,
    ),
    ("DOMCharacterData", "remove", tree_method::run_child_remove),
    ("DOMCharacterData", "before", tree_method::run_child_before),
    ("DOMCharacterData", "after", tree_method::run_child_after),
    ("DOMAttr", "__construct", node_method::run_attr_construct),
    ("DOMAttr", "isId", node_method::run_attr_is_id),
    ("DOMElement", "__construct", element::run_element_construct),
    (
        "DOMElement",
        "getAttribute",
        element::run_element_get_attribute,
    ),
    (
        "DOMElement",
        "getAttributeNames",
        element::run_element_get_attribute_names,
    ),
    (
        "DOMElement",
        "getAttributeNS",
        element::run_element_get_attribute_ns,
    ),
    (
        "DOMElement",
        "getAttributeNode",
        element::run_element_get_attribute_node,
    ),
    (
        "DOMElement",
        "getAttributeNodeNS",
        element::run_element_get_attribute_node_ns,
    ),
    (
        "DOMElement",
        "getElementsByTagName",
        node_list::run_get_elements_by_tag_name,
    ),
    (
        "DOMElement",
        "getElementsByTagNameNS",
        node_list::run_get_elements_by_tag_name_ns,
    ),
    (
        "DOMElement",
        "hasAttribute",
        element::run_element_has_attribute,
    ),
    (
        "DOMElement",
        "hasAttributeNS",
        element::run_element_has_attribute_ns,
    ),
    (
        "DOMElement",
        "removeAttribute",
        element::run_element_remove_attribute,
    ),
    (
        "DOMElement",
        "removeAttributeNS",
        element::run_element_remove_attribute_ns,
    ),
    (
        "DOMElement",
        "removeAttributeNode",
        element::run_element_remove_attribute_node,
    ),
    (
        "DOMElement",
        "setAttribute",
        element::run_element_set_attribute,
    ),
    (
        "DOMElement",
        "setAttributeNS",
        element::run_element_set_attribute_ns,
    ),
    (
        "DOMElement",
        "setAttributeNode",
        element::run_element_set_attribute_node,
    ),
    (
        "DOMElement",
        "setAttributeNodeNS",
        element::run_element_set_attribute_node_ns,
    ),
    (
        "DOMElement",
        "setIdAttribute",
        element::run_element_set_id_attribute,
    ),
    (
        "DOMElement",
        "setIdAttributeNS",
        element::run_element_set_id_attribute_ns,
    ),
    (
        "DOMElement",
        "setIdAttributeNode",
        element::run_element_set_id_attribute_node,
    ),
    (
        "DOMElement",
        "toggleAttribute",
        element::run_element_toggle_attribute,
    ),
    ("DOMElement", "remove", tree_method::run_child_remove),
    ("DOMElement", "before", tree_method::run_child_before),
    ("DOMElement", "after", tree_method::run_child_after),
    (
        "DOMElement",
        "replaceWith",
        tree_method::run_child_replace_with,
    ),
    ("DOMElement", "append", tree_method::run_parent_append),
    ("DOMElement", "prepend", tree_method::run_parent_prepend),
    (
        "DOMElement",
        "replaceChildren",
        tree_method::run_parent_replace_children,
    ),
    (
        "DOMElement",
        "insertAdjacentElement",
        element::run_element_insert_adjacent_element,
    ),
    (
        "DOMElement",
        "insertAdjacentText",
        element::run_element_insert_adjacent_text,
    ),
    ("DOMText", "__construct", node_method::run_text_construct),
    (
        "DOMText",
        "isWhitespaceInElementContent",
        node_method::run_text_is_whitespace_in_element_content,
    ),
    (
        "DOMText",
        "isElementContentWhitespace",
        node_method::run_text_is_whitespace_in_element_content,
    ),
    ("DOMText", "splitText", node_method::run_text_split_text),
    (
        "DOMComment",
        "__construct",
        node_method::run_comment_construct,
    ),
    (
        "DOMCdataSection",
        "__construct",
        node_method::run_cdata_construct,
    ),
    (
        "DOMEntityReference",
        "__construct",
        node_method::run_entity_reference_construct,
    ),
    (
        "DOMProcessingInstruction",
        "__construct",
        node_method::run_processing_instruction_construct,
    ),
    ("DOMXPath", "__construct", xpath::run_xpath_construct),
    ("DOMXPath", "evaluate", xpath::run_xpath_evaluate),
    ("DOMXPath", "query", xpath::run_xpath_query),
    (
        "DOMXPath",
        "registerNamespace",
        xpath::run_xpath_register_namespace,
    ),
    (
        "DOMXPath",
        "registerPhpFunctions",
        xpath::run_xpath_register_php_functions,
    ),
    (
        "DOMXPath",
        "registerPhpFunctionNS",
        xpath::run_xpath_register_php_function_ns,
    ),
    ("DOMXPath", "quote", xpath::run_xpath_quote),
];
