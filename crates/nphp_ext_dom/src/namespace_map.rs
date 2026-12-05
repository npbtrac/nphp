//! The state PHP 8.4's `Dom\` documents keep beside libxml2 (php-src's
//! `php_dom_private_data`) and their namespace mapper (php-src's
//! `namespace_compat.c`).
//!
//! A modern document is marked by a bit of `xmlDoc.properties` that
//! libxml2 doesn't use, with its HTML quirks mode in two more bits, so
//! the mark lives (and dies) with the document whoever holds it.
//!
//! The namespace mapper shares one `xmlNs` per (prefix, namespace URI)
//! among a document's nodes: in modern documents namespace declarations
//! are ordinary `xmlns` attributes, never `nsDef` lists. The shared
//! namespaces are kept in the document's `oldNs` list (after libxml2's
//! own `xml` namespace, which must stay first), so `xmlFreeDoc()` frees
//! them with the document.

use std::ffi::c_int;

use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlAttr, xmlDoc, xmlNode, xmlNs};

use crate::dom_object::read_text;
use crate::tree_edit::find_next_in_tree;

pub(crate) const XHTML_NAMESPACE_URI: &[u8] = b"http://www.w3.org/1999/xhtml";
pub(crate) const MATHML_NAMESPACE_URI: &[u8] = b"http://www.w3.org/1998/Math/MathML";
pub(crate) const SVG_NAMESPACE_URI: &[u8] = b"http://www.w3.org/2000/svg";
pub(crate) const XLINK_NAMESPACE_URI: &[u8] = b"http://www.w3.org/1999/xlink";

/// The `xmlDoc.properties` bit of a document made by the modern API.
const MODERN_DOCUMENT_FLAG: c_int = 1 << 24;
/// The `xmlDoc.properties` bit of a document `dom_import_simplexml()`
/// locked to the classic DOM's classes.
const LEGACY_DOCUMENT_FLAG: c_int = 1 << 27;
/// The two bits of an HTML document's quirks mode.
const QUIRKS_MODE_SHIFT: u32 = 25;
const QUIRKS_MODE_MASK: c_int = 3 << QUIRKS_MODE_SHIFT;

/// lexbor's quirks modes.
pub(crate) const QUIRKS_MODE_NONE: i32 = 0;
pub(crate) const QUIRKS_MODE_QUIRKS: i32 = 2;

/// Whether `document_pointer` (which may be NULL) was made by the
/// modern API.
pub(crate) fn is_modern_document(document_pointer: *const xmlDoc) -> bool {
    // SAFETY: a live document or NULL.
    !document_pointer.is_null()
        && unsafe { (*document_pointer).properties } & MODERN_DOCUMENT_FLAG != 0
}

/// Whether `dom_import_simplexml()` locked a document to the classic
/// DOM.
pub(crate) fn is_legacy_document(document_pointer: *const xmlDoc) -> bool {
    // SAFETY: a live document or NULL.
    !document_pointer.is_null()
        && unsafe { (*document_pointer).properties } & LEGACY_DOCUMENT_FLAG != 0
}

/// Locks a document to the classic DOM.
pub(crate) fn mark_legacy_document(document_pointer: *mut xmlDoc) {
    // SAFETY: a live document.
    unsafe { (*document_pointer).properties |= LEGACY_DOCUMENT_FLAG };
}

/// php-src's `dom_document_convert_to_modern()`: marks a document made
/// elsewhere (SimpleXML) as modern, its declarations turned into
/// `xmlns` attributes.
pub(crate) fn convert_to_modern(document_pointer: *mut xmlDoc) {
    mark_modern_document(document_pointer);
    // SAFETY: a live document.
    unsafe {
        let mut child_node = (*document_pointer).children;
        while !child_node.is_null() {
            if (*child_node).type_ == libxml2_sys::XML_ELEMENT_NODE {
                mark_attribute_list(document_pointer, child_node);
                mark_subtree_namespaces(document_pointer, child_node);
            }
            child_node = (*child_node).next;
        }
    }
}

/// Marks a document as made by the modern API.
pub(crate) fn mark_modern_document(document_pointer: *mut xmlDoc) {
    // SAFETY: a live document.
    unsafe { (*document_pointer).properties |= MODERN_DOCUMENT_FLAG };
}

/// Whether a node belongs to a modern document (php-src's
/// `php_dom_follow_spec_node()`).
pub(crate) fn is_modern_node(node_pointer: *const xmlNode) -> bool {
    if node_pointer.is_null() {
        return false;
    }
    // SAFETY: a live node.
    unsafe {
        let node_type = (*node_pointer).type_;
        if node_type == libxml2_sys::XML_DOCUMENT_NODE
            || node_type == libxml2_sys::XML_HTML_DOCUMENT_NODE
        {
            return is_modern_document(node_pointer.cast());
        }
        is_modern_document((*node_pointer).doc)
    }
}

/// The quirks mode the HTML parser gave a document.
pub(crate) fn read_quirks_mode(document_pointer: *const xmlDoc) -> i32 {
    if document_pointer.is_null() {
        return QUIRKS_MODE_NONE;
    }
    // SAFETY: a live document.
    (unsafe { (*document_pointer).properties } & QUIRKS_MODE_MASK) >> QUIRKS_MODE_SHIFT
}

pub(crate) fn write_quirks_mode(document_pointer: *mut xmlDoc, quirks_mode: i32) {
    // SAFETY: a live document.
    unsafe {
        (*document_pointer).properties = ((*document_pointer).properties & !QUIRKS_MODE_MASK)
            | ((quirks_mode & 3) << QUIRKS_MODE_SHIFT);
    }
}

/// Whether two libxml2 strings are equal, a NULL one equal to "".
fn are_bytes_equal(first_pointer: *const u8, second_bytes: &[u8]) -> bool {
    read_text(first_pointer) == second_bytes
}

/// Makes sure the document's `oldNs` list starts with libxml2's `xml`
/// namespace (`xmlTreeEnsureXMLDecl()`, which `xmlSearchNs()` runs).
fn ensure_xml_declaration(document_pointer: *mut xmlDoc) -> *mut xmlNs {
    // SAFETY: a live document.
    unsafe {
        if (*document_pointer).oldNs.is_null() {
            libxml2_sys::xmlSearchNs(
                document_pointer,
                document_pointer.cast(),
                c"xml".as_ptr().cast(),
            );
        }
        (*document_pointer).oldNs
    }
}

/// php-src's `php_dom_libxml_ns_mapper_get_ns()`: the document's shared
/// namespace for a prefix and URI (NULL for no prefix and no URI).
pub(crate) fn find_mapped_namespace(
    document_pointer: *mut xmlDoc,
    prefix_bytes: Option<&[u8]>,
    uri_bytes: Option<&[u8]>,
) -> *mut xmlNs {
    let prefix_bytes = prefix_bytes.unwrap_or_default();
    let uri_bytes = uri_bytes.unwrap_or_default();
    if prefix_bytes.is_empty() && uri_bytes.is_empty() {
        return std::ptr::null_mut();
    }
    if document_pointer.is_null() {
        return std::ptr::null_mut();
    }
    let first_namespace = ensure_xml_declaration(document_pointer);
    if first_namespace.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: walking and extending the document's own list.
    unsafe {
        let mut current_namespace = first_namespace;
        while !current_namespace.is_null() {
            if are_bytes_equal((*current_namespace).href, uri_bytes)
                && are_bytes_equal((*current_namespace).prefix, prefix_bytes)
                && ((*current_namespace).prefix.is_null() == prefix_bytes.is_empty())
            {
                return current_namespace;
            }
            current_namespace = (*current_namespace).next;
        }
        let uri_c = crate::dom_object::make_c_text(uri_bytes);
        let prefix_c = crate::dom_object::make_c_text(prefix_bytes);
        let new_namespace = libxml2_sys::xmlNewNs(
            std::ptr::null_mut(),
            uri_c.as_ptr().cast(),
            if prefix_bytes.is_empty() {
                std::ptr::null()
            } else {
                prefix_c.as_ptr().cast()
            },
        );
        if new_namespace.is_null() {
            return std::ptr::null_mut();
        }
        // After the `xml` namespace, which must stay first.
        (*new_namespace).next = (*first_namespace).next;
        (*first_namespace).next = new_namespace;
        new_namespace
    }
}

/// php-src's `php_dom_libxml_ns_mapper_get_ns_raw_strings_nullsafe()`
/// for libxml2 strings.
pub(crate) fn find_mapped_raw_namespace(
    document_pointer: *mut xmlDoc,
    prefix_pointer: *const u8,
    uri_pointer: *const u8,
) -> *mut xmlNs {
    find_mapped_namespace(
        document_pointer,
        Some(read_text(prefix_pointer)),
        Some(read_text(uri_pointer)),
    )
}

/// php-src's `php_dom_libxml_ns_mapper_ensure_html_ns()`.
pub(crate) fn find_html_namespace(document_pointer: *mut xmlDoc) -> *mut xmlNs {
    find_mapped_namespace(document_pointer, None, Some(XHTML_NAMESPACE_URI))
}

/// Whether a node's namespace is `namespace_uri` (php-src's
/// `php_dom_ns_is_fast()`).
pub(crate) fn has_namespace_uri(node_pointer: *const xmlNode, namespace_uri: &[u8]) -> bool {
    // SAFETY: a live node; its namespace is live with it.
    unsafe {
        let namespace_pointer = (*node_pointer).ns;
        !namespace_pointer.is_null() && read_text((*namespace_pointer).href) == namespace_uri
    }
}

/// Whether an element is in the HTML namespace.
pub(crate) fn is_html_element(node_pointer: *const xmlNode) -> bool {
    has_namespace_uri(node_pointer, XHTML_NAMESPACE_URI)
}

/// php-src's `php_dom_ns_is_html_and_document_is_html()`.
pub(crate) fn is_html_in_html_document(node_pointer: *const xmlNode) -> bool {
    // SAFETY: a live node.
    unsafe {
        let document_pointer = (*node_pointer).doc;
        !document_pointer.is_null()
            && (*document_pointer).type_ == libxml2_sys::XML_HTML_DOCUMENT_NODE
            && is_html_element(node_pointer)
    }
}

/// php-src's `php_dom_ns_compat_mark_attribute()`: the `xmlns`
/// attribute of a namespace declaration.
pub(crate) fn mark_namespace_attribute(
    document_pointer: *mut xmlDoc,
    element_node: *mut xmlNode,
    namespace_pointer: *mut xmlNs,
) -> *mut xmlAttr {
    // SAFETY: a live element and declaration.
    unsafe {
        let (xmlns_namespace, attribute_name) = if (*namespace_pointer).prefix.is_null() {
            (
                find_mapped_namespace(
                    document_pointer,
                    None,
                    Some(crate::dom_object::XMLNS_NAMESPACE_URI),
                ),
                c"xmlns".as_ptr().cast::<u8>(),
            )
        } else {
            (
                find_mapped_namespace(
                    document_pointer,
                    Some(b"xmlns"),
                    Some(crate::dom_object::XMLNS_NAMESPACE_URI),
                ),
                (*namespace_pointer).prefix,
            )
        };
        libxml2_sys::xmlSetNsProp(
            element_node,
            xmlns_namespace,
            attribute_name,
            (*namespace_pointer).href,
        )
    }
}

/// Moves a declaration to the document's `oldNs` list (php-src's
/// `php_libxml_set_old_ns()`).
fn keep_old_namespace(document_pointer: *mut xmlDoc, namespace_pointer: *mut xmlNs) {
    let first_namespace = ensure_xml_declaration(document_pointer);
    // SAFETY: the document's own list.
    unsafe {
        if first_namespace.is_null() {
            (*document_pointer).oldNs = namespace_pointer;
            return;
        }
        (*namespace_pointer).next = (*first_namespace).next;
        (*first_namespace).next = namespace_pointer;
    }
}

/// php-src's `php_dom_ns_compat_mark_attribute_list()`: turns an
/// element's namespace declarations into `xmlns` attributes in front of
/// its other attributes.
pub(crate) fn mark_attribute_list(document_pointer: *mut xmlDoc, element_node: *mut xmlNode) {
    // SAFETY: a live element of the document.
    unsafe {
        if (*element_node).nsDef.is_null() {
            return;
        }
        let old_attributes = (*element_node).properties;
        (*element_node).properties = std::ptr::null_mut();
        let mut namespace_pointer = (*element_node).nsDef;
        let mut last_added: *mut xmlAttr = std::ptr::null_mut();
        while !namespace_pointer.is_null() {
            let added_attribute =
                mark_namespace_attribute(document_pointer, element_node, namespace_pointer);
            if !added_attribute.is_null() {
                last_added = added_attribute;
            }
            let next_namespace = (*namespace_pointer).next;
            (*namespace_pointer).next = std::ptr::null_mut();
            keep_old_namespace(document_pointer, namespace_pointer);
            namespace_pointer = next_namespace;
        }
        if last_added.is_null() {
            (*element_node).properties = old_attributes;
        } else if !old_attributes.is_null() {
            (*last_added).next = old_attributes;
            (*old_attributes).prev = last_added;
        }
        (*element_node).nsDef = std::ptr::null_mut();
    }
}

/// php-src's `dom_mark_namespaces_as_attributes_too()` over a subtree.
pub(crate) fn mark_subtree_namespaces(document_pointer: *mut xmlDoc, base_node: *mut xmlNode) {
    // SAFETY: walking a live tree.
    unsafe {
        let mut current_node = (*base_node).children;
        while !current_node.is_null() {
            if (*current_node).type_ == libxml2_sys::XML_ELEMENT_NODE {
                mark_attribute_list(document_pointer, current_node);
            }
            current_node = find_next_in_tree(current_node, base_node);
        }
    }
}

/// php-src's `php_dom_libxml_reconcile_modern()`: points the namespaces
/// of a subtree at the document's shared ones.
pub(crate) fn reconcile_modern_namespaces(
    document_pointer: *mut xmlDoc,
    node_pointer: *mut xmlNode,
) {
    if document_pointer.is_null() {
        return;
    }
    let mut mapped_items: Vec<(*mut xmlNs, *mut xmlNs)> = Vec::new();
    let mut map_namespace = |old_namespace: *mut xmlNs| -> *mut xmlNs {
        if let Some((_, new_namespace)) = mapped_items
            .iter()
            .rev()
            .find(|(source_namespace, _)| *source_namespace == old_namespace)
        {
            return *new_namespace;
        }
        // SAFETY: a live namespace of the node.
        let new_namespace = unsafe {
            find_mapped_raw_namespace(
                document_pointer,
                (*old_namespace).prefix,
                (*old_namespace).href,
            )
        };
        if mapped_items.len() < 64 {
            mapped_items.push((old_namespace, new_namespace));
        }
        new_namespace
    };
    // SAFETY: walking a live tree.
    unsafe {
        if (*node_pointer).type_ == libxml2_sys::XML_ATTRIBUTE_NODE {
            if !(*node_pointer).ns.is_null() {
                (*node_pointer).ns = map_namespace((*node_pointer).ns);
            }
            return;
        }
        if (*node_pointer).type_ != libxml2_sys::XML_ELEMENT_NODE {
            return;
        }
        let mut current_node = node_pointer;
        while !current_node.is_null() {
            if (*current_node).type_ == libxml2_sys::XML_ELEMENT_NODE {
                if !(*current_node).ns.is_null() {
                    (*current_node).ns = map_namespace((*current_node).ns);
                }
                let mut attribute_pointer = (*current_node).properties;
                while !attribute_pointer.is_null() {
                    if !(*attribute_pointer).ns.is_null() {
                        (*attribute_pointer).ns = map_namespace((*attribute_pointer).ns);
                    }
                    attribute_pointer = (*attribute_pointer).next;
                }
            }
            current_node = if current_node == node_pointer {
                (*current_node).children
            } else {
                find_next_in_tree(current_node, node_pointer)
            };
        }
    }
}
