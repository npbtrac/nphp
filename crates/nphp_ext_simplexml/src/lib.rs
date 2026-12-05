//! PHP's `SimpleXML` extension (`SimpleXMLElement`, `SimpleXMLIterator`,
//! `simplexml_load_string()`, ...), ported from php-src's
//! `ext/simplexml/simplexml.c` (PHP 8.5.13) on the vendored libxml2.
//!
//! Each object carries a [`sxe_object::SxePayload`]: a node of a libxml2
//! document and what it iterates. Its properties, dimensions, casts,
//! comparison and iteration are computed by the object handlers
//! (`property_access`), as php-src's are. A document is shared with the
//! dom extension through `nphp_ext_libxml` (`simplexml_import_dom()`,
//! `dom_import_simplexml()`).

use std::rc::Rc;

use nphp_ext_api::{ExtensionModule, NativeClass, NativeHandler, ObjectPayload};

mod element_method;
mod property_access;
mod sxe_object;

/// The `SimpleXML` extension.
pub static SIMPLEXML_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "SimpleXML",
    extension_version: "8.5.13",
    stub_source: include_str!("simplexml.stub.php"),
    function_items: SIMPLEXML_FUNCTION_ITEMS,
    method_items: SIMPLEXML_METHOD_ITEMS,
    class_items: &[NativeClass {
        class_name: "SimpleXMLElement",
        create_payload: Some(make_element_payload),
    }],
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

fn make_element_payload() -> Rc<dyn ObjectPayload> {
    // DOM finds the node of a SimpleXML object through libxml (php-src
    // registers the export when the extension starts).
    nphp_ext_libxml::register_node_export(element_method::export_element_node);
    // XSLTProcessor::transformToDoc() makes its `$returnClass` this way.
    nphp_ext_libxml::register_node_attacher(element_method::attach_element_node);
    Rc::new(sxe_object::SxePayload::default())
}

const SIMPLEXML_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("simplexml_load_file", element_method::run_load_file),
    ("simplexml_load_string", element_method::run_load_string),
    ("simplexml_import_dom", element_method::run_import_dom),
];

const SIMPLEXML_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("SimpleXMLElement", "xpath", element_method::run_xpath),
    (
        "SimpleXMLElement",
        "registerXPathNamespace",
        element_method::run_register_xpath_namespace,
    ),
    ("SimpleXMLElement", "asXML", element_method::run_as_xml),
    ("SimpleXMLElement", "saveXML", element_method::run_as_xml),
    (
        "SimpleXMLElement",
        "getNamespaces",
        element_method::run_get_namespaces,
    ),
    (
        "SimpleXMLElement",
        "getDocNamespaces",
        element_method::run_get_doc_namespaces,
    ),
    ("SimpleXMLElement", "children", element_method::run_children),
    (
        "SimpleXMLElement",
        "attributes",
        element_method::run_attributes,
    ),
    (
        "SimpleXMLElement",
        "__construct",
        element_method::run_construct,
    ),
    (
        "SimpleXMLElement",
        "addChild",
        element_method::run_add_child,
    ),
    (
        "SimpleXMLElement",
        "addAttribute",
        element_method::run_add_attribute,
    ),
    ("SimpleXMLElement", "getName", element_method::run_get_name),
    (
        "SimpleXMLElement",
        "__toString",
        element_method::run_to_string,
    ),
    (
        "SimpleXMLElement",
        "__debugInfo",
        element_method::run_debug_info,
    ),
    ("SimpleXMLElement", "count", element_method::run_count),
    ("SimpleXMLElement", "rewind", element_method::run_rewind),
    ("SimpleXMLElement", "valid", element_method::run_valid),
    ("SimpleXMLElement", "current", element_method::run_current),
    ("SimpleXMLElement", "key", element_method::run_key),
    ("SimpleXMLElement", "next", element_method::run_next),
    (
        "SimpleXMLElement",
        "hasChildren",
        element_method::run_has_children,
    ),
    (
        "SimpleXMLElement",
        "getChildren",
        element_method::run_get_children,
    ),
];
