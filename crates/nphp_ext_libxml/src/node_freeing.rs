//! Freeing nodes no PHP object holds, ported from php-src's
//! `php_libxml_node_free_list()`, `php_libxml_node_free()` and
//! `php_libxml_node_free_resource()`.
//!
//! A node a PHP object holds (its `_private` field set by DOM, or pinned
//! by SimpleXML: [`crate::is_node_held`]) is never freed with its parent:
//! it is unlinked and lives on until its objects go away. php-src
//! recurses into the children; this walks them with its own stack, so a
//! deep tree can't overflow the thread's.

use std::ffi::c_void;

use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlChar, xmlDoc, xmlEntity, xmlNode, xmlNs};

/// One step of freeing a list of nodes.
enum FreeStep {
    /// Go through a list, from this node on.
    VisitList(*mut xmlNode),
    /// Unlink and free this node (its children are gone by then).
    FreeNode(*mut xmlNode),
}

/// Frees a list of siblings and their subtrees, except the nodes PHP
/// objects hold, which are unlinked instead (php-src's
/// `php_libxml_node_free_list()`).
///
/// # Safety
/// `first_node` is NULL or the first of a list of live nodes nobody else
/// frees.
pub unsafe fn free_node_list(first_node: *mut xmlNode) {
    let mut step_items = vec![FreeStep::VisitList(first_node)];
    while let Some(free_step) = step_items.pop() {
        match free_step {
            FreeStep::VisitList(current_node) => {
                if current_node.is_null() {
                    continue;
                }
                // SAFETY: a live node of the list being freed.
                unsafe {
                    let next_node = (*current_node).next;
                    if crate::is_node_held(current_node) {
                        libxml2_sys::xmlUnlinkNode(current_node);
                        if (*current_node).type_ == libxml2_sys::XML_ELEMENT_NODE {
                            // The subtree keeps namespace declarations of
                            // its own, so it survives the declaring
                            // ancestor.
                            libxml2_sys::xmlReconciliateNs((*current_node).doc, current_node);
                        }
                        step_items.push(FreeStep::VisitList(next_node));
                        continue;
                    }
                    step_items.push(FreeStep::VisitList(next_node));
                    step_items.push(FreeStep::FreeNode(current_node));
                    match (*current_node).type_ {
                        libxml2_sys::XML_ENTITY_REF_NODE | libxml2_sys::XML_NOTATION_NODE => {}
                        libxml2_sys::XML_ENTITY_DECL => {
                            unlink_entity_declaration(current_node.cast());
                        }
                        libxml2_sys::XML_ATTRIBUTE_NODE => {
                            let attribute_node = current_node.cast::<libxml2_sys::xmlAttr>();
                            if !(*current_node).doc.is_null()
                                && (*attribute_node).atype == libxml2_sys::XML_ATTRIBUTE_ID
                            {
                                libxml2_sys::xmlRemoveID((*current_node).doc, attribute_node);
                            }
                            step_items.push(FreeStep::VisitList((*current_node).children));
                        }
                        libxml2_sys::XML_ATTRIBUTE_DECL
                        | libxml2_sys::XML_DTD_NODE
                        | libxml2_sys::XML_DOCUMENT_TYPE_NODE
                        | libxml2_sys::XML_NAMESPACE_DECL
                        | libxml2_sys::XML_TEXT_NODE => {
                            step_items.push(FreeStep::VisitList((*current_node).children));
                        }
                        _ => {
                            step_items.push(FreeStep::VisitList((*current_node).properties.cast()));
                            step_items.push(FreeStep::VisitList((*current_node).children));
                        }
                    }
                }
            }
            FreeStep::FreeNode(current_node) => {
                // SAFETY: a live node whose children were freed or
                // unlinked; nobody holds it.
                unsafe {
                    libxml2_sys::xmlUnlinkNode(current_node);
                    free_single_node(current_node);
                }
            }
        }
    }
}

/// Frees a node whose PHP object went away, if no tree and no other PHP
/// object holds it (php-src's `php_libxml_node_free_resource()`); the
/// node's `_private` must already be cleared by its DOM object.
///
/// # Safety
/// `node_pointer` is NULL or a live node.
pub unsafe fn free_node_resource(node_pointer: *mut xmlNode) {
    // SAFETY: as the caller promises.
    if node_pointer.is_null() || unsafe { crate::is_node_held(node_pointer) } {
        return;
    }
    // SAFETY: as the caller promises.
    unsafe {
        match (*node_pointer).type_ {
            libxml2_sys::XML_DOCUMENT_NODE | libxml2_sys::XML_HTML_DOCUMENT_NODE => {}
            libxml2_sys::XML_ENTITY_REF_NODE => {
                if (*node_pointer).parent.is_null() {
                    free_single_node(node_pointer);
                }
            }
            node_type => {
                if (*node_pointer).parent.is_null() || node_type == libxml2_sys::XML_NAMESPACE_DECL
                {
                    free_node_list((*node_pointer).children);
                    if node_type == libxml2_sys::XML_ELEMENT_NODE {
                        free_node_list((*node_pointer).properties.cast());
                    }
                    free_single_node(node_pointer);
                }
            }
        }
    }
}

/// Keeps namespace declarations alive on the document after their
/// element goes away (php-src's `php_libxml_set_old_ns_list()`): another
/// node may still point at them.
///
/// # Safety
/// `document_pointer` is NULL or a live document; `first_namespace` to
/// `last_namespace` is a list nobody else owns.
pub unsafe fn set_old_namespace_list(
    document_pointer: *mut xmlDoc,
    first_namespace: *mut xmlNs,
    last_namespace: *mut xmlNs,
) {
    if document_pointer.is_null() {
        return;
    }
    // SAFETY: as the caller promises.
    unsafe {
        if (*document_pointer).oldNs.is_null() {
            let xml_namespace =
                libxml2_sys::nphp_xml_malloc(std::mem::size_of::<xmlNs>()).cast::<xmlNs>();
            if xml_namespace.is_null() {
                return;
            }
            std::ptr::write_bytes(xml_namespace, 0, 1);
            (*xml_namespace).type_ = libxml2_sys::XML_NAMESPACE_DECL;
            (*xml_namespace).href =
                libxml2_sys::xmlStrdup(c"http://www.w3.org/XML/1998/namespace".as_ptr().cast());
            (*xml_namespace).prefix = libxml2_sys::xmlStrdup(c"xml".as_ptr().cast());
            (*document_pointer).oldNs = xml_namespace;
        } else {
            (*last_namespace).next = (*(*document_pointer).oldNs).next;
        }
        (*(*document_pointer).oldNs).next = first_namespace;
    }
}

/// php-src's `php_libxml_set_old_ns()`.
///
/// # Safety
/// As [`set_old_namespace_list`], for one namespace.
pub unsafe fn set_old_namespace(document_pointer: *mut xmlDoc, namespace_pointer: *mut xmlNs) {
    // SAFETY: as the caller promises.
    unsafe { set_old_namespace_list(document_pointer, namespace_pointer, namespace_pointer) };
}

/// php-src's `php_libxml_unlink_entity_decl()`: libxml2 only unlinks an
/// entity from a DTD attached to a document, so look at the DTD itself.
unsafe fn unlink_entity_declaration(entity_pointer: *mut xmlEntity) {
    // SAFETY: a live entity declaration.
    unsafe {
        let dtd_pointer = (*entity_pointer).parent;
        if dtd_pointer.is_null() {
            return;
        }
        let entity_name = (*entity_pointer).name;
        if libxml2_sys::xmlHashLookup((*dtd_pointer).entities, entity_name)
            == entity_pointer.cast::<c_void>()
        {
            libxml2_sys::xmlHashRemoveEntry((*dtd_pointer).entities, entity_name, None);
        }
        if libxml2_sys::xmlHashLookup((*dtd_pointer).pentities, entity_name)
            == entity_pointer.cast::<c_void>()
        {
            libxml2_sys::xmlHashRemoveEntry((*dtd_pointer).pentities, entity_name, None);
        }
    }
}

/// php-src's `php_libxml_unlink_entity()`, a hash scanner: drops the
/// entities PHP objects hold from a DTD that is going away.
unsafe extern "C" fn unlink_held_entity(
    entity_payload: *mut c_void,
    entity_table: *mut c_void,
    entity_name: *const xmlChar,
) {
    let entity_pointer = entity_payload.cast::<xmlEntity>();
    // SAFETY: libxml2 passes the table's live entries.
    unsafe {
        if !(*entity_pointer)._private.is_null() {
            libxml2_sys::xmlHashRemoveEntry(entity_table, entity_name, None);
        }
    }
}

/// php-src's `php_libxml_node_free()`.
///
/// # Safety
/// `node_pointer` is a live, unlinked node nobody holds.
unsafe fn free_single_node(node_pointer: *mut xmlNode) {
    // SAFETY: as the caller promises.
    unsafe {
        match (*node_pointer).type_ {
            libxml2_sys::XML_ATTRIBUTE_NODE => libxml2_sys::xmlFreeProp(node_pointer.cast()),
            libxml2_sys::XML_ENTITY_DECL => {
                let entity_pointer = node_pointer.cast::<xmlEntity>();
                if (*entity_pointer).etype != libxml2_sys::XML_INTERNAL_PREDEFINED_ENTITY {
                    unlink_entity_declaration(entity_pointer);
                    libxml2_sys::xmlFreeEntity(entity_pointer);
                }
            }
            libxml2_sys::XML_NOTATION_NODE => {
                // DOM's notation nodes are entities in disguise, made by
                // DOM itself (php-src's `create_notation()`).
                let entity_pointer = node_pointer.cast::<xmlEntity>();
                libxml2_sys::nphp_xml_free((*node_pointer).name as *mut c_void);
                libxml2_sys::nphp_xml_free((*entity_pointer).ExternalID as *mut c_void);
                libxml2_sys::nphp_xml_free((*entity_pointer).SystemID as *mut c_void);
                libxml2_sys::nphp_xml_free(node_pointer.cast());
            }
            libxml2_sys::XML_ELEMENT_DECL | libxml2_sys::XML_ATTRIBUTE_DECL => {}
            libxml2_sys::XML_NAMESPACE_DECL => {
                if !(*node_pointer).ns.is_null() {
                    libxml2_sys::xmlFreeNs((*node_pointer).ns);
                    (*node_pointer).ns = std::ptr::null_mut();
                }
                (*node_pointer).type_ = libxml2_sys::XML_ELEMENT_NODE;
                libxml2_sys::xmlFreeNode(node_pointer);
            }
            libxml2_sys::XML_DTD_NODE => {
                let dtd_pointer = node_pointer.cast::<libxml2_sys::xmlDtd>();
                if (*dtd_pointer)._private.is_null() {
                    libxml2_sys::xmlHashScan(
                        (*dtd_pointer).entities,
                        Some(unlink_held_entity),
                        (*dtd_pointer).entities,
                    );
                    libxml2_sys::xmlHashScan(
                        (*dtd_pointer).pentities,
                        Some(unlink_held_entity),
                        (*dtd_pointer).pentities,
                    );
                }
                libxml2_sys::xmlFreeDtd(dtd_pointer);
            }
            libxml2_sys::XML_ELEMENT_NODE => {
                if !(*node_pointer).nsDef.is_null() && !(*node_pointer).doc.is_null() {
                    let first_namespace = (*node_pointer).nsDef;
                    let mut last_namespace = first_namespace;
                    while !(*last_namespace).next.is_null() {
                        last_namespace = (*last_namespace).next;
                    }
                    set_old_namespace_list((*node_pointer).doc, first_namespace, last_namespace);
                    (*node_pointer).nsDef = std::ptr::null_mut();
                }
                libxml2_sys::xmlFreeNode(node_pointer);
            }
            _ => libxml2_sys::xmlFreeNode(node_pointer),
        }
    }
}
