//! Tree helpers of the modern DOM shared by its methods and properties.

use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlAttr, xmlDoc, xmlNode};

use crate::dom_object::DomObject;
use crate::namespace_map::{
    is_modern_document, mark_modern_document, mark_namespace_attribute, read_quirks_mode,
    reconcile_modern_namespaces, write_quirks_mode,
};

/// php-src's `php_dom_adopt_node()` for a modern document: the node
/// moves into `new_document`, its namespaces mapped to the document's.
pub(crate) fn adopt_modern_node(
    node_pointer: *mut xmlNode,
    document_object: &DomObject,
    new_document: *mut xmlDoc,
) -> bool {
    crate::document::adopt_node_into(node_pointer, document_object, new_document)
}

/// php-src's `dom_clone_node()` with a namespace mapper: a copy of the
/// node (and its subtree when `is_recursive`) in `document_pointer`,
/// whose namespaces are the target document's shared ones.
pub(crate) fn clone_modern_node(
    node_pointer: *mut xmlNode,
    document_pointer: *mut xmlDoc,
    is_recursive: bool,
) -> *mut xmlNode {
    // SAFETY: live nodes; the copies are linked by hand like php-src does.
    unsafe {
        if (*node_pointer).type_ == libxml2_sys::XML_DTD_NODE {
            let dtd_pointer = libxml2_sys::xmlCopyDtd(node_pointer.cast());
            if !dtd_pointer.is_null() {
                libxml2_sys::xmlSetTreeDoc(dtd_pointer.cast(), document_pointer);
            }
            return dtd_pointer.cast();
        }
        let source_type = (*node_pointer).type_;
        let is_document = source_type == libxml2_sys::XML_DOCUMENT_NODE
            || source_type == libxml2_sys::XML_HTML_DOCUMENT_NODE;
        let cloned_node = clone_subtree(node_pointer, document_pointer, is_recursive);
        if cloned_node.is_null() {
            return cloned_node;
        }
        if is_document {
            let cloned_document = cloned_node.cast::<xmlDoc>();
            if is_modern_document(node_pointer.cast()) {
                mark_modern_document(cloned_document);
                write_quirks_mode(cloned_document, read_quirks_mode(node_pointer.cast()));
            }
        }
        let cloned_document = (*cloned_node).doc;
        if cloned_document != (*node_pointer).doc {
            if is_document || (*cloned_node).type_ == libxml2_sys::XML_DOCUMENT_FRAG_NODE {
                let mut child_node = (*cloned_node).children;
                while !child_node.is_null() {
                    reconcile_modern_namespaces(cloned_document, child_node);
                    child_node = (*child_node).next;
                }
            } else {
                reconcile_modern_namespaces(cloned_document, cloned_node);
            }
        }
        cloned_node
    }
}

/// php-src's `dom_clone_container_helper()`: a shallow copy whose
/// declarations become `xmlns` attributes and whose namespaces are still
/// the original's (the reconciliation maps them).
fn clone_container(source_node: *mut xmlNode, document_pointer: *mut xmlDoc) -> *mut xmlNode {
    // SAFETY: plain libxml2 copies of a live node.
    unsafe {
        let cloned_node = libxml2_sys::xmlDocCopyNode(source_node, document_pointer, 0);
        if cloned_node.is_null() {
            return cloned_node;
        }
        (*cloned_node).ns = (*source_node).ns;
        if (*source_node).type_ != libxml2_sys::XML_ELEMENT_NODE {
            return cloned_node;
        }
        let target_document = (*cloned_node).doc;
        let mut last_added: *mut xmlAttr = std::ptr::null_mut();
        let mut namespace_pointer = (*source_node).nsDef;
        while !namespace_pointer.is_null() {
            mark_namespace_attribute(target_document, cloned_node, namespace_pointer);
            namespace_pointer = (*namespace_pointer).next;
        }
        if !(*cloned_node).properties.is_null() {
            last_added = (*cloned_node).properties;
            while !(*last_added).next.is_null() {
                last_added = (*last_added).next;
            }
        }
        let mut attribute_pointer = (*source_node).properties;
        while !attribute_pointer.is_null() {
            let new_attribute =
                libxml2_sys::xmlDocCopyNode(attribute_pointer.cast(), document_pointer, 0)
                    .cast::<xmlAttr>();
            if new_attribute.is_null() {
                libxml2_sys::xmlFreeNode(cloned_node);
                return std::ptr::null_mut();
            }
            if last_added.is_null() {
                (*cloned_node).properties = new_attribute;
            } else {
                (*new_attribute).prev = last_added;
                (*last_added).next = new_attribute;
            }
            (*new_attribute).parent = cloned_node;
            (*new_attribute).ns = (*attribute_pointer).ns;
            last_added = new_attribute;
            attribute_pointer = (*attribute_pointer).next;
        }
        cloned_node
    }
}

/// php-src's `dom_clone_helper()`: the copy of a subtree, walked without
/// recursion.
fn clone_subtree(
    source_root: *mut xmlNode,
    document_pointer: *mut xmlDoc,
    is_recursive: bool,
) -> *mut xmlNode {
    let outer_clone = clone_container(source_root, document_pointer);
    // SAFETY: live nodes; the copies are linked by hand.
    unsafe {
        let source_type = (*source_root).type_;
        if outer_clone.is_null()
            || !is_recursive
            || !matches!(
                source_type,
                libxml2_sys::XML_ELEMENT_NODE
                    | libxml2_sys::XML_DOCUMENT_FRAG_NODE
                    | libxml2_sys::XML_DOCUMENT_NODE
                    | libxml2_sys::XML_HTML_DOCUMENT_NODE
            )
        {
            return outer_clone;
        }
        let mut target_document = document_pointer;
        if source_type == libxml2_sys::XML_DOCUMENT_NODE
            || source_type == libxml2_sys::XML_HTML_DOCUMENT_NODE
        {
            target_document = outer_clone.cast();
            let original_subset = (*source_root.cast::<xmlDoc>()).intSubset;
            if !original_subset.is_null() {
                let copied_subset = libxml2_sys::xmlCopyDtd(original_subset);
                if copied_subset.is_null() {
                    libxml2_sys::xmlFreeNode(outer_clone);
                    return std::ptr::null_mut();
                }
                (*target_document).intSubset = copied_subset;
                (*copied_subset).parent = target_document;
                libxml2_sys::xmlSetTreeDoc(copied_subset.cast(), target_document);
                (*target_document).children = copied_subset.cast();
                (*target_document).last = copied_subset.cast();
            }
        }
        let mut cloned_parent = outer_clone;
        let mut source_node = (*source_root).children;
        while !source_node.is_null() {
            let cloned_node = match (*source_node).type_ {
                libxml2_sys::XML_ELEMENT_NODE => clone_container(source_node, target_document),
                libxml2_sys::XML_DTD_NODE => std::ptr::null_mut(),
                _ => libxml2_sys::xmlDocCopyNode(source_node, target_document, 1),
            };
            if !cloned_node.is_null() {
                if (*cloned_parent).children.is_null() {
                    (*cloned_parent).children = cloned_node;
                } else {
                    (*cloned_node).prev = (*cloned_parent).last;
                    (*(*cloned_parent).last).next = cloned_node;
                }
                (*cloned_node).parent = cloned_parent;
                (*cloned_parent).last = cloned_node;
            }
            if (*source_node).type_ == libxml2_sys::XML_ELEMENT_NODE
                && !(*source_node).children.is_null()
                && !cloned_node.is_null()
            {
                cloned_parent = cloned_node;
                source_node = (*source_node).children;
                continue;
            }
            if !(*source_node).next.is_null() {
                source_node = (*source_node).next;
                continue;
            }
            loop {
                source_node = (*source_node).parent;
                if source_node == source_root || source_node.is_null() {
                    return outer_clone;
                }
                cloned_parent = (*cloned_parent).parent;
                if !(*source_node).next.is_null() {
                    break;
                }
            }
            source_node = (*source_node).next;
        }
        outer_clone
    }
}
