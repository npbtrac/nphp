//! PHP's `dom` extension, the classic DOM (`DOMDocument`, `DOMElement`,
//! `DOMXPath`, ...), and PHP 8.4's spec-compliant `Dom\` namespace
//! (`Dom\XMLDocument`, `Dom\HTMLDocument`, ...), ported from php-src's
//! `ext/dom` (PHP 8.5.13) on the vendored libxml2 and lexbor.
//!
//! Both APIs share the code; an object's payload knows whether it is of
//! a `Dom\` class, and a document made by the modern API carries a flag
//! (`namespace_map`), as php-src's "follow spec" checks do.
//!
//! Each DOM object carries a [`dom_object::DomPayload`]; its properties
//! are computed (`property_handler`), as php-src's object handlers do.

use std::rc::Rc;

use nphp_ext_api::{ExtensionModule, NativeClass, NativeHandler, ObjectPayload};

mod css_selector;
mod document;
mod dom_object;
mod element;
mod html_parser;
mod html_serializer;
mod inner_html;
mod modern_document;
mod modern_node;
mod modern_tree;
mod namespace_map;
mod node_list;
mod node_method;
mod property_handler;
mod token_list;
mod tree_edit;
mod tree_method;
mod xml_serializer;
mod xpath;

use dom_object::{ClassFamily, DomPayload};

/// The `dom` extension.
pub static DOM_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "dom",
    extension_version: "20031129",
    stub_source: include_str!("dom.stub.php"),
    function_items: &[
        ("dom_import_simplexml", dom_object::run_import_simplexml),
        ("Dom\\import_simplexml", dom_object::run_import_simplexml),
    ],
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

macro_rules! define_modern_maker {
    ($maker_name:ident, $class_family:expr) => {
        fn $maker_name() -> Rc<dyn ObjectPayload> {
            Rc::new(DomPayload::create_modern_payload($class_family))
        }
    };
}

define_modern_maker!(make_modern_node, ClassFamily::Node);
define_modern_maker!(make_modern_implementation, ClassFamily::Implementation);
define_modern_maker!(make_modern_fragment, ClassFamily::DocumentFragment);
define_modern_maker!(make_modern_document, ClassFamily::Document);
define_modern_maker!(make_modern_list, ClassFamily::NodeList);
define_modern_maker!(make_modern_map, ClassFamily::NamedNodeMap);
define_modern_maker!(make_modern_character, ClassFamily::CharacterData);
define_modern_maker!(make_modern_attr, ClassFamily::Attr);
define_modern_maker!(make_modern_element, ClassFamily::Element);
define_modern_maker!(make_modern_text, ClassFamily::Text);
define_modern_maker!(make_modern_doctype, ClassFamily::DocumentType);
define_modern_maker!(make_modern_notation, ClassFamily::Notation);
define_modern_maker!(make_modern_entity, ClassFamily::Entity);
define_modern_maker!(make_modern_reference, ClassFamily::EntityReference);
define_modern_maker!(make_modern_instruction, ClassFamily::ProcessingInstruction);
define_modern_maker!(make_modern_xpath, ClassFamily::XPath);
define_modern_maker!(make_modern_token_list, ClassFamily::TokenList);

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
    make_native_class("Dom\\Implementation", make_modern_implementation),
    make_native_class("Dom\\Node", make_modern_node),
    make_native_class("Dom\\DocumentFragment", make_modern_fragment),
    make_native_class("Dom\\Document", make_modern_document),
    make_native_class("Dom\\HTMLDocument", make_modern_document),
    make_native_class("Dom\\XMLDocument", make_modern_document),
    make_native_class("Dom\\NodeList", make_modern_list),
    make_native_class("Dom\\HTMLCollection", make_modern_list),
    make_native_class("Dom\\NamedNodeMap", make_modern_map),
    make_native_class("Dom\\DtdNamedNodeMap", make_modern_map),
    make_native_class("Dom\\CharacterData", make_modern_character),
    make_native_class("Dom\\Attr", make_modern_attr),
    make_native_class("Dom\\Element", make_modern_element),
    make_native_class("Dom\\HTMLElement", make_modern_element),
    make_native_class("Dom\\Text", make_modern_text),
    make_native_class("Dom\\CDATASection", make_modern_text),
    make_native_class("Dom\\Comment", make_modern_character),
    make_native_class("Dom\\DocumentType", make_modern_doctype),
    make_native_class("Dom\\Notation", make_modern_notation),
    make_native_class("Dom\\Entity", make_modern_entity),
    make_native_class("Dom\\EntityReference", make_modern_reference),
    make_native_class("Dom\\ProcessingInstruction", make_modern_instruction),
    make_native_class("Dom\\XPath", make_modern_xpath),
    make_native_class("Dom\\TokenList", make_modern_token_list),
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
    (
        "Dom\\Implementation",
        "createDocumentType",
        modern_document::run_implementation_create_document_type,
    ),
    (
        "Dom\\Implementation",
        "createDocument",
        modern_document::run_implementation_create_document,
    ),
    (
        "Dom\\Implementation",
        "createHTMLDocument",
        modern_document::run_implementation_create_html_document,
    ),
    (
        "Dom\\Node",
        "getRootNode",
        node_method::run_node_get_root_node,
    ),
    (
        "Dom\\Node",
        "hasChildNodes",
        node_method::run_node_has_child_nodes,
    ),
    ("Dom\\Node", "normalize", node_method::run_node_normalize),
    ("Dom\\Node", "cloneNode", node_method::run_node_clone_node),
    (
        "Dom\\Node",
        "isEqualNode",
        node_method::run_node_is_equal_node,
    ),
    (
        "Dom\\Node",
        "isSameNode",
        node_method::run_node_is_same_node,
    ),
    (
        "Dom\\Node",
        "compareDocumentPosition",
        node_method::run_node_compare_document_position,
    ),
    ("Dom\\Node", "contains", node_method::run_node_contains),
    (
        "Dom\\Node",
        "lookupPrefix",
        modern_node::run_modern_lookup_prefix,
    ),
    (
        "Dom\\Node",
        "lookupNamespaceURI",
        modern_node::run_modern_lookup_namespace_uri,
    ),
    (
        "Dom\\Node",
        "isDefaultNamespace",
        modern_node::run_modern_is_default_namespace,
    ),
    (
        "Dom\\Node",
        "insertBefore",
        modern_document::run_modern_insert_before,
    ),
    (
        "Dom\\Node",
        "appendChild",
        modern_document::run_modern_append_child,
    ),
    (
        "Dom\\Node",
        "replaceChild",
        node_method::run_node_replace_child,
    ),
    (
        "Dom\\Node",
        "removeChild",
        node_method::run_node_remove_child,
    ),
    ("Dom\\Node", "getLineNo", node_method::run_node_get_line_no),
    (
        "Dom\\Node",
        "getNodePath",
        node_method::run_node_get_node_path,
    ),
    ("Dom\\Node", "C14N", node_method::run_node_c14n),
    ("Dom\\Node", "C14NFile", node_method::run_node_c14n_file),
    ("Dom\\Node", "__sleep", node_method::run_node_sleep),
    ("Dom\\Node", "__wakeup", node_method::run_node_wakeup),
    (
        "Dom\\DocumentFragment",
        "appendXml",
        node_method::run_fragment_append_xml,
    ),
    (
        "Dom\\DocumentFragment",
        "append",
        tree_method::run_parent_append,
    ),
    (
        "Dom\\DocumentFragment",
        "prepend",
        tree_method::run_parent_prepend,
    ),
    (
        "Dom\\DocumentFragment",
        "replaceChildren",
        tree_method::run_parent_replace_children,
    ),
    (
        "Dom\\DocumentFragment",
        "querySelector",
        css_selector::run_query_selector,
    ),
    (
        "Dom\\DocumentFragment",
        "querySelectorAll",
        css_selector::run_query_selector_all,
    ),
    (
        "Dom\\Document",
        "getElementsByTagName",
        node_list::run_modern_get_elements_by_tag_name,
    ),
    (
        "Dom\\Document",
        "getElementsByTagNameNS",
        node_list::run_get_elements_by_tag_name_ns,
    ),
    (
        "Dom\\Document",
        "getElementsByClassName",
        node_list::run_get_elements_by_class_name,
    ),
    (
        "Dom\\Document",
        "createElement",
        modern_document::run_modern_create_element,
    ),
    (
        "Dom\\Document",
        "createElementNS",
        modern_document::run_modern_create_element_ns,
    ),
    (
        "Dom\\Document",
        "createDocumentFragment",
        document::run_document_create_document_fragment,
    ),
    (
        "Dom\\Document",
        "createTextNode",
        document::run_document_create_text_node,
    ),
    (
        "Dom\\Document",
        "createCDATASection",
        document::run_document_create_cdata_section,
    ),
    (
        "Dom\\Document",
        "createComment",
        document::run_document_create_comment,
    ),
    (
        "Dom\\Document",
        "createProcessingInstruction",
        document::run_document_create_processing_instruction,
    ),
    (
        "Dom\\Document",
        "importNode",
        modern_node::run_modern_import_node,
    ),
    (
        "Dom\\Document",
        "importLegacyNode",
        modern_node::run_modern_import_node,
    ),
    (
        "Dom\\Document",
        "adoptNode",
        document::run_document_adopt_node,
    ),
    (
        "Dom\\Document",
        "createAttribute",
        modern_document::run_modern_create_attribute,
    ),
    (
        "Dom\\Document",
        "createAttributeNS",
        modern_document::run_modern_create_attribute_ns,
    ),
    (
        "Dom\\Document",
        "getElementById",
        document::run_document_get_element_by_id,
    ),
    (
        "Dom\\Document",
        "registerNodeClass",
        document::run_document_register_node_class,
    ),
    (
        "Dom\\Document",
        "schemaValidate",
        document::run_document_schema_validate,
    ),
    (
        "Dom\\Document",
        "schemaValidateSource",
        document::run_document_schema_validate_source,
    ),
    (
        "Dom\\Document",
        "relaxNgValidate",
        document::run_document_relaxng_validate,
    ),
    (
        "Dom\\Document",
        "relaxNgValidateSource",
        document::run_document_relaxng_validate_source,
    ),
    ("Dom\\Document", "append", tree_method::run_parent_append),
    ("Dom\\Document", "prepend", tree_method::run_parent_prepend),
    (
        "Dom\\Document",
        "replaceChildren",
        tree_method::run_parent_replace_children,
    ),
    (
        "Dom\\Document",
        "querySelector",
        css_selector::run_query_selector,
    ),
    (
        "Dom\\Document",
        "querySelectorAll",
        css_selector::run_query_selector_all,
    ),
    (
        "Dom\\HTMLDocument",
        "createEmpty",
        modern_document::run_html_document_create_empty,
    ),
    (
        "Dom\\HTMLDocument",
        "createFromFile",
        modern_document::run_html_document_create_from_file,
    ),
    (
        "Dom\\HTMLDocument",
        "createFromString",
        modern_document::run_html_document_create_from_string,
    ),
    (
        "Dom\\HTMLDocument",
        "saveXml",
        modern_document::run_modern_save_xml,
    ),
    (
        "Dom\\HTMLDocument",
        "saveXmlFile",
        modern_document::run_modern_save_xml_file,
    ),
    (
        "Dom\\HTMLDocument",
        "saveHtml",
        modern_document::run_html_document_save_html,
    ),
    (
        "Dom\\HTMLDocument",
        "saveHtmlFile",
        modern_document::run_html_document_save_html_file,
    ),
    (
        "Dom\\XMLDocument",
        "createEmpty",
        modern_document::run_xml_document_create_empty,
    ),
    (
        "Dom\\XMLDocument",
        "createFromFile",
        modern_document::run_xml_document_create_from_file,
    ),
    (
        "Dom\\XMLDocument",
        "createFromString",
        modern_document::run_xml_document_create_from_string,
    ),
    (
        "Dom\\XMLDocument",
        "createEntityReference",
        document::run_document_create_entity_reference,
    ),
    (
        "Dom\\XMLDocument",
        "validate",
        document::run_document_validate,
    ),
    (
        "Dom\\XMLDocument",
        "xinclude",
        document::run_document_xinclude,
    ),
    (
        "Dom\\XMLDocument",
        "saveXml",
        modern_document::run_modern_save_xml,
    ),
    (
        "Dom\\XMLDocument",
        "saveXmlFile",
        modern_document::run_modern_save_xml_file,
    ),
    ("Dom\\NodeList", "count", node_list::run_list_count),
    (
        "Dom\\NodeList",
        "getIterator",
        node_list::run_list_get_iterator,
    ),
    ("Dom\\NodeList", "item", node_list::run_list_item),
    ("Dom\\NamedNodeMap", "item", node_list::run_map_item),
    (
        "Dom\\NamedNodeMap",
        "getNamedItem",
        node_list::run_map_get_named_item,
    ),
    (
        "Dom\\NamedNodeMap",
        "getNamedItemNS",
        node_list::run_map_get_named_item_ns,
    ),
    ("Dom\\NamedNodeMap", "count", node_list::run_list_count),
    (
        "Dom\\NamedNodeMap",
        "getIterator",
        node_list::run_list_get_iterator,
    ),
    ("Dom\\DtdNamedNodeMap", "item", node_list::run_map_item),
    (
        "Dom\\DtdNamedNodeMap",
        "getNamedItem",
        node_list::run_map_get_named_item,
    ),
    (
        "Dom\\DtdNamedNodeMap",
        "getNamedItemNS",
        node_list::run_map_get_named_item_ns,
    ),
    ("Dom\\DtdNamedNodeMap", "count", node_list::run_list_count),
    (
        "Dom\\DtdNamedNodeMap",
        "getIterator",
        node_list::run_list_get_iterator,
    ),
    ("Dom\\HTMLCollection", "item", node_list::run_list_item),
    (
        "Dom\\HTMLCollection",
        "namedItem",
        node_list::run_collection_named_item,
    ),
    ("Dom\\HTMLCollection", "count", node_list::run_list_count),
    (
        "Dom\\HTMLCollection",
        "getIterator",
        node_list::run_list_get_iterator,
    ),
    (
        "Dom\\CharacterData",
        "substringData",
        node_method::run_character_data_substring_data,
    ),
    (
        "Dom\\CharacterData",
        "appendData",
        node_method::run_character_data_append_data,
    ),
    (
        "Dom\\CharacterData",
        "insertData",
        node_method::run_character_data_insert_data,
    ),
    (
        "Dom\\CharacterData",
        "deleteData",
        node_method::run_character_data_delete_data,
    ),
    (
        "Dom\\CharacterData",
        "replaceData",
        node_method::run_character_data_replace_data,
    ),
    (
        "Dom\\CharacterData",
        "remove",
        tree_method::run_child_remove,
    ),
    (
        "Dom\\CharacterData",
        "before",
        tree_method::run_child_before,
    ),
    ("Dom\\CharacterData", "after", tree_method::run_child_after),
    (
        "Dom\\CharacterData",
        "replaceWith",
        tree_method::run_child_replace_with,
    ),
    ("Dom\\Attr", "isId", node_method::run_attr_is_id),
    ("Dom\\Attr", "rename", modern_node::run_node_rename),
    (
        "Dom\\Element",
        "hasAttributes",
        node_method::run_node_has_attributes,
    ),
    (
        "Dom\\Element",
        "getAttributeNames",
        element::run_element_get_attribute_names,
    ),
    (
        "Dom\\Element",
        "getAttribute",
        element::run_element_get_attribute,
    ),
    (
        "Dom\\Element",
        "getAttributeNS",
        element::run_element_get_attribute_ns,
    ),
    (
        "Dom\\Element",
        "setAttribute",
        element::run_element_set_attribute,
    ),
    (
        "Dom\\Element",
        "setAttributeNS",
        element::run_element_set_attribute_ns,
    ),
    (
        "Dom\\Element",
        "removeAttribute",
        element::run_element_remove_attribute,
    ),
    (
        "Dom\\Element",
        "removeAttributeNS",
        element::run_element_remove_attribute_ns,
    ),
    (
        "Dom\\Element",
        "toggleAttribute",
        element::run_element_toggle_attribute,
    ),
    (
        "Dom\\Element",
        "hasAttribute",
        element::run_element_has_attribute,
    ),
    (
        "Dom\\Element",
        "hasAttributeNS",
        element::run_element_has_attribute_ns,
    ),
    (
        "Dom\\Element",
        "getAttributeNode",
        element::run_element_get_attribute_node,
    ),
    (
        "Dom\\Element",
        "getAttributeNodeNS",
        element::run_element_get_attribute_node_ns,
    ),
    (
        "Dom\\Element",
        "setAttributeNode",
        element::run_element_set_attribute_node,
    ),
    (
        "Dom\\Element",
        "setAttributeNodeNS",
        element::run_element_set_attribute_node_ns,
    ),
    (
        "Dom\\Element",
        "removeAttributeNode",
        element::run_element_remove_attribute_node,
    ),
    (
        "Dom\\Element",
        "getElementsByTagName",
        node_list::run_modern_get_elements_by_tag_name,
    ),
    (
        "Dom\\Element",
        "getElementsByTagNameNS",
        node_list::run_get_elements_by_tag_name_ns,
    ),
    (
        "Dom\\Element",
        "getElementsByClassName",
        node_list::run_get_elements_by_class_name,
    ),
    (
        "Dom\\Element",
        "insertAdjacentElement",
        element::run_element_insert_adjacent_element,
    ),
    (
        "Dom\\Element",
        "insertAdjacentText",
        element::run_element_insert_adjacent_text,
    ),
    (
        "Dom\\Element",
        "insertAdjacentHTML",
        inner_html::run_element_insert_adjacent_html,
    ),
    (
        "Dom\\Element",
        "setIdAttribute",
        element::run_element_set_id_attribute,
    ),
    (
        "Dom\\Element",
        "setIdAttributeNS",
        element::run_element_set_id_attribute_ns,
    ),
    (
        "Dom\\Element",
        "setIdAttributeNode",
        element::run_element_set_id_attribute_node,
    ),
    ("Dom\\Element", "remove", tree_method::run_child_remove),
    ("Dom\\Element", "before", tree_method::run_child_before),
    ("Dom\\Element", "after", tree_method::run_child_after),
    (
        "Dom\\Element",
        "replaceWith",
        tree_method::run_child_replace_with,
    ),
    ("Dom\\Element", "append", tree_method::run_parent_append),
    ("Dom\\Element", "prepend", tree_method::run_parent_prepend),
    (
        "Dom\\Element",
        "replaceChildren",
        tree_method::run_parent_replace_children,
    ),
    (
        "Dom\\Element",
        "querySelector",
        css_selector::run_query_selector,
    ),
    (
        "Dom\\Element",
        "querySelectorAll",
        css_selector::run_query_selector_all,
    ),
    ("Dom\\Element", "closest", css_selector::run_element_closest),
    ("Dom\\Element", "matches", css_selector::run_element_matches),
    (
        "Dom\\Element",
        "getInScopeNamespaces",
        modern_node::run_element_get_in_scope_namespaces,
    ),
    (
        "Dom\\Element",
        "getDescendantNamespaces",
        modern_node::run_element_get_descendant_namespaces,
    ),
    ("Dom\\Element", "rename", modern_node::run_node_rename),
    ("Dom\\Text", "splitText", node_method::run_text_split_text),
    ("Dom\\DocumentType", "remove", tree_method::run_child_remove),
    ("Dom\\DocumentType", "before", tree_method::run_child_before),
    ("Dom\\DocumentType", "after", tree_method::run_child_after),
    (
        "Dom\\DocumentType",
        "replaceWith",
        tree_method::run_child_replace_with,
    ),
    ("Dom\\XPath", "__construct", xpath::run_xpath_construct),
    ("Dom\\XPath", "evaluate", xpath::run_xpath_evaluate),
    ("Dom\\XPath", "query", xpath::run_xpath_query),
    (
        "Dom\\XPath",
        "registerNamespace",
        xpath::run_xpath_register_namespace,
    ),
    (
        "Dom\\XPath",
        "registerPhpFunctions",
        xpath::run_xpath_register_php_functions,
    ),
    (
        "Dom\\XPath",
        "registerPhpFunctionNS",
        xpath::run_xpath_register_php_function_ns,
    ),
    ("Dom\\XPath", "quote", xpath::run_xpath_quote),
    ("Dom\\TokenList", "item", token_list::run_token_list_item),
    (
        "Dom\\TokenList",
        "contains",
        token_list::run_token_list_contains,
    ),
    ("Dom\\TokenList", "add", token_list::run_token_list_add),
    (
        "Dom\\TokenList",
        "remove",
        token_list::run_token_list_remove,
    ),
    (
        "Dom\\TokenList",
        "toggle",
        token_list::run_token_list_toggle,
    ),
    (
        "Dom\\TokenList",
        "replace",
        token_list::run_token_list_replace,
    ),
    (
        "Dom\\TokenList",
        "supports",
        token_list::run_token_list_supports,
    ),
    ("Dom\\TokenList", "count", token_list::run_token_list_count),
    (
        "Dom\\TokenList",
        "getIterator",
        token_list::run_token_list_get_iterator,
    ),
];
