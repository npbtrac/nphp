//! `DOMNode`'s methods and those of the small node classes, ported from
//! php-src's `node.c`, `domimplementation.c`, `documentfragment.c`,
//! `characterdata.c`, `attr.c`, `text.c`, `comment.c`, `cdatasection.c`,
//! `entityreference.c` and `processinginstruction.c` (legacy DOM paths).
//!
//! php-src recurses into the tree for `normalize()` and `isEqualNode()`;
//! these walk it with their own stack, so a deep tree can't overflow the
//! thread's.

use std::ffi::{c_int, c_void};
use std::rc::Rc;

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, ObjectPayload, PhpString,
    PhpValue,
};
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlAttr, xmlDoc, xmlDtd, xmlEntity, xmlNode, xmlNs};

use crate::dom_object::{
    ClassFamily, DocumentHolder, DomObject, DomPayload, HIERARCHY_REQUEST_ERR, INDEX_SIZE_ERR,
    INVALID_CHARACTER_ERR, INVALID_STATE_ERR, NAMESPACE_ERR, NO_MODIFICATION_ALLOWED_ERR,
    NOT_FOUND_ERR, WRONG_DOCUMENT_ERR, create_node_value, finish_libxml_call, make_c_text,
    raise_dom_error, raise_dom_message, read_node_argument, read_optional_node_argument, read_text,
    read_this_node, read_this_object, run_libxml, take_text,
};
use crate::property_handler::{count_utf8_chars, has_valid_children};
use crate::tree_edit::{
    adopt_documentless_node, append_text_unmerged, check_legacy_insertion, has_node_object,
    insert_fragment, is_read_only, reconcile_attribute_namespace, reconcile_namespace_list,
    reconcile_namespaces, remove_replaced_attribute,
};

// php-src's DOCUMENT_POSITION_* bits.
const POSITION_DISCONNECTED: i64 = 0x01;
const POSITION_PRECEDING: i64 = 0x02;
const POSITION_FOLLOWING: i64 = 0x04;
const POSITION_CONTAINS: i64 = 0x08;
const POSITION_CONTAINED_BY: i64 = 0x10;
const POSITION_IMPLEMENTATION_SPECIFIC: i64 = 0x20;

// ---- cloning ----

/// php-src's `dom_clone_node()` (legacy DOM: no namespace mapper).
fn clone_dom_node(
    node_pointer: *mut xmlNode,
    document_pointer: *mut xmlDoc,
    is_deep: bool,
) -> *mut xmlNode {
    if crate::namespace_map::is_modern_node(node_pointer) {
        return crate::modern_tree::clone_modern_node(node_pointer, document_pointer, is_deep);
    }
    // SAFETY: plain libxml2 copies of a live node.
    unsafe {
        if (*node_pointer).type_ == libxml2_sys::XML_DTD_NODE {
            let dtd_pointer = libxml2_sys::xmlCopyDtd(node_pointer.cast::<xmlDtd>());
            if !dtd_pointer.is_null() {
                libxml2_sys::xmlSetTreeDoc(dtd_pointer.cast(), document_pointer);
            }
            return dtd_pointer.cast();
        }
        let extended_mode = if !is_deep && (*node_pointer).type_ == libxml2_sys::XML_ELEMENT_NODE {
            2
        } else {
            is_deep as c_int
        };
        libxml2_sys::xmlDocCopyNode(node_pointer, document_pointer, extended_mode)
    }
}

/// A new holder for a cloned document, with the original's settings
/// (php-src's `dom_copy_document_ref()`).
fn create_cloned_holder(
    cloned_document: *mut xmlDoc,
    original_holder: Option<&Rc<DocumentHolder>>,
) -> Rc<DocumentHolder> {
    let cloned_holder = DocumentHolder::create_holder(cloned_document);
    if let Some(original_holder) = original_holder {
        *cloned_holder.document_props.borrow_mut() =
            original_holder.document_props.borrow().clone();
    }
    cloned_holder
}

/// php-src's `dom_objects_store_clone_obj()`: `clone $node` copies the
/// node (deeply); the copy's node points back at its object the first
/// time the object is used.
pub(crate) fn clone_object_payload(dom_payload: &DomPayload) -> Option<Rc<dyn ObjectPayload>> {
    if matches!(
        dom_payload.class_family,
        ClassFamily::NodeList
            | ClassFamily::NamedNodeMap
            | ClassFamily::XPath
            | ClassFamily::NamespaceNode
            | ClassFamily::Implementation
    ) {
        return None;
    }
    let node_pointer = dom_payload.node_pointer.get();
    if node_pointer.is_null() {
        return None;
    }
    // SAFETY: the payload's live node.
    let original_document = unsafe { (*node_pointer).doc };
    let cloned_node = clone_dom_node(node_pointer, original_document, true);
    let mut cloned_payload = DomPayload::create_payload(dom_payload.class_family);
    cloned_payload.is_modern = dom_payload.is_modern;
    if cloned_node.is_null() {
        return Some(Rc::new(cloned_payload));
    }
    // SAFETY: the new copy.
    let cloned_document = unsafe { (*cloned_node).doc };
    let original_holder = dom_payload.read_holder();
    let cloned_holder = if cloned_document.is_null() {
        None
    } else if cloned_document == original_document {
        original_holder
    } else {
        Some(create_cloned_holder(
            cloned_document,
            original_holder.as_ref(),
        ))
    };
    cloned_payload.node_pointer.set(cloned_node);
    *cloned_payload.document_holder.borrow_mut() = cloned_holder;
    Some(Rc::new(cloned_payload))
}

pub(crate) fn run_node_clone_node(native_context: &mut dyn NativeContext) -> NativeResult {
    let is_deep = native_context.is_argument_passed(0) && native_context.read_bool_argument(0);
    let (this_object, node_pointer) = read_this_node(native_context)?;
    // SAFETY: a live node.
    let (node_type, node_document) = unsafe { ((*node_pointer).type_, (*node_pointer).doc) };
    let cloned_node = clone_dom_node(node_pointer, node_document, is_deep);
    if cloned_node.is_null() {
        if this_object.read_payload().is_modern {
            raise_dom_error(native_context, crate::dom_object::INVALID_STATE_ERR, true)?;
        }
        return Ok(PhpValue::Bool(false));
    }
    let is_document = node_type == libxml2_sys::XML_DOCUMENT_NODE
        || node_type == libxml2_sys::XML_HTML_DOCUMENT_NODE;
    if is_document {
        let cloned_holder =
            create_cloned_holder(cloned_node.cast(), this_object.read_holder().as_ref());
        let cloned_value = create_node_value(native_context, cloned_node, None)?;
        if let PhpValue::Object(cloned_object) = &cloned_value
            && let Some(cloned_dom) = DomObject::find_dom_object(cloned_object)
        {
            *cloned_dom.read_payload().document_holder.borrow_mut() = Some(cloned_holder);
        }
        return Ok(cloned_value);
    }
    // SAFETY: a live node and its new copy.
    unsafe {
        if (*cloned_node).type_ == libxml2_sys::XML_ATTRIBUTE_NODE
            && !(*node_pointer).ns.is_null()
            && (*cloned_node).ns.is_null()
        {
            (*cloned_node).ns = (*node_pointer).ns;
        }
    }
    create_node_value(native_context, cloned_node, Some(&this_object))
}

// ---- insertion and removal ----

/// php-src's `dom_node_insert_before_legacy()`.
pub(crate) fn run_node_insert_before(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, parent_node) = read_this_node(native_context)?;
    let (_, child_node) = read_node_argument(native_context, 0)?;
    let reference_node = read_optional_node_argument(native_context, 1)?;
    if !has_valid_children(parent_node) {
        return Ok(PhpValue::Bool(false));
    }
    let is_strict = this_object.is_strict_error();
    if !check_legacy_insertion(native_context, parent_node, child_node, is_strict, true)? {
        return Ok(PhpValue::Bool(false));
    }
    let mut reference_pointer: *mut xmlNode = std::ptr::null_mut();
    if let Some((_, reference_node)) = reference_node {
        reference_pointer = reference_node;
        // SAFETY: live nodes.
        if unsafe { (*reference_pointer).parent } != parent_node {
            raise_dom_error(native_context, NOT_FOUND_ERR, is_strict)?;
            return Ok(PhpValue::Bool(false));
        }
        if reference_pointer == child_node {
            // SAFETY: a live node.
            reference_pointer = unsafe { (*child_node).next };
        }
    }
    adopt_documentless_node(child_node, parent_node, &this_object);
    this_object.invalidate_list_cache();
    let new_child: *mut xmlNode;
    // SAFETY: live nodes, checked above.
    unsafe {
        if !reference_pointer.is_null() {
            if !(*child_node).parent.is_null() {
                libxml2_sys::xmlUnlinkNode(child_node);
            }
            let reference_previous = (*reference_pointer).prev;
            if (*child_node).type_ == libxml2_sys::XML_TEXT_NODE
                && ((*reference_pointer).type_ == libxml2_sys::XML_TEXT_NODE
                    || (!reference_previous.is_null()
                        && (*reference_previous).type_ == libxml2_sys::XML_TEXT_NODE))
            {
                new_child = child_node;
                (*new_child).parent = (*reference_pointer).parent;
                (*new_child).next = reference_pointer;
                (*new_child).prev = (*reference_pointer).prev;
                (*reference_pointer).prev = new_child;
                if !(*new_child).prev.is_null() {
                    (*(*new_child).prev).next = new_child;
                }
                if !(*new_child).parent.is_null()
                    && (*(*new_child).parent).children == reference_pointer
                {
                    (*(*new_child).parent).children = new_child;
                }
            } else if (*child_node).type_ == libxml2_sys::XML_ATTRIBUTE_NODE {
                if remove_replaced_attribute((*reference_pointer).parent, child_node) {
                    return create_node_value(native_context, child_node, Some(&this_object));
                }
                new_child = libxml2_sys::xmlAddPrevSibling(reference_pointer, child_node);
                if new_child.is_null() {
                    return Err(cannot_add_error());
                }
            } else if (*child_node).type_ == libxml2_sys::XML_DOCUMENT_FRAG_NODE {
                let last_node = (*child_node).last;
                new_child = insert_fragment(
                    parent_node,
                    (*reference_pointer).prev,
                    reference_pointer,
                    child_node,
                );
                if !new_child.is_null() {
                    reconcile_namespace_list((*parent_node).doc, new_child, last_node);
                }
            } else {
                new_child = libxml2_sys::xmlAddPrevSibling(reference_pointer, child_node);
                if new_child.is_null() {
                    return Err(cannot_add_error());
                }
                reconcile_namespaces((*parent_node).doc, new_child);
            }
        } else {
            if !(*child_node).parent.is_null() {
                libxml2_sys::xmlUnlinkNode(child_node);
            }
            let last_node = (*parent_node).last;
            if (*child_node).type_ == libxml2_sys::XML_TEXT_NODE
                && !last_node.is_null()
                && (*last_node).type_ == libxml2_sys::XML_TEXT_NODE
            {
                append_text_unmerged(parent_node, child_node);
                new_child = child_node;
            } else if (*child_node).type_ == libxml2_sys::XML_ATTRIBUTE_NODE {
                if remove_replaced_attribute(parent_node, child_node) {
                    return create_node_value(native_context, child_node, Some(&this_object));
                }
                new_child = libxml2_sys::xmlAddChild(parent_node, child_node);
                if new_child.is_null() {
                    return Err(cannot_add_error());
                }
            } else if (*child_node).type_ == libxml2_sys::XML_DOCUMENT_FRAG_NODE {
                let fragment_last = (*child_node).last;
                new_child = insert_fragment(
                    parent_node,
                    (*parent_node).last,
                    std::ptr::null_mut(),
                    child_node,
                );
                if !new_child.is_null() {
                    reconcile_namespace_list((*parent_node).doc, new_child, fragment_last);
                }
            } else {
                new_child = libxml2_sys::xmlAddChild(parent_node, child_node);
                if new_child.is_null() {
                    return Err(cannot_add_error());
                }
                reconcile_namespaces((*parent_node).doc, new_child);
            }
        }
    }
    create_node_value(native_context, new_child, Some(&this_object))
}

fn cannot_add_error() -> NativeError {
    NativeError::create_throw(
        "Error",
        "Cannot add newnode as the previous sibling of refnode",
    )
}

/// php-src's `dom_node_append_child_legacy()`.
pub(crate) fn run_node_append_child(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, parent_node) = read_this_node(native_context)?;
    let (_, mut child_node) = read_node_argument(native_context, 0)?;
    if !has_valid_children(parent_node) {
        return Ok(PhpValue::Bool(false));
    }
    let is_strict = this_object.is_strict_error();
    if !check_legacy_insertion(native_context, parent_node, child_node, is_strict, true)? {
        return Ok(PhpValue::Bool(false));
    }
    adopt_documentless_node(child_node, parent_node, &this_object);
    let new_child: *mut xmlNode;
    // SAFETY: live nodes, checked above.
    unsafe {
        if !(*child_node).parent.is_null() {
            libxml2_sys::xmlUnlinkNode(child_node);
        }
        let last_node = (*parent_node).last;
        if (*child_node).type_ == libxml2_sys::XML_TEXT_NODE
            && !last_node.is_null()
            && (*last_node).type_ == libxml2_sys::XML_TEXT_NODE
        {
            append_text_unmerged(parent_node, child_node);
            new_child = child_node;
        } else if (*child_node).type_ == libxml2_sys::XML_ATTRIBUTE_NODE {
            remove_replaced_attribute(parent_node, child_node);
            new_child = libxml2_sys::xmlAddChild(parent_node, child_node);
            if new_child.is_null() {
                raise_dom_error(native_context, INVALID_STATE_ERR, is_strict)?;
                return Ok(PhpValue::Bool(false));
            }
            reconcile_attribute_namespace(new_child.cast::<xmlAttr>());
        } else if (*child_node).type_ == libxml2_sys::XML_DOCUMENT_FRAG_NODE {
            let fragment_last = (*child_node).last;
            new_child = insert_fragment(
                parent_node,
                (*parent_node).last,
                std::ptr::null_mut(),
                child_node,
            );
            if !new_child.is_null() {
                reconcile_namespace_list((*parent_node).doc, new_child, fragment_last);
            }
        } else if (*child_node).type_ == libxml2_sys::XML_DTD_NODE {
            if !(*(*parent_node).doc).intSubset.is_null() {
                raise_dom_message(
                    native_context,
                    HIERARCHY_REQUEST_ERR,
                    "A document may only contain one document type",
                    is_strict,
                )?;
                return Ok(PhpValue::Bool(false));
            }
            new_child = libxml2_sys::xmlAddChild(parent_node, child_node);
            if new_child.is_null() {
                raise_dom_error(native_context, INVALID_STATE_ERR, is_strict)?;
                return Ok(PhpValue::Bool(false));
            }
            (*(*parent_node).doc).intSubset = new_child.cast();
        } else {
            new_child = libxml2_sys::xmlAddChild(parent_node, child_node);
            if new_child.is_null() {
                raise_dom_error(native_context, INVALID_STATE_ERR, is_strict)?;
                return Ok(PhpValue::Bool(false));
            }
            reconcile_namespaces((*parent_node).doc, new_child);
        }
    }
    child_node = new_child;
    this_object.invalidate_list_cache();
    create_node_value(native_context, child_node, Some(&this_object))
}

/// php-src's `dom_node_replace_child()` (legacy).
/// php-src's `dom_replace_node_validity_checks()`.
fn check_modern_replacement(
    native_context: &mut dyn NativeContext,
    parent_node: *mut xmlNode,
    new_child: *mut xmlNode,
    old_child: *mut xmlNode,
) -> Result<(), NativeError> {
    let create_error = |native_context: &mut dyn NativeContext, error_message: &str| {
        crate::dom_object::create_dom_exception(
            native_context,
            HIERARCHY_REQUEST_ERR,
            error_message,
        )
    };
    let default_message = crate::dom_object::describe_error_code(HIERARCHY_REQUEST_ERR);
    if crate::tree_edit::is_parent_invalid(parent_node)
        || !crate::tree_edit::is_hierarchy_valid(parent_node, new_child)
    {
        return Err(create_error(native_context, default_message));
    }
    // SAFETY: live nodes.
    unsafe {
        if (*old_child).parent != parent_node {
            return Err(crate::dom_object::create_dom_exception(
                native_context,
                NOT_FOUND_ERR,
                crate::dom_object::describe_error_code(NOT_FOUND_ERR),
            ));
        }
        let new_type = (*new_child).type_;
        if !matches!(
            new_type,
            libxml2_sys::XML_DOCUMENT_FRAG_NODE
                | libxml2_sys::XML_DTD_NODE
                | libxml2_sys::XML_ELEMENT_NODE
                | libxml2_sys::XML_TEXT_NODE
                | libxml2_sys::XML_CDATA_SECTION_NODE
                | libxml2_sys::XML_COMMENT_NODE
                | libxml2_sys::XML_PI_NODE
        ) {
            return Err(create_error(native_context, default_message));
        }
        let is_document = matches!(
            (*parent_node).type_,
            libxml2_sys::XML_DOCUMENT_NODE | libxml2_sys::XML_HTML_DOCUMENT_NODE
        );
        if is_document
            && (new_type == libxml2_sys::XML_TEXT_NODE
                || new_type == libxml2_sys::XML_CDATA_SECTION_NODE)
        {
            return Err(create_error(
                native_context,
                "Cannot insert text as a child of a document",
            ));
        }
        if !is_document && new_type == libxml2_sys::XML_DTD_NODE {
            return Err(create_error(
                native_context,
                "Cannot insert a document type into anything other than a document",
            ));
        }
        if !is_document {
            return Ok(());
        }
        let has_element = if new_type == libxml2_sys::XML_DOCUMENT_FRAG_NODE {
            crate::tree_edit::check_fragment_children(native_context, new_child)?
        } else {
            new_type == libxml2_sys::XML_ELEMENT_NODE
        };
        if has_element {
            if libxml2_sys::xmlDocGetRootElement(parent_node.cast()) != old_child {
                return Err(create_error(
                    native_context,
                    "Cannot have more than one element child in a document",
                ));
            }
            if crate::tree_edit::has_sibling_of_type(old_child, libxml2_sys::XML_DTD_NODE, true) {
                return Err(create_error(
                    native_context,
                    "Document types must be the first child in a document",
                ));
            }
        } else if new_type == libxml2_sys::XML_DTD_NODE {
            let document_pointer = parent_node.cast::<xmlDoc>();
            if (*document_pointer).intSubset.cast::<xmlNode>() != old_child
                || crate::tree_edit::has_sibling_of_type(
                    old_child,
                    libxml2_sys::XML_ELEMENT_NODE,
                    false,
                )
            {
                return Err(create_error(
                    native_context,
                    "Document types must be the first child in a document",
                ));
            }
        }
    }
    Ok(())
}

pub(crate) fn run_node_replace_child(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, parent_node) = read_this_node(native_context)?;
    let (_, new_child) = read_node_argument(native_context, 0)?;
    let (_, old_child) = read_node_argument(native_context, 1)?;
    let is_strict = this_object.is_strict_error();
    let is_modern = this_object.read_payload().is_modern;
    // SAFETY: live nodes.
    unsafe {
        if (*new_child).doc != (*parent_node).doc && !(*new_child).doc.is_null() {
            raise_dom_error(native_context, WRONG_DOCUMENT_ERR, is_strict)?;
            return Ok(PhpValue::Bool(false));
        }
    }
    if is_modern {
        check_modern_replacement(native_context, parent_node, new_child, old_child)?;
    } else {
        // SAFETY: a live node.
        if !has_valid_children(parent_node) || unsafe { (*parent_node).children.is_null() } {
            return Ok(PhpValue::Bool(false));
        }
        if !check_legacy_insertion(native_context, parent_node, new_child, is_strict, false)? {
            return Ok(PhpValue::Bool(false));
        }
    }
    // SAFETY: live nodes.
    unsafe {
        if ((*old_child).type_ == libxml2_sys::XML_ATTRIBUTE_NODE)
            != ((*new_child).type_ == libxml2_sys::XML_ATTRIBUTE_NODE)
        {
            raise_dom_error(native_context, HIERARCHY_REQUEST_ERR, is_strict)?;
            return Ok(PhpValue::Bool(false));
        }
        if (*old_child).parent != parent_node {
            raise_dom_error(native_context, NOT_FOUND_ERR, is_strict)?;
            return Ok(PhpValue::Bool(false));
        }
    }
    adopt_documentless_node(new_child, parent_node, &this_object);
    // SAFETY: live nodes, checked above.
    unsafe {
        if (*new_child).type_ == libxml2_sys::XML_DOCUMENT_FRAG_NODE {
            let previous_node = (*old_child).prev;
            let next_node = (*old_child).next;
            libxml2_sys::xmlUnlinkNode(old_child);
            let fragment_last = (*new_child).last;
            let inserted_node = insert_fragment(parent_node, previous_node, next_node, new_child);
            if !inserted_node.is_null() && !is_modern {
                reconcile_namespace_list((*parent_node).doc, inserted_node, fragment_last);
            }
        } else if old_child != new_child {
            let internal_subset = libxml2_sys::xmlGetIntSubset((*parent_node).doc);
            let is_doctype_replaced = internal_subset.cast::<xmlNode>() == old_child;
            libxml2_sys::xmlReplaceNode(old_child, new_child);
            if !is_modern {
                reconcile_namespaces((*parent_node).doc, new_child);
            }
            if is_doctype_replaced {
                (*(*parent_node).doc).intSubset = new_child.cast();
            }
        }
    }
    this_object.invalidate_list_cache();
    create_node_value(native_context, old_child, Some(&this_object))
}

/// php-src's `dom_node_remove_child()`.
pub(crate) fn run_node_remove_child(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, parent_node) = read_this_node(native_context)?;
    let (_, child_node) = read_node_argument(native_context, 0)?;
    let is_strict = this_object.is_strict_error();
    // SAFETY: live nodes.
    unsafe {
        if (*parent_node).children.is_null() || (*child_node).parent != parent_node {
            raise_dom_error(native_context, NOT_FOUND_ERR, is_strict)?;
            return Ok(PhpValue::Bool(false));
        }
        if is_read_only(parent_node)
            || (!(*child_node).parent.is_null() && is_read_only((*child_node).parent))
        {
            raise_dom_error(native_context, NO_MODIFICATION_ALLOWED_ERR, is_strict)?;
            return Ok(PhpValue::Bool(false));
        }
        libxml2_sys::xmlUnlinkNode(child_node);
    }
    this_object.invalidate_list_cache();
    create_node_value(native_context, child_node, Some(&this_object))
}

// ---- simple queries ----

pub(crate) fn run_node_has_child_nodes(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, node_pointer) = read_this_node(native_context)?;
    // SAFETY: a live node.
    Ok(PhpValue::Bool(
        has_valid_children(node_pointer) && !unsafe { (*node_pointer).children }.is_null(),
    ))
}

pub(crate) fn run_node_has_attributes(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, node_pointer) = read_this_node(native_context)?;
    // SAFETY: a live node.
    Ok(PhpValue::Bool(unsafe {
        (*node_pointer).type_ == libxml2_sys::XML_ELEMENT_NODE
            && !(*node_pointer).properties.is_null()
    }))
}

/// php-src's `dom_has_feature()`.
fn has_dom_feature(feature_bytes: &[u8], version_bytes: &[u8]) -> bool {
    if matches!(version_bytes, b"1.0" | b"2.0" | b"") {
        return feature_bytes.eq_ignore_ascii_case(b"XML")
            || (feature_bytes.eq_ignore_ascii_case(b"Core") && version_bytes == b"1.0");
    }
    false
}

pub(crate) fn run_node_is_supported(native_context: &mut dyn NativeContext) -> NativeResult {
    let feature_text = native_context.read_string_argument(0);
    let version_text = native_context.read_string_argument(1);
    Ok(PhpValue::Bool(has_dom_feature(
        feature_text.get_byte_slice(),
        version_text.get_byte_slice(),
    )))
}

pub(crate) fn run_implementation_has_feature(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    run_node_is_supported(native_context)
}

pub(crate) fn run_node_is_same_node(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, this_node) = read_this_node(native_context)?;
    let (_, other_node) = read_node_argument(native_context, 0)?;
    Ok(PhpValue::Bool(this_node == other_node))
}

pub(crate) fn run_node_get_node_path(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, node_pointer) = read_this_node(native_context)?;
    // SAFETY: a live node.
    Ok(
        match take_text(unsafe { libxml2_sys::xmlGetNodePath(node_pointer) }) {
            Some(path_bytes) => PhpValue::String(PhpString::from(path_bytes)),
            None => PhpValue::Null,
        },
    )
}

pub(crate) fn run_node_get_line_no(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, node_pointer) = read_this_node(native_context)?;
    // SAFETY: a live node.
    Ok(PhpValue::Int(
        unsafe { libxml2_sys::xmlGetLineNo(node_pointer) } as i64,
    ))
}

pub(crate) fn run_node_contains(native_context: &mut dyn NativeContext) -> NativeResult {
    let other_node = match native_context.read_argument(0).resolve_reference() {
        PhpValue::Object(other_object) => crate::dom_object::read_object_node(&other_object)?.1,
        _ => return Ok(PhpValue::Bool(false)),
    };
    let (_, this_node) = read_this_node(native_context)?;
    let mut current_node = other_node;
    while !current_node.is_null() {
        if current_node == this_node {
            return Ok(PhpValue::Bool(true));
        }
        // SAFETY: walking up the parents of a live node.
        current_node = unsafe { (*current_node).parent };
    }
    Ok(PhpValue::Bool(false))
}

pub(crate) fn run_node_get_root_node(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, mut node_pointer) = read_this_node(native_context)?;
    // SAFETY: walking up the parents of a live node.
    unsafe {
        while !(*node_pointer).parent.is_null() {
            node_pointer = (*node_pointer).parent;
        }
    }
    create_node_value(native_context, node_pointer, Some(&this_object))
}

pub(crate) fn run_node_sleep(native_context: &mut dyn NativeContext) -> NativeResult {
    Err(reject_serialization(native_context, "Serialization"))
}

pub(crate) fn run_node_wakeup(native_context: &mut dyn NativeContext) -> NativeResult {
    Err(reject_serialization(native_context, "Unserialization"))
}

fn reject_serialization(native_context: &mut dyn NativeContext, action_word: &str) -> NativeError {
    let class_name = native_context
        .get_this_object()
        .map(|this_object| this_object.get_display_class_name())
        .unwrap_or_default();
    let lower_word = action_word.to_ascii_lowercase();
    NativeError::create_throw(
        "Exception",
        format!(
            "{action_word} of '{class_name}' is not allowed, unless {lower_word} methods are implemented in a subclass"
        ),
    )
}

// ---- namespaces ----

pub(crate) fn run_node_lookup_prefix(native_context: &mut dyn NativeContext) -> NativeResult {
    let namespace_text = native_context.read_string_argument(0);
    let (_, node_pointer) = read_this_node(native_context)?;
    if namespace_text.get_length() == 0 {
        return Ok(PhpValue::Null);
    }
    // SAFETY: a live node and its namespaces.
    unsafe {
        let lookup_node = match (*node_pointer).type_ {
            libxml2_sys::XML_ELEMENT_NODE => node_pointer,
            libxml2_sys::XML_DOCUMENT_NODE | libxml2_sys::XML_HTML_DOCUMENT_NODE => {
                libxml2_sys::xmlDocGetRootElement(node_pointer.cast())
            }
            libxml2_sys::XML_ENTITY_NODE
            | libxml2_sys::XML_NOTATION_NODE
            | libxml2_sys::XML_DOCUMENT_FRAG_NODE
            | libxml2_sys::XML_DOCUMENT_TYPE_NODE
            | libxml2_sys::XML_DTD_NODE => return Ok(PhpValue::Null),
            _ => (*node_pointer).parent,
        };
        if !lookup_node.is_null() {
            let namespace_c = make_c_text(namespace_text.get_byte_slice());
            let found_namespace = libxml2_sys::xmlSearchNsByHref(
                (*lookup_node).doc,
                lookup_node,
                namespace_c.as_ptr().cast(),
            );
            if !found_namespace.is_null() && !(*found_namespace).prefix.is_null() {
                return Ok(PhpValue::String(PhpString::from(read_text(
                    (*found_namespace).prefix,
                ))));
            }
        }
    }
    Ok(PhpValue::Null)
}

pub(crate) fn run_node_is_default_namespace(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let namespace_text = native_context.read_string_argument(0);
    let (_, mut node_pointer) = read_this_node(native_context)?;
    if namespace_text.get_length() == 0 {
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: a live node and its namespaces.
    unsafe {
        let node_type = (*node_pointer).type_;
        if node_type == libxml2_sys::XML_DOCUMENT_NODE
            || node_type == libxml2_sys::XML_HTML_DOCUMENT_NODE
        {
            node_pointer = libxml2_sys::xmlDocGetRootElement(node_pointer.cast());
            if node_pointer.is_null() {
                return Ok(PhpValue::Bool(false));
            }
        }
        let found_namespace =
            libxml2_sys::xmlSearchNs((*node_pointer).doc, node_pointer, std::ptr::null());
        Ok(PhpValue::Bool(
            !found_namespace.is_null()
                && read_text((*found_namespace).href) == namespace_text.get_byte_slice(),
        ))
    }
}

pub(crate) fn run_node_lookup_namespace_uri(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let prefix_text = native_context.read_optional_string_argument(0);
    let (_, mut node_pointer) = read_this_node(native_context)?;
    // SAFETY: a live node and its namespaces.
    unsafe {
        let node_type = (*node_pointer).type_;
        if node_type == libxml2_sys::XML_DOCUMENT_NODE
            || node_type == libxml2_sys::XML_HTML_DOCUMENT_NODE
        {
            node_pointer = libxml2_sys::xmlDocGetRootElement(node_pointer.cast());
            if node_pointer.is_null() {
                return Ok(PhpValue::Null);
            }
        }
        let prefix_c = prefix_text
            .as_ref()
            .map(|prefix_text| make_c_text(prefix_text.get_byte_slice()));
        let found_namespace = libxml2_sys::xmlSearchNs(
            (*node_pointer).doc,
            node_pointer,
            prefix_c
                .as_ref()
                .map_or(std::ptr::null(), |prefix_c| prefix_c.as_ptr().cast()),
        );
        if !found_namespace.is_null() && !(*found_namespace).href.is_null() {
            return Ok(PhpValue::String(PhpString::from(read_text(
                (*found_namespace).href,
            ))));
        }
    }
    Ok(PhpValue::Null)
}

// ---- normalize() ----

/// php-src's `dom_merge_adjacent_exclusive_text_nodes()`.
fn merge_adjacent_texts(node_pointer: *mut xmlNode) {
    // SAFETY: a live text node and its siblings.
    unsafe {
        let mut next_node = (*node_pointer).next;
        while !next_node.is_null() && (*next_node).type_ == libxml2_sys::XML_TEXT_NODE {
            let following_node = (*next_node).next;
            if !(*next_node).content.is_null() {
                libxml2_sys::xmlNodeAddContent(node_pointer, (*next_node).content);
            }
            libxml2_sys::xmlUnlinkNode(next_node);
            if !has_node_object(next_node) {
                libxml2_sys::xmlFreeNode(next_node);
            }
            next_node = following_node;
        }
    }
}

/// php-src's `php_dom_normalize_legacy()`, walking with its own stack.
fn normalize_legacy(base_node: *mut xmlNode) {
    let mut pending_items = vec![base_node];
    while let Some(parent_node) = pending_items.pop() {
        // SAFETY: live nodes of the tree being normalized.
        unsafe {
            let mut child_node = (*parent_node).children;
            while !child_node.is_null() {
                match (*child_node).type_ {
                    libxml2_sys::XML_TEXT_NODE => {
                        merge_adjacent_texts(child_node);
                        let content_pointer = (*child_node).content;
                        if content_pointer.is_null() || *content_pointer == 0 {
                            let next_node = (*child_node).next;
                            libxml2_sys::xmlUnlinkNode(child_node);
                            if !has_node_object(child_node) {
                                libxml2_sys::xmlFreeNode(child_node);
                            }
                            child_node = next_node;
                            continue;
                        }
                    }
                    libxml2_sys::XML_ELEMENT_NODE => {
                        pending_items.push(child_node);
                        let mut attribute_node = (*child_node).properties;
                        while !attribute_node.is_null() {
                            pending_items.push(attribute_node.cast());
                            attribute_node = (*attribute_node).next;
                        }
                    }
                    _ => {}
                }
                child_node = (*child_node).next;
            }
        }
    }
}

pub(crate) fn run_node_normalize(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, node_pointer) = read_this_node(native_context)?;
    normalize_legacy(node_pointer);
    Ok(PhpValue::Null)
}

// ---- isEqualNode() ----

fn read_namespace_part(node_pointer: *const xmlNode, is_prefix: bool) -> *const u8 {
    // SAFETY: a live node.
    unsafe {
        let namespace_pointer = (*node_pointer).ns;
        if namespace_pointer.is_null() {
            std::ptr::null()
        } else if is_prefix {
            (*namespace_pointer).prefix
        } else {
            (*namespace_pointer).href
        }
    }
}

fn are_texts_equal(first_text: *const u8, second_text: *const u8) -> bool {
    // SAFETY: NULL or NUL-terminated strings of live nodes.
    unsafe { libxml2_sys::xmlStrEqual(first_text, second_text) != 0 }
}

/// php-src's `php_dom_node_is_content_equal()`.
fn is_content_equal(first_node: *const xmlNode, second_node: *const xmlNode) -> bool {
    // SAFETY: live nodes.
    unsafe {
        let first_content = libxml2_sys::xmlNodeGetContent(first_node);
        let second_content = libxml2_sys::xmlNodeGetContent(second_node);
        let is_equal = libxml2_sys::xmlStrEqual(first_content, second_content) != 0;
        libxml2_sys::nphp_xml_free(first_content.cast());
        libxml2_sys::nphp_xml_free(second_content.cast());
        is_equal
    }
}

/// php-src's `php_dom_is_equal_attr()`.
fn is_attribute_equal(first_node: *const xmlNode, second_node: *const xmlNode) -> bool {
    // SAFETY: live attributes.
    unsafe {
        are_texts_equal((*first_node).name, (*second_node).name)
            && are_texts_equal(
                read_namespace_part(first_node, false),
                read_namespace_part(second_node, false),
            )
            && is_content_equal(first_node, second_node)
    }
}

fn collect_list_items<ItemType>(
    mut list_pointer: *mut ItemType,
    read_next: impl Fn(*mut ItemType) -> *mut ItemType,
) -> Vec<*mut ItemType> {
    let mut list_items = Vec::new();
    while !list_pointer.is_null() {
        list_items.push(list_pointer);
        list_pointer = read_next(list_pointer);
    }
    list_items
}

/// php-src's unordered list check for attributes (each must have an
/// equal one in the other list).
fn are_attributes_equal(first_list: *mut xmlAttr, second_list: *mut xmlAttr) -> bool {
    // SAFETY: walking live attribute lists.
    let read_next = |attribute_node: *mut xmlAttr| unsafe { (*attribute_node).next };
    let first_items = collect_list_items(first_list, read_next);
    let second_items = collect_list_items(second_list, read_next);
    first_items.len() == second_items.len()
        && first_items.iter().all(|first_item| {
            second_items.iter().any(|second_item| {
                // SAFETY: live attributes.
                (unsafe { (**first_item).type_ == (**second_item).type_ })
                    && is_attribute_equal(first_item.cast(), second_item.cast())
            })
        })
}

/// php-src's unordered list check for namespace declarations.
fn are_namespaces_equal(first_list: *mut xmlNs, second_list: *mut xmlNs) -> bool {
    // SAFETY: walking live namespace lists.
    let read_next = |namespace_pointer: *mut xmlNs| unsafe { (*namespace_pointer).next };
    let first_items = collect_list_items(first_list, read_next);
    let second_items = collect_list_items(second_list, read_next);
    first_items.len() == second_items.len()
        && first_items.iter().all(|first_item| {
            second_items.iter().any(|second_item| {
                // SAFETY: live namespaces.
                unsafe {
                    (**first_item).type_ == (**second_item).type_
                        && are_texts_equal((**first_item).prefix, (**second_item).prefix)
                        && are_texts_equal((**first_item).href, (**second_item).href)
                }
            })
        })
}

/// php-src's `php_dom_node_is_equal_node()` for the node itself; the
/// children to compare next go onto `pending_items`.
fn compare_single_node(
    first_node: *mut xmlNode,
    second_node: *mut xmlNode,
    pending_items: &mut Vec<(*mut xmlNode, *mut xmlNode)>,
) -> bool {
    // SAFETY: live nodes.
    unsafe {
        let node_type = (*first_node).type_;
        if node_type != (*second_node).type_ {
            return false;
        }
        let push_children = |pending_items: &mut Vec<(*mut xmlNode, *mut xmlNode)>| -> bool {
            let read_next = |child_node: *mut xmlNode| (*child_node).next;
            let first_children = collect_list_items((*first_node).children, read_next);
            let second_children = collect_list_items((*second_node).children, read_next);
            if first_children.len() != second_children.len() {
                return false;
            }
            pending_items.extend(first_children.into_iter().zip(second_children));
            true
        };
        match node_type {
            libxml2_sys::XML_ELEMENT_NODE => {
                are_texts_equal((*first_node).name, (*second_node).name)
                    && are_texts_equal(
                        read_namespace_part(first_node, true),
                        read_namespace_part(second_node, true),
                    )
                    && are_texts_equal(
                        read_namespace_part(first_node, false),
                        read_namespace_part(second_node, false),
                    )
                    && are_attributes_equal((*first_node).properties, (*second_node).properties)
                    && are_namespaces_equal((*first_node).nsDef, (*second_node).nsDef)
                    && push_children(pending_items)
            }
            libxml2_sys::XML_DTD_NODE => {
                let first_dtd = first_node.cast::<xmlDtd>();
                let second_dtd = second_node.cast::<xmlDtd>();
                are_texts_equal((*first_dtd).name, (*second_dtd).name)
                    && are_texts_equal((*first_dtd).ExternalID, (*second_dtd).ExternalID)
                    && are_texts_equal((*first_dtd).SystemID, (*second_dtd).SystemID)
            }
            libxml2_sys::XML_PI_NODE => {
                are_texts_equal((*first_node).name, (*second_node).name)
                    && are_texts_equal((*first_node).content, (*second_node).content)
            }
            libxml2_sys::XML_TEXT_NODE
            | libxml2_sys::XML_COMMENT_NODE
            | libxml2_sys::XML_CDATA_SECTION_NODE => {
                are_texts_equal((*first_node).content, (*second_node).content)
            }
            libxml2_sys::XML_ATTRIBUTE_NODE => is_attribute_equal(first_node, second_node),
            libxml2_sys::XML_ENTITY_REF_NODE => {
                are_texts_equal((*first_node).name, (*second_node).name)
            }
            libxml2_sys::XML_ENTITY_DECL
            | libxml2_sys::XML_NOTATION_NODE
            | libxml2_sys::XML_ENTITY_NODE => {
                let first_entity = first_node.cast::<xmlEntity>();
                let second_entity = second_node.cast::<xmlEntity>();
                (*first_entity).etype == (*second_entity).etype
                    && are_texts_equal((*first_entity).name, (*second_entity).name)
                    && are_texts_equal((*first_entity).ExternalID, (*second_entity).ExternalID)
                    && are_texts_equal((*first_entity).SystemID, (*second_entity).SystemID)
                    && is_content_equal(first_node, second_node)
            }
            libxml2_sys::XML_NAMESPACE_DECL => {
                let first_namespace = first_node.cast::<xmlNs>();
                let second_namespace = second_node.cast::<xmlNs>();
                are_texts_equal((*first_namespace).prefix, (*second_namespace).prefix)
                    && are_texts_equal((*first_namespace).href, (*second_namespace).href)
            }
            libxml2_sys::XML_DOCUMENT_FRAG_NODE
            | libxml2_sys::XML_HTML_DOCUMENT_NODE
            | libxml2_sys::XML_DOCUMENT_NODE => push_children(pending_items),
            _ => false,
        }
    }
}

pub(crate) fn run_node_is_equal_node(native_context: &mut dyn NativeContext) -> NativeResult {
    let other_node = match native_context.read_argument(0).resolve_reference() {
        PhpValue::Object(other_object) => crate::dom_object::read_object_node(&other_object)?.1,
        _ => return Ok(PhpValue::Bool(false)),
    };
    let (_, this_node) = read_this_node(native_context)?;
    if this_node == other_node {
        return Ok(PhpValue::Bool(true));
    }
    let mut pending_items = vec![(this_node, other_node)];
    while let Some((first_node, second_node)) = pending_items.pop() {
        if !compare_single_node(first_node, second_node, &mut pending_items) {
            return Ok(PhpValue::Bool(false));
        }
    }
    Ok(PhpValue::Bool(true))
}

// ---- compareDocumentPosition() ----

pub(crate) fn run_node_compare_document_position(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let (this_object, this_node) = read_this_node(native_context)?;
    let (other_object, other_node) = read_node_argument(native_context, 0)?;
    if this_node == other_node {
        return Ok(PhpValue::Int(0));
    }
    let mut first_node = other_node;
    let mut second_node = this_node;
    let mut first_attribute: *mut xmlNode = std::ptr::null_mut();
    let mut second_attribute: *mut xmlNode = std::ptr::null_mut();
    // SAFETY: live nodes and their ancestors.
    unsafe {
        if (*first_node).type_ == libxml2_sys::XML_ATTRIBUTE_NODE {
            first_attribute = first_node;
            first_node = (*first_attribute).parent;
        }
        if (*second_node).type_ == libxml2_sys::XML_ATTRIBUTE_NODE {
            second_attribute = second_node;
            second_node = (*second_attribute).parent;
            if !first_attribute.is_null() && !first_node.is_null() && second_node == first_node {
                let mut attribute_node = (*second_node).properties.cast::<xmlNode>();
                while !attribute_node.is_null() {
                    if is_attribute_equal(attribute_node, first_attribute) {
                        return Ok(PhpValue::Int(
                            POSITION_IMPLEMENTATION_SPECIFIC | POSITION_PRECEDING,
                        ));
                    } else if is_attribute_equal(attribute_node, second_attribute) {
                        return Ok(PhpValue::Int(
                            POSITION_IMPLEMENTATION_SPECIFIC | POSITION_FOLLOWING,
                        ));
                    }
                    attribute_node = (*attribute_node).next;
                }
            }
        }
        let report_disconnected = |first_node: *mut xmlNode, second_node: *mut xmlNode| {
            let position_ordering = if first_node == second_node {
                if other_object.object_handle.get_object_id()
                    < this_object.object_handle.get_object_id()
                {
                    POSITION_PRECEDING
                } else {
                    POSITION_FOLLOWING
                }
            } else if (first_node as usize) < (second_node as usize) {
                POSITION_PRECEDING
            } else {
                POSITION_FOLLOWING
            };
            Ok(PhpValue::Int(
                POSITION_DISCONNECTED | POSITION_IMPLEMENTATION_SPECIFIC | position_ordering,
            ))
        };
        if first_node.is_null() || second_node.is_null() {
            return report_disconnected(first_node, second_node);
        }
        let mut second_is_ancestor = false;
        let mut first_depth = 0usize;
        let mut first_root = first_node;
        while !(*first_root).parent.is_null() {
            first_root = (*first_root).parent;
            if first_root == second_node {
                second_is_ancestor = true;
            }
            first_depth += 1;
        }
        let mut first_is_ancestor = false;
        let mut second_depth = 0usize;
        let mut second_root = second_node;
        while !(*second_root).parent.is_null() {
            second_root = (*second_root).parent;
            if second_root == first_node {
                first_is_ancestor = true;
            }
            second_depth += 1;
        }
        if first_root != second_root {
            return report_disconnected(first_node, second_node);
        }
        if (first_is_ancestor && first_attribute.is_null())
            || (first_node == second_node && !second_attribute.is_null())
        {
            return Ok(PhpValue::Int(POSITION_CONTAINS | POSITION_PRECEDING));
        }
        if (second_is_ancestor && second_attribute.is_null())
            || (first_node == second_node && !first_attribute.is_null())
        {
            return Ok(PhpValue::Int(POSITION_CONTAINED_BY | POSITION_FOLLOWING));
        }
        if first_is_ancestor {
            return Ok(PhpValue::Int(POSITION_PRECEDING));
        } else if second_is_ancestor {
            return Ok(PhpValue::Int(POSITION_FOLLOWING));
        }
        while first_depth > second_depth {
            first_node = (*first_node).parent;
            first_depth -= 1;
        }
        while second_depth > first_depth {
            second_node = (*second_node).parent;
            second_depth -= 1;
        }
        while (*first_node).parent != (*second_node).parent {
            first_node = (*first_node).parent;
            second_node = (*second_node).parent;
        }
        loop {
            first_node = (*first_node).next;
            if first_node == second_node {
                return Ok(PhpValue::Int(POSITION_PRECEDING));
            }
            if first_node.is_null() {
                break;
            }
        }
    }
    Ok(PhpValue::Int(POSITION_FOLLOWING))
}

// ---- C14N() and C14NFile() ----

/// php-src's `dom_canonicalize_node_parent_lookup_cb()`.
unsafe extern "C" fn check_node_in_subtree(
    root_data: *mut c_void,
    node_pointer: *mut xmlNode,
    parent_node: *mut xmlNode,
) -> c_int {
    let root_node = root_data.cast::<xmlNode>();
    if node_pointer == root_node {
        return 1;
    }
    let mut current_node = parent_node;
    while !current_node.is_null() {
        if current_node == root_node {
            return 1;
        }
        // SAFETY: walking up the parents of a live node.
        current_node = unsafe { (*current_node).parent };
    }
    0
}

unsafe extern "C" fn append_canonical_bytes(
    output_buffer: *mut c_void,
    written_bytes: *const std::ffi::c_char,
    written_length: c_int,
) -> c_int {
    // SAFETY: the context is the `Vec<u8>` passed below, and libxml2
    // hands over `written_length` readable bytes.
    unsafe {
        let output_buffer = &mut *output_buffer.cast::<Vec<u8>>();
        output_buffer.extend_from_slice(std::slice::from_raw_parts(
            written_bytes.cast::<u8>(),
            written_length.max(0) as usize,
        ));
    }
    written_length
}

/// php-src's `zend_zval_value_name()`.
fn describe_value_name(php_value: &PhpValue) -> String {
    match php_value {
        PhpValue::Bool(true) => "true".to_string(),
        PhpValue::Bool(false) => "false".to_string(),
        other_value => crate::tree_edit::describe_type_name(other_value),
    }
}

/// php-src's `dom_canonicalization()`.
fn canonicalize_node(native_context: &mut dyn NativeContext, is_file_mode: bool) -> NativeResult {
    let first_index = is_file_mode as usize;
    let file_name = is_file_mode.then(|| native_context.read_string_argument(0));
    if let Some(file_name) = &file_name
        && file_name.get_byte_slice().contains(&0)
    {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "uri",
            "must not contain any null bytes",
        ));
    }
    let is_exclusive = native_context.is_argument_passed(first_index)
        && native_context.read_bool_argument(first_index);
    let with_comments = native_context.is_argument_passed(first_index + 1)
        && native_context.read_bool_argument(first_index + 1);
    let read_array =
        |native_context: &mut dyn NativeContext, parameter_index: usize| match native_context
            .read_argument(parameter_index)
            .resolve_reference()
        {
            PhpValue::Array(argument_array) => Some(argument_array),
            _ => None,
        };
    let xpath_array = read_array(native_context, first_index + 2);
    let prefix_array = read_array(native_context, first_index + 3);
    let (_, node_pointer) = read_this_node(native_context)?;
    // SAFETY: a live node.
    let (document_pointer, node_type) = unsafe { ((*node_pointer).doc, (*node_pointer).type_) };
    if document_pointer.is_null() {
        return Err(NativeError::create_throw(
            "Error",
            "Node must be associated with a document",
        ));
    }
    let mut query_text: Option<Vec<u8>> = None;
    let mut namespace_items: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    let is_simple_lookup = xpath_array.is_none()
        && node_type != libxml2_sys::XML_DOCUMENT_NODE
        && node_type != libxml2_sys::XML_HTML_DOCUMENT_NODE;
    if let Some(xpath_array) = &xpath_array {
        let query_value = xpath_array
            .get_value(&nphp_ext_api::ArrayKey::String(PhpString::from("query")))
            .map(PhpValue::resolve_reference);
        match query_value {
            None => {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    3 + first_index,
                    "xpath",
                    "must have a \"query\" key",
                ));
            }
            Some(PhpValue::String(query_string)) => {
                query_text = Some(query_string.get_byte_slice().to_vec());
            }
            Some(other_value) => {
                return Err(native_context.create_argument_error(
                    "TypeError",
                    3 + first_index,
                    "xpath",
                    &format!(
                        "\"query\" option must be a string, {} given",
                        describe_value_name(&other_value)
                    ),
                ));
            }
        }
        if let Some(PhpValue::Array(namespace_array)) = xpath_array
            .get_value(&nphp_ext_api::ArrayKey::String(PhpString::from(
                "namespaces",
            )))
            .map(PhpValue::resolve_reference)
        {
            for (namespace_key, namespace_value) in namespace_array.iterate_entry_items() {
                if let (nphp_ext_api::ArrayKey::String(prefix_text), PhpValue::String(uri_text)) =
                    (namespace_key, namespace_value.resolve_reference())
                {
                    namespace_items.push((
                        prefix_text.get_byte_slice().to_vec(),
                        uri_text.get_byte_slice().to_vec(),
                    ));
                }
            }
        }
    }
    let mut prefix_items: Vec<std::ffi::CString> = Vec::new();
    if let Some(prefix_array) = &prefix_array {
        if is_exclusive {
            for (_, prefix_value) in prefix_array.iterate_entry_items() {
                if let PhpValue::String(prefix_text) = prefix_value.resolve_reference() {
                    prefix_items.push(make_c_text(prefix_text.get_byte_slice()));
                }
            }
        } else {
            native_context
                .report_notice("Inclusive namespace prefixes only allowed in exclusive mode.");
        }
    }
    let file_c = file_name
        .as_ref()
        .map(|file_name| make_c_text(file_name.get_byte_slice()));
    let mut output_bytes: Vec<u8> = Vec::new();
    let canonical_result = run_libxml(native_context, || {
        // SAFETY: plain libxml2 calls on a live document; everything made
        // here is freed here.
        unsafe {
            let mut xpath_context = std::ptr::null_mut();
            let mut xpath_object = std::ptr::null_mut();
            let mut node_set = std::ptr::null_mut();
            if let Some(query_text) = &query_text {
                xpath_context = libxml2_sys::xmlXPathNewContext(document_pointer);
                libxml2_sys::nphp_xpath_set_node(xpath_context, node_pointer);
                for (prefix_bytes, uri_bytes) in &namespace_items {
                    let prefix_c = make_c_text(prefix_bytes);
                    let uri_c = make_c_text(uri_bytes);
                    libxml2_sys::xmlXPathRegisterNs(
                        xpath_context,
                        prefix_c.as_ptr().cast(),
                        uri_c.as_ptr().cast(),
                    );
                }
                let query_c = make_c_text(query_text);
                xpath_object =
                    libxml2_sys::xmlXPathEvalExpression(query_c.as_ptr().cast(), xpath_context);
                libxml2_sys::nphp_xpath_set_node(xpath_context, std::ptr::null_mut());
                if !xpath_object.is_null()
                    && libxml2_sys::nphp_xpath_object_type(xpath_object)
                        == libxml2_sys::XPATH_NODESET
                {
                    node_set = libxml2_sys::nphp_xpath_object_nodeset(xpath_object);
                } else {
                    if !xpath_object.is_null() {
                        libxml2_sys::xmlXPathFreeObject(xpath_object);
                    }
                    libxml2_sys::xmlXPathFreeContext(xpath_context);
                    return Err(());
                }
            }
            let mut prefix_pointers: Vec<*mut u8> = prefix_items
                .iter()
                .map(|prefix_c| prefix_c.as_ptr() as *mut u8)
                .collect();
            prefix_pointers.push(std::ptr::null_mut());
            let prefix_list = if prefix_array.is_some() && is_exclusive {
                prefix_pointers.as_mut_ptr()
            } else {
                std::ptr::null_mut()
            };
            let output_buffer = match &file_c {
                Some(file_c) => libxml2_sys::xmlOutputBufferCreateFilename(
                    file_c.as_ptr(),
                    std::ptr::null_mut(),
                    0,
                ),
                None => libxml2_sys::xmlOutputBufferCreateIO(
                    Some(append_canonical_bytes),
                    None,
                    (&mut output_bytes as *mut Vec<u8>).cast(),
                    std::ptr::null_mut(),
                ),
            };
            let mut canonical_status = -1;
            if !output_buffer.is_null() {
                canonical_status = if is_simple_lookup {
                    libxml2_sys::xmlC14NExecute(
                        document_pointer,
                        Some(check_node_in_subtree),
                        node_pointer.cast(),
                        is_exclusive as c_int,
                        prefix_list,
                        with_comments as c_int,
                        output_buffer,
                    )
                } else {
                    libxml2_sys::xmlC14NDocSaveTo(
                        document_pointer,
                        node_set,
                        is_exclusive as c_int,
                        prefix_list,
                        with_comments as c_int,
                        output_buffer,
                    )
                };
            }
            if !xpath_object.is_null() {
                libxml2_sys::xmlXPathFreeObject(xpath_object);
            }
            if !xpath_context.is_null() {
                libxml2_sys::xmlXPathFreeContext(xpath_context);
            }
            let written_count = if output_buffer.is_null() {
                -1
            } else {
                libxml2_sys::xmlOutputBufferClose(output_buffer)
            };
            Ok((output_buffer.is_null(), canonical_status, written_count))
        }
    });
    let call_result = match canonical_result {
        Err(()) => Err(NativeError::create_throw(
            "Error",
            "XPath query did not return a nodeset",
        )),
        Ok((is_buffer_missing, canonical_status, written_count)) => {
            if is_buffer_missing || canonical_status < 0 {
                Ok(PhpValue::Bool(false))
            } else if is_file_mode {
                Ok(PhpValue::Int(written_count as i64))
            } else {
                Ok(PhpValue::String(PhpString::from(output_bytes)))
            }
        }
    };
    finish_libxml_call(native_context, call_result)
}

pub(crate) fn run_node_c14n(native_context: &mut dyn NativeContext) -> NativeResult {
    canonicalize_node(native_context, false)
}

pub(crate) fn run_node_c14n_file(native_context: &mut dyn NativeContext) -> NativeResult {
    canonicalize_node(native_context, true)
}

// ---- constructors ----

/// Points `$this` at a node a constructor made, releasing the node of an
/// earlier constructor call (php-src's `php_libxml_node_decrement_resource()`
/// then `php_libxml_increment_node_ptr()`).
fn attach_constructed_node(
    native_context: &mut dyn NativeContext,
    node_pointer: *mut xmlNode,
) -> NativeResult {
    if node_pointer.is_null() {
        raise_dom_error(native_context, INVALID_STATE_ERR, true)?;
        return Ok(PhpValue::Null);
    }
    let this_object = read_this_object(native_context)?;
    let dom_payload = this_object.read_payload();
    dom_payload.release_node();
    *dom_payload.document_holder.borrow_mut() = None;
    this_object.attach_node(node_pointer, None);
    Ok(PhpValue::Null)
}

/// php-src's `xmlValidateName()` check of the constructors.
fn check_constructor_name(
    native_context: &mut dyn NativeContext,
    name_bytes: &[u8],
) -> Result<bool, NativeError> {
    let name_c = make_c_text(name_bytes);
    // SAFETY: plain libxml2 call.
    if unsafe { libxml2_sys::xmlValidateName(name_c.as_ptr().cast(), 0) } != 0 {
        raise_dom_error(native_context, INVALID_CHARACTER_ERR, true)?;
        return Ok(false);
    }
    Ok(true)
}

/// An optional string argument as php-src's `|s` reads it: NULL when it
/// wasn't passed.
fn read_passed_text(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Option<std::ffi::CString> {
    native_context.is_argument_passed(parameter_index).then(|| {
        make_c_text(
            native_context
                .read_string_argument(parameter_index)
                .get_byte_slice(),
        )
    })
}

fn read_text_pointer(text_c: &Option<std::ffi::CString>) -> *const u8 {
    text_c
        .as_ref()
        .map_or(std::ptr::null(), |text_c| text_c.as_ptr().cast())
}

pub(crate) fn run_attr_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let attribute_name = native_context.read_string_argument(0);
    let value_c = read_passed_text(native_context, 1);
    if !check_constructor_name(native_context, attribute_name.get_byte_slice())? {
        return Ok(PhpValue::Null);
    }
    let name_c = make_c_text(attribute_name.get_byte_slice());
    // SAFETY: plain libxml2 call.
    let attribute_pointer = unsafe {
        libxml2_sys::xmlNewProp(
            std::ptr::null_mut(),
            name_c.as_ptr().cast(),
            read_text_pointer(&value_c),
        )
    };
    attach_constructed_node(native_context, attribute_pointer.cast())
}

pub(crate) fn run_text_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let value_c = read_passed_text(native_context, 0);
    // SAFETY: plain libxml2 call.
    let node_pointer = unsafe { libxml2_sys::xmlNewText(read_text_pointer(&value_c)) };
    attach_constructed_node(native_context, node_pointer)
}

pub(crate) fn run_comment_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let value_c = read_passed_text(native_context, 0);
    // SAFETY: plain libxml2 call.
    let node_pointer = unsafe { libxml2_sys::xmlNewComment(read_text_pointer(&value_c)) };
    attach_constructed_node(native_context, node_pointer)
}

pub(crate) fn run_cdata_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let cdata_value = native_context.read_string_argument(0);
    let cdata_bytes = cdata_value.get_byte_slice();
    // SAFETY: plain libxml2 call.
    let node_pointer = unsafe {
        libxml2_sys::xmlNewCDataBlock(
            std::ptr::null_mut(),
            crate::dom_object::read_byte_pointer(cdata_bytes),
            cdata_bytes.len() as c_int,
        )
    };
    attach_constructed_node(native_context, node_pointer)
}

pub(crate) fn run_entity_reference_construct(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let reference_name = native_context.read_string_argument(0);
    if !check_constructor_name(native_context, reference_name.get_byte_slice())? {
        return Ok(PhpValue::Null);
    }
    let name_c = make_c_text(reference_name.get_byte_slice());
    // SAFETY: plain libxml2 call.
    let node_pointer =
        unsafe { libxml2_sys::xmlNewReference(std::ptr::null(), name_c.as_ptr().cast()) };
    attach_constructed_node(native_context, node_pointer)
}

pub(crate) fn run_processing_instruction_construct(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let target_name = native_context.read_string_argument(0);
    let value_c = read_passed_text(native_context, 1);
    if !check_constructor_name(native_context, target_name.get_byte_slice())? {
        return Ok(PhpValue::Null);
    }
    let name_c = make_c_text(target_name.get_byte_slice());
    // SAFETY: plain libxml2 call.
    let node_pointer =
        unsafe { libxml2_sys::xmlNewPI(name_c.as_ptr().cast(), read_text_pointer(&value_c)) };
    attach_constructed_node(native_context, node_pointer)
}

pub(crate) fn run_fragment_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    // SAFETY: plain libxml2 call.
    let node_pointer = unsafe { libxml2_sys::xmlNewDocFragment(std::ptr::null_mut()) };
    attach_constructed_node(native_context, node_pointer)
}

pub(crate) fn run_fragment_append_xml(native_context: &mut dyn NativeContext) -> NativeResult {
    let xml_data = native_context.read_string_argument(0);
    let (this_object, node_pointer) = read_this_node(native_context)?;
    if is_read_only(node_pointer) {
        raise_dom_error(
            native_context,
            NO_MODIFICATION_ALLOWED_ERR,
            this_object.is_strict_error(),
        )?;
        return Ok(PhpValue::Bool(false));
    }
    let data_c = make_c_text(xml_data.get_byte_slice());
    let is_parsed = run_libxml(native_context, || {
        // SAFETY: plain libxml2 calls on a live fragment; the parser
        // settings are restored.
        unsafe {
            let mut saved_settings = [0 as c_int; 6];
            libxml2_sys::nphp_sanitize_parser_globals(saved_settings.as_mut_ptr());
            let mut parsed_list: *mut xmlNode = std::ptr::null_mut();
            let parse_status = libxml2_sys::xmlParseBalancedChunkMemory(
                (*node_pointer).doc,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
                data_c.as_ptr().cast(),
                &mut parsed_list,
            );
            libxml2_sys::nphp_restore_parser_globals(saved_settings.as_ptr());
            if parse_status != 0 {
                if !parsed_list.is_null() {
                    libxml2_sys::xmlFreeNodeList(parsed_list);
                }
                return false;
            }
            libxml2_sys::xmlAddChildList(node_pointer, parsed_list);
            true
        }
    });
    finish_libxml_call(native_context, Ok(PhpValue::Bool(is_parsed)))
}

// ---- DOMAttr, DOMText ----

pub(crate) fn run_attr_is_id(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, node_pointer) = read_this_node(native_context)?;
    // SAFETY: a live attribute.
    Ok(PhpValue::Bool(
        unsafe { (*node_pointer.cast::<xmlAttr>()).atype } == libxml2_sys::XML_ATTRIBUTE_ID,
    ))
}

pub(crate) fn run_text_is_whitespace_in_element_content(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let (_, node_pointer) = read_this_node(native_context)?;
    // SAFETY: a live node.
    Ok(PhpValue::Bool(
        unsafe { libxml2_sys::xmlIsBlankNode(node_pointer) } != 0,
    ))
}

/// The byte offsets where each UTF-8 character starts, and the end.
fn find_char_offsets(text_bytes: &[u8]) -> Vec<usize> {
    let mut offset_items: Vec<usize> = text_bytes
        .iter()
        .enumerate()
        .filter(|(_, text_byte)| (**text_byte & 0xC0) != 0x80)
        .map(|(byte_index, _)| byte_index)
        .collect();
    offset_items.push(text_bytes.len());
    offset_items
}

/// libxml2's `xmlUTF8Strsub()`: `char_count` characters from
/// `start_char`; `None` when the start is past the end.
fn slice_utf8_chars(text_bytes: &[u8], start_char: usize, char_count: usize) -> Option<Vec<u8>> {
    let offset_items = find_char_offsets(text_bytes);
    let total_count = offset_items.len() - 1;
    if start_char > total_count {
        return None;
    }
    let end_char = start_char.saturating_add(char_count).min(total_count);
    Some(text_bytes[offset_items[start_char]..offset_items[end_char]].to_vec())
}

pub(crate) fn run_text_split_text(native_context: &mut dyn NativeContext) -> NativeResult {
    let split_offset = native_context.read_int_argument(0);
    let (this_object, node_pointer) = read_this_node(native_context)?;
    if split_offset < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "offset",
            "must be greater than or equal to 0",
        ));
    }
    // SAFETY: a live node.
    let current_bytes = read_text(unsafe { (*node_pointer).content }).to_vec();
    let text_length = count_utf8_chars(&current_bytes);
    if split_offset > i32::MAX as i64 || split_offset > text_length {
        if this_object.read_payload().is_modern {
            raise_dom_error(native_context, INDEX_SIZE_ERR, true)?;
        }
        return Ok(PhpValue::Bool(false));
    }
    let split_offset = split_offset as usize;
    let first_part = slice_utf8_chars(&current_bytes, 0, split_offset).unwrap_or_default();
    let second_part =
        slice_utf8_chars(&current_bytes, split_offset, usize::MAX).unwrap_or_default();
    let first_c = make_c_text(&first_part);
    let second_c = make_c_text(&second_part);
    // SAFETY: plain libxml2 calls on a live node.
    let new_node = unsafe {
        libxml2_sys::xmlNodeSetContent(node_pointer, first_c.as_ptr().cast());
        let new_node = libxml2_sys::xmlNewDocText((*node_pointer).doc, second_c.as_ptr().cast());
        if new_node.is_null() {
            raise_dom_error(native_context, INVALID_STATE_ERR, true)?;
            return Ok(PhpValue::Null);
        }
        if !(*node_pointer).parent.is_null() {
            (*new_node).type_ = libxml2_sys::XML_ELEMENT_NODE;
            libxml2_sys::xmlAddNextSibling(node_pointer, new_node);
            (*new_node).type_ = libxml2_sys::XML_TEXT_NODE;
        }
        new_node
    };
    create_node_value(native_context, new_node, Some(&this_object))
}

// ---- DOMCharacterData ----

/// php-src's `dom_convert_number_unsigned()`: a negative number is an
/// "Index Size Error", or wraps around in the modern DOM.
fn check_unsigned(
    native_context: &mut dyn NativeContext,
    this_object: &DomObject,
    input_number: i64,
) -> Result<Option<u32>, NativeError> {
    if input_number < 0 {
        if this_object.read_payload().is_modern {
            return Ok(Some(input_number as u32));
        }
        raise_dom_error(
            native_context,
            INDEX_SIZE_ERR,
            this_object.is_strict_error(),
        )?;
        return Ok(None);
    }
    Ok(Some(input_number as u32))
}

/// php-src's `ZEND_LONG_INT_OVFL()` (above `INT_MAX` only).
fn is_int_overflow(input_number: i64) -> bool {
    input_number > i32::MAX as i64
}

/// Sets a node's content (NULL for `None`, as php-src passes libxml2's
/// NULL strings through).
fn set_node_content(node_pointer: *mut xmlNode, content_bytes: Option<&[u8]>) {
    let content_c = content_bytes.map(make_c_text);
    // SAFETY: plain libxml2 call on a live node.
    unsafe {
        libxml2_sys::xmlNodeSetContent(node_pointer, read_text_pointer(&content_c));
    }
}

pub(crate) fn run_character_data_append_data(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let appended_data = native_context.read_string_argument(0);
    let (_, node_pointer) = read_this_node(native_context)?;
    let data_bytes = appended_data.get_byte_slice();
    // SAFETY: plain libxml2 call on a live node.
    unsafe {
        libxml2_sys::xmlTextConcat(
            node_pointer,
            crate::dom_object::read_byte_pointer(data_bytes),
            data_bytes.len() as c_int,
        );
    }
    Ok(PhpValue::Bool(true))
}

pub(crate) fn run_character_data_substring_data(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let offset_input = native_context.read_int_argument(0);
    let count_input = native_context.read_int_argument(1);
    let (this_object, node_pointer) = read_this_node(native_context)?;
    // SAFETY: a live node.
    let current_bytes = read_text(unsafe { (*node_pointer).content }).to_vec();
    let text_length = count_utf8_chars(&current_bytes) as u32;
    if is_int_overflow(offset_input) || is_int_overflow(count_input) {
        raise_dom_error(
            native_context,
            INDEX_SIZE_ERR,
            this_object.is_strict_error(),
        )?;
        return Ok(PhpValue::Bool(false));
    }
    let Some(offset_value) = check_unsigned(native_context, &this_object, offset_input)? else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(mut count_value) = check_unsigned(native_context, &this_object, count_input)? else {
        return Ok(PhpValue::Bool(false));
    };
    if offset_value > text_length {
        raise_dom_error(
            native_context,
            INDEX_SIZE_ERR,
            this_object.is_strict_error(),
        )?;
        return Ok(PhpValue::Bool(false));
    }
    if count_value > text_length - offset_value {
        count_value = text_length - offset_value;
    }
    let substring_bytes =
        slice_utf8_chars(&current_bytes, offset_value as usize, count_value as usize)
            .unwrap_or_default();
    Ok(PhpValue::String(PhpString::from(substring_bytes)))
}

pub(crate) fn run_character_data_insert_data(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let offset_input = native_context.read_int_argument(0);
    let inserted_data = native_context.read_string_argument(1);
    let (this_object, node_pointer) = read_this_node(native_context)?;
    // SAFETY: a live node.
    let current_bytes = read_text(unsafe { (*node_pointer).content }).to_vec();
    let text_length = count_utf8_chars(&current_bytes) as u32;
    if is_int_overflow(offset_input) {
        raise_dom_error(
            native_context,
            INDEX_SIZE_ERR,
            this_object.is_strict_error(),
        )?;
        return Ok(PhpValue::Bool(false));
    }
    let Some(offset_value) = check_unsigned(native_context, &this_object, offset_input)? else {
        return Ok(PhpValue::Bool(false));
    };
    if offset_value > text_length {
        raise_dom_error(
            native_context,
            INDEX_SIZE_ERR,
            this_object.is_strict_error(),
        )?;
        return Ok(PhpValue::Bool(false));
    }
    let first_part = slice_utf8_chars(&current_bytes, 0, offset_value as usize);
    let second_part = slice_utf8_chars(
        &current_bytes,
        offset_value as usize,
        (text_length - offset_value) as usize,
    );
    set_node_content(node_pointer, first_part.as_deref());
    let inserted_c = make_c_text(inserted_data.get_byte_slice());
    let second_c = second_part.as_deref().map(make_c_text);
    // SAFETY: plain libxml2 calls on a live node.
    unsafe {
        libxml2_sys::xmlNodeAddContent(node_pointer, inserted_c.as_ptr().cast());
        libxml2_sys::xmlNodeAddContent(node_pointer, read_text_pointer(&second_c));
    }
    Ok(PhpValue::Bool(true))
}

/// The shared part of `deleteData()` and `replaceData()`.
fn change_character_data(
    native_context: &mut dyn NativeContext,
    inserted_bytes: Option<&[u8]>,
) -> NativeResult {
    let offset_input = native_context.read_int_argument(0);
    let count_input = native_context.read_int_argument(1);
    let (this_object, node_pointer) = read_this_node(native_context)?;
    // SAFETY: a live node.
    let current_bytes = read_text(unsafe { (*node_pointer).content }).to_vec();
    let text_length = count_utf8_chars(&current_bytes);
    if offset_input < 0
        || is_int_overflow(offset_input)
        || is_int_overflow(count_input)
        || offset_input > text_length
    {
        raise_dom_error(
            native_context,
            INDEX_SIZE_ERR,
            this_object.is_strict_error(),
        )?;
        return Ok(PhpValue::Bool(false));
    }
    let Some(mut count_value) = check_unsigned(native_context, &this_object, count_input)? else {
        return Ok(PhpValue::Bool(false));
    };
    let offset_value = offset_input as usize;
    let text_length = text_length as usize;
    let mut new_content: Option<Vec<u8>> = if offset_value > 0 {
        slice_utf8_chars(&current_bytes, 0, offset_value)
    } else {
        None
    };
    if count_value as usize > text_length - offset_value {
        count_value = (text_length - offset_value) as u32;
    }
    let second_part = if inserted_bytes.is_none() || offset_value < text_length {
        slice_utf8_chars(
            &current_bytes,
            offset_value + count_value as usize,
            text_length - offset_value,
        )
    } else {
        None
    };
    // libxml2's `xmlStrcat()`: NULL stays NULL only when both are NULL.
    let mut concatenate_bytes = |added_bytes: Option<&[u8]>| {
        if let Some(added_bytes) = added_bytes {
            new_content
                .get_or_insert_with(Vec::new)
                .extend_from_slice(added_bytes);
        }
    };
    concatenate_bytes(inserted_bytes);
    concatenate_bytes(second_part.as_deref());
    set_node_content(node_pointer, new_content.as_deref());
    Ok(PhpValue::Bool(true))
}

pub(crate) fn run_character_data_delete_data(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    change_character_data(native_context, None)
}

pub(crate) fn run_character_data_replace_data(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let replacement_text = native_context.read_string_argument(2);
    change_character_data(native_context, Some(replacement_text.get_byte_slice()))
}

// ---- DOMImplementation ----

pub(crate) fn run_implementation_create_document_type(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let qualified_name = native_context.read_string_argument(0);
    let public_id = native_context
        .read_optional_string_argument(1)
        .unwrap_or_else(PhpString::create_empty);
    let system_id = native_context
        .read_optional_string_argument(2)
        .unwrap_or_else(PhpString::create_empty);
    if qualified_name.get_length() == 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "qualifiedName",
            "must not be empty",
        ));
    }
    let name_bytes = qualified_name.get_byte_slice();
    if name_bytes
        .windows(3)
        .any(|byte_window| byte_window == b"%00")
    {
        native_context.report_warning("URI must not contain percent-encoded NUL bytes");
        return Ok(PhpValue::Bool(false));
    }
    let name_c = make_c_text(name_bytes);
    // SAFETY: plain libxml2 URI calls.
    let local_name = unsafe {
        let parsed_uri = libxml2_sys::xmlParseURI(name_c.as_ptr());
        let local_name = if !parsed_uri.is_null() && !(*parsed_uri).opaque.is_null() {
            let opaque_bytes = nphp_ext_libxml::read_c_bytes((*parsed_uri).opaque).to_vec();
            if opaque_bytes.contains(&b':') {
                libxml2_sys::xmlFreeURI(parsed_uri);
                raise_dom_error(native_context, NAMESPACE_ERR, true)?;
                return Ok(PhpValue::Bool(false));
            }
            opaque_bytes
        } else {
            name_bytes.to_vec()
        };
        if !parsed_uri.is_null() {
            libxml2_sys::xmlFreeURI(parsed_uri);
        }
        local_name
    };
    let local_c = make_c_text(&local_name);
    let public_c = (public_id.get_length() > 0).then(|| make_c_text(public_id.get_byte_slice()));
    let system_c = (system_id.get_length() > 0).then(|| make_c_text(system_id.get_byte_slice()));
    // SAFETY: plain libxml2 call.
    let dtd_pointer = unsafe {
        libxml2_sys::xmlCreateIntSubset(
            std::ptr::null_mut(),
            local_c.as_ptr().cast(),
            read_text_pointer(&public_c),
            read_text_pointer(&system_c),
        )
    };
    if dtd_pointer.is_null() {
        raise_dom_error(native_context, INVALID_STATE_ERR, true)?;
        return Ok(PhpValue::Null);
    }
    create_node_value(native_context, dtd_pointer.cast(), None)
}

/// php-src's `dom_check_qname()`: the local name and prefix, or the
/// error code.
fn check_qualified_name(
    name_bytes: &[u8],
    uri_length: usize,
) -> Result<(Vec<u8>, Option<Vec<u8>>), i64> {
    if name_bytes.is_empty() {
        return Err(NAMESPACE_ERR);
    }
    let name_c = make_c_text(name_bytes);
    // SAFETY: plain libxml2 calls.
    unsafe {
        let mut prefix_pointer: *mut u8 = std::ptr::null_mut();
        let local_pointer =
            libxml2_sys::xmlSplitQName2(name_c.as_ptr().cast(), &mut prefix_pointer);
        let prefix_bytes = take_text(prefix_pointer);
        let local_bytes = match take_text(local_pointer) {
            Some(local_bytes) => local_bytes,
            None => {
                if prefix_bytes.is_none() && uri_length == 0 {
                    return Ok((name_bytes.to_vec(), None));
                }
                name_bytes.to_vec()
            }
        };
        if libxml2_sys::xmlValidateQName(name_c.as_ptr().cast(), 0) != 0 {
            return Err(NAMESPACE_ERR);
        }
        if prefix_bytes.is_some() && uri_length == 0 {
            return Err(NAMESPACE_ERR);
        }
        Ok((local_bytes, prefix_bytes))
    }
}

pub(crate) fn run_implementation_create_document(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let namespace_text = native_context.read_optional_string_argument(0);
    let qualified_name = native_context
        .read_optional_string_argument(1)
        .unwrap_or_else(PhpString::create_empty);
    let doctype_node = read_optional_node_argument(native_context, 2)?;
    if let Some((_, doctype_pointer)) = &doctype_node {
        // SAFETY: a live doctype.
        unsafe {
            if (**doctype_pointer).type_ == libxml2_sys::XML_DOCUMENT_TYPE_NODE {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    3,
                    "doctype",
                    "is an invalid DocumentType object",
                ));
            }
            if !(**doctype_pointer).doc.is_null() {
                raise_dom_error(native_context, WRONG_DOCUMENT_ERR, true)?;
                return Ok(PhpValue::Null);
            }
        }
    }
    let uri_bytes = namespace_text
        .as_ref()
        .map(|namespace_text| namespace_text.get_byte_slice().to_vec())
        .unwrap_or_default();
    let mut local_name: Option<Vec<u8>> = None;
    let mut namespace_pointer: *mut xmlNs = std::ptr::null_mut();
    if qualified_name.get_length() > 0 {
        match check_qualified_name(qualified_name.get_byte_slice(), 1) {
            Ok((local_bytes, prefix_bytes)) => {
                if !uri_bytes.is_empty() {
                    let uri_c = make_c_text(&uri_bytes);
                    let prefix_c = prefix_bytes.as_deref().map(make_c_text);
                    // SAFETY: plain libxml2 call.
                    namespace_pointer = unsafe {
                        libxml2_sys::xmlNewNs(
                            std::ptr::null_mut(),
                            uri_c.as_ptr().cast(),
                            read_text_pointer(&prefix_c),
                        )
                    };
                    if namespace_pointer.is_null() {
                        raise_dom_error(native_context, NAMESPACE_ERR, true)?;
                        return Ok(PhpValue::Null);
                    }
                }
                local_name = Some(local_bytes);
            }
            Err(error_code) => {
                raise_dom_error(native_context, error_code, true)?;
                return Ok(PhpValue::Null);
            }
        }
    }
    // SAFETY: plain libxml2 calls; the new document owns what it gets.
    let document_pointer = unsafe {
        let document_pointer = libxml2_sys::xmlNewDoc(std::ptr::null());
        if document_pointer.is_null() {
            if !namespace_pointer.is_null() {
                libxml2_sys::xmlFreeNs(namespace_pointer);
            }
            raise_dom_error(native_context, INVALID_STATE_ERR, true)?;
            return Ok(PhpValue::Null);
        }
        if let Some((_, doctype_pointer)) = &doctype_node {
            let dtd_pointer = doctype_pointer.cast::<xmlDtd>();
            (*document_pointer).intSubset = dtd_pointer;
            (*dtd_pointer).parent = document_pointer;
            (*dtd_pointer).doc = document_pointer;
            (*document_pointer).children = dtd_pointer.cast();
            (*document_pointer).last = dtd_pointer.cast();
        }
        if let Some(local_name) = &local_name {
            let local_c = make_c_text(local_name);
            let element_node = libxml2_sys::xmlNewDocNode(
                document_pointer,
                namespace_pointer,
                local_c.as_ptr().cast(),
                std::ptr::null(),
            );
            if element_node.is_null() {
                if doctype_node.is_some() {
                    (*document_pointer).intSubset = std::ptr::null_mut();
                    (*document_pointer).children = std::ptr::null_mut();
                    (*document_pointer).last = std::ptr::null_mut();
                }
                libxml2_sys::xmlFreeDoc(document_pointer);
                raise_dom_error(native_context, INVALID_STATE_ERR, true)?;
                return Ok(PhpValue::Null);
            }
            (*element_node).nsDef = namespace_pointer;
            libxml2_sys::xmlDocSetRootElement(document_pointer, element_node);
        }
        document_pointer
    };
    let document_value = create_node_value(native_context, document_pointer.cast(), None)?;
    if let Some((doctype_object, _)) = &doctype_node
        && let PhpValue::Object(document_object) = &document_value
        && let Some(document_dom) = DomObject::find_dom_object(document_object)
    {
        *doctype_object.read_payload().document_holder.borrow_mut() = document_dom.read_holder();
    }
    Ok(document_value)
}
