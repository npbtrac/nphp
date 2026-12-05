//! Changing the tree, ported from php-src's insertion helpers in
//! `node.c` and `php_dom.c` and the ParentNode/ChildNode methods of
//! `parentnode/tree.c` (the legacy DOM's paths: namespaces are reconciled
//! with libxml2's rules).

use std::rc::Rc;

use nphp_ext_api::{NativeContext, NativeContextShortcut, NativeError, PhpValue};
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlAttr, xmlDoc, xmlNode, xmlNs};

use crate::dom_object::{
    DocumentHolder, DomObject, HIERARCHY_REQUEST_ERR, INVALID_STATE_ERR,
    NO_MODIFICATION_ALLOWED_ERR, NOT_FOUND_ERR, WRONG_DOCUMENT_ERR, find_node_object, make_c_text,
    raise_dom_error,
};

/// Whether a PHP object (DOM's, or SimpleXML's) holds the node
/// (php-src's `node->_private != NULL`).
pub(crate) fn has_node_object(node_pointer: *const xmlNode) -> bool {
    // SAFETY: the caller passes a live node.
    unsafe { nphp_ext_libxml::is_node_held(node_pointer) }
}

/// php-src's `dom_node_is_read_only()`.
pub(crate) fn is_read_only(node_pointer: *const xmlNode) -> bool {
    // SAFETY: the caller passes a live node.
    unsafe {
        match (*node_pointer).type_ {
            libxml2_sys::XML_ENTITY_REF_NODE
            | libxml2_sys::XML_ENTITY_NODE
            | libxml2_sys::XML_DOCUMENT_TYPE_NODE
            | libxml2_sys::XML_NOTATION_NODE
            | libxml2_sys::XML_DTD_NODE
            | libxml2_sys::XML_ELEMENT_DECL
            | libxml2_sys::XML_ATTRIBUTE_DECL
            | libxml2_sys::XML_ENTITY_DECL
            | libxml2_sys::XML_NAMESPACE_DECL => true,
            _ => (*node_pointer).doc.is_null(),
        }
    }
}

/// php-src's `dom_hierarchy()`: false when `child` is `parent` or one of
/// its ancestors, or a document.
pub(crate) fn is_hierarchy_valid(parent_node: *mut xmlNode, child_node: *mut xmlNode) -> bool {
    if parent_node.is_null() || child_node.is_null() {
        return true;
    }
    // SAFETY: walking up the parents of live nodes.
    unsafe {
        if (*child_node).doc != (*parent_node).doc {
            return true;
        }
        if (*child_node).type_ == libxml2_sys::XML_DOCUMENT_NODE {
            return false;
        }
        let mut current_node = parent_node;
        while !current_node.is_null() {
            if current_node == child_node {
                return false;
            }
            current_node = (*current_node).parent;
        }
    }
    true
}

/// php-src's `node_list_unlink()`: unlinks the nodes PHP objects hold
/// from a list that is about to be freed.
pub(crate) fn unlink_held_nodes(first_node: *mut xmlNode) {
    let mut pending_items = vec![first_node];
    while let Some(mut current_node) = pending_items.pop() {
        while !current_node.is_null() {
            // SAFETY: a live node of the list.
            unsafe {
                let next_node = (*current_node).next;
                if has_node_object(current_node) {
                    libxml2_sys::xmlUnlinkNode(current_node);
                } else if (*current_node).type_ != libxml2_sys::XML_ENTITY_REF_NODE {
                    pending_items.push((*current_node).children);
                    match (*current_node).type_ {
                        libxml2_sys::XML_ATTRIBUTE_DECL
                        | libxml2_sys::XML_DTD_NODE
                        | libxml2_sys::XML_DOCUMENT_TYPE_NODE
                        | libxml2_sys::XML_ENTITY_DECL
                        | libxml2_sys::XML_ATTRIBUTE_NODE
                        | libxml2_sys::XML_TEXT_NODE => {}
                        _ => pending_items.push((*current_node).properties.cast()),
                    }
                }
                current_node = next_node;
            }
        }
    }
}

/// php-src's `dom_remove_all_children()`.
pub(crate) fn remove_all_children(node_pointer: *mut xmlNode) {
    // SAFETY: the caller passes a live node.
    unsafe {
        if !(*node_pointer).children.is_null() {
            unlink_held_nodes((*node_pointer).children);
            nphp_ext_libxml::free_node_list((*node_pointer).children);
            (*node_pointer).children = std::ptr::null_mut();
            (*node_pointer).last = std::ptr::null_mut();
        }
    }
}

/// php-src's `dom_set_attribute_value()`.
pub(crate) fn set_attribute_value(
    element_node: *mut xmlNode,
    namespace_pointer: *mut xmlNs,
    attribute_name: &[u8],
    value_bytes: &[u8],
) -> *mut xmlAttr {
    let name_c = make_c_text(attribute_name);
    let value_c = make_c_text(value_bytes);
    // SAFETY: plain libxml2 calls on a live element.
    unsafe {
        let namespace_href = if namespace_pointer.is_null() {
            std::ptr::null()
        } else {
            (*namespace_pointer).href
        };
        let existing_attribute =
            libxml2_sys::xmlHasNsProp(element_node, name_c.as_ptr().cast(), namespace_href);
        if !existing_attribute.is_null()
            && (*existing_attribute).type_ != libxml2_sys::XML_ATTRIBUTE_DECL
        {
            unlink_held_nodes((*existing_attribute).children);
        }
        libxml2_sys::xmlSetNsProp(
            element_node,
            namespace_pointer,
            name_c.as_ptr().cast(),
            value_c.as_ptr().cast(),
        )
    }
}

/// php-src's `dom_reconcile_ns_internal()`.
fn reconcile_namespace_declarations(
    document_pointer: *mut xmlDoc,
    node_pointer: *mut xmlNode,
    search_parent: *mut xmlNode,
) {
    // SAFETY: a live element and its namespace declarations.
    unsafe {
        let mut previous_namespace: *mut xmlNs = std::ptr::null_mut();
        let mut current_namespace = (*node_pointer).nsDef;
        while !current_namespace.is_null() {
            let next_namespace = (*current_namespace).next;
            let mut kept_namespace = current_namespace;
            if !(*current_namespace).href.is_null() {
                let found_namespace = libxml2_sys::xmlSearchNsByHref(
                    document_pointer,
                    search_parent,
                    (*current_namespace).href,
                );
                if !found_namespace.is_null()
                    && ((*current_namespace).prefix.is_null()
                        || libxml2_sys::xmlStrEqual(
                            (*found_namespace).prefix,
                            (*current_namespace).prefix,
                        ) != 0)
                {
                    (*current_namespace).next = std::ptr::null_mut();
                    if previous_namespace.is_null() {
                        (*node_pointer).nsDef = next_namespace;
                    } else {
                        (*previous_namespace).next = next_namespace;
                    }
                    nphp_ext_libxml::set_old_namespace(document_pointer, current_namespace);
                    kept_namespace = previous_namespace;
                }
            }
            previous_namespace = kept_namespace;
            current_namespace = next_namespace;
        }
    }
}

/// php-src's `dom_reconcile_ns()`.
pub(crate) fn reconcile_namespaces(document_pointer: *mut xmlDoc, node_pointer: *mut xmlNode) {
    // SAFETY: a live node.
    unsafe {
        if (*node_pointer).type_ == libxml2_sys::XML_ELEMENT_NODE {
            reconcile_namespace_declarations(
                document_pointer,
                node_pointer,
                (*node_pointer).parent,
            );
            libxml2_sys::xmlReconciliateNs(document_pointer, node_pointer);
        }
    }
}

/// php-src's `dom_reconcile_ns_list()`: from `first_node` to `last_node`
/// (siblings), and their subtrees.
pub(crate) fn reconcile_namespace_list(
    document_pointer: *mut xmlDoc,
    first_node: *mut xmlNode,
    last_node: *mut xmlNode,
) {
    // SAFETY: live siblings and their subtrees.
    unsafe {
        let search_parent = (*first_node).parent;
        let mut pending_items = vec![(first_node, last_node)];
        while let Some((mut current_node, list_end)) = pending_items.pop() {
            loop {
                if (*current_node).type_ == libxml2_sys::XML_ELEMENT_NODE {
                    reconcile_namespace_declarations(document_pointer, current_node, search_parent);
                    if !(*current_node).children.is_null() {
                        pending_items.push(((*current_node).children, (*current_node).last));
                    }
                }
                if current_node == list_end || (*current_node).next.is_null() {
                    break;
                }
                current_node = (*current_node).next;
            }
        }
        let mut current_node = first_node;
        loop {
            libxml2_sys::xmlReconciliateNs(document_pointer, current_node);
            if current_node == last_node || (*current_node).next.is_null() {
                break;
            }
            current_node = (*current_node).next;
        }
    }
}

/// php-src's `php_dom_reconcile_attribute_namespace_after_insertion()`.
pub(crate) fn reconcile_attribute_namespace(attribute_pointer: *mut xmlAttr) {
    // SAFETY: a live attribute of a live element.
    unsafe {
        if (*attribute_pointer).ns.is_null() {
            return;
        }
        let element_node = (*attribute_pointer).parent;
        let attribute_namespace = (*attribute_pointer).ns;
        let matching_namespace = libxml2_sys::xmlSearchNs(
            (*element_node).doc,
            element_node,
            (*attribute_namespace).prefix,
        );
        if !matching_namespace.is_null()
            && libxml2_sys::xmlStrEqual((*matching_namespace).href, (*attribute_namespace).href)
                != 0
        {
            (*attribute_pointer).ns = matching_namespace;
        } else if !(*attribute_namespace).prefix.is_null() {
            libxml2_sys::xmlReconciliateNs((*element_node).doc, element_node);
        }
    }
}

/// php-src's `dom_set_document_ref_pointers()`: wrappers in a subtree
/// that have no document yet get `document_holder`.
pub(crate) fn set_document_holders(
    node_pointer: *mut xmlNode,
    document_holder: Option<Rc<DocumentHolder>>,
) {
    let Some(document_holder) = document_holder else {
        return;
    };
    let set_single_holder = |node_pointer: *mut xmlNode| -> bool {
        let Some(node_object) = find_node_object(node_pointer) else {
            return true;
        };
        let dom_payload = node_object.read_payload();
        if dom_payload.document_holder.borrow().is_some() {
            return false;
        }
        *dom_payload.document_holder.borrow_mut() = Some(document_holder.clone());
        true
    };
    let set_node_holders = |node_pointer: *mut xmlNode| -> bool {
        if !set_single_holder(node_pointer) {
            return false;
        }
        // SAFETY: a live node and its attributes.
        unsafe {
            if (*node_pointer).type_ == libxml2_sys::XML_ELEMENT_NODE {
                let mut attribute_node = (*node_pointer).properties;
                while !attribute_node.is_null() {
                    set_single_holder(attribute_node.cast());
                    let mut attribute_child = (*attribute_node).children;
                    while !attribute_child.is_null() {
                        set_single_holder(attribute_child);
                        attribute_child = (*attribute_child).next;
                    }
                    attribute_node = (*attribute_node).next;
                }
            }
        }
        true
    };
    if !set_node_holders(node_pointer) {
        return;
    }
    // SAFETY: a live node.
    let mut current_node = unsafe { (*node_pointer).children };
    while !current_node.is_null() && set_node_holders(current_node) {
        current_node = find_next_in_tree(current_node, node_pointer);
    }
}

/// php-src's `php_dom_next_in_tree_order()`.
pub(crate) fn find_next_in_tree(
    node_pointer: *mut xmlNode,
    base_node: *mut xmlNode,
) -> *mut xmlNode {
    // SAFETY: walking a live tree below `base_node`.
    unsafe {
        if (*node_pointer).type_ == libxml2_sys::XML_ELEMENT_NODE
            && !(*node_pointer).children.is_null()
        {
            return (*node_pointer).children;
        }
        if !(*node_pointer).next.is_null() {
            return (*node_pointer).next;
        }
        let mut current_node = node_pointer;
        loop {
            current_node = (*current_node).parent;
            if current_node == base_node || current_node.is_null() {
                return std::ptr::null_mut();
            }
            if !(*current_node).next.is_null() {
                return (*current_node).next;
            }
        }
    }
}

/// php-src's `dom_insert_fragment()`: moves a fragment's children
/// between `previous_node` and `next_node` under `parent_node`.
pub(crate) fn insert_fragment(
    parent_node: *mut xmlNode,
    previous_node: *mut xmlNode,
    next_node: *mut xmlNode,
    fragment_node: *mut xmlNode,
) -> *mut xmlNode {
    // SAFETY: live nodes; the fragment's children move to the parent.
    unsafe {
        let new_child = (*fragment_node).children;
        if !new_child.is_null() {
            if previous_node.is_null() {
                (*parent_node).children = new_child;
            } else {
                (*previous_node).next = new_child;
            }
            (*new_child).prev = previous_node;
            if next_node.is_null() {
                (*parent_node).last = (*fragment_node).last;
            } else {
                (*(*fragment_node).last).next = next_node;
                (*next_node).prev = (*fragment_node).last;
            }
            let mut current_node = new_child;
            while !current_node.is_null() {
                (*current_node).parent = parent_node;
                if current_node == (*fragment_node).last {
                    break;
                }
                current_node = (*current_node).next;
            }
            (*fragment_node).children = std::ptr::null_mut();
            (*fragment_node).last = std::ptr::null_mut();
        }
        new_child
    }
}

/// php-src's `dom_node_check_legacy_insertion_validity()`: `Ok(false)`
/// after a warning, or with errors not strict.
pub(crate) fn check_legacy_insertion(
    native_context: &mut dyn NativeContext,
    parent_node: *mut xmlNode,
    child_node: *mut xmlNode,
    is_strict: bool,
    should_warn_empty_fragment: bool,
) -> Result<bool, NativeError> {
    // SAFETY: live nodes.
    unsafe {
        if is_read_only(parent_node)
            || (!(*child_node).parent.is_null() && is_read_only((*child_node).parent))
        {
            raise_dom_error(native_context, NO_MODIFICATION_ALLOWED_ERR, is_strict)?;
            return Ok(false);
        }
        if !is_hierarchy_valid(parent_node, child_node) {
            raise_dom_error(native_context, HIERARCHY_REQUEST_ERR, is_strict)?;
            return Ok(false);
        }
        if (*child_node).doc != (*parent_node).doc && !(*child_node).doc.is_null() {
            raise_dom_error(native_context, WRONG_DOCUMENT_ERR, is_strict)?;
            return Ok(false);
        }
        if should_warn_empty_fragment
            && (*child_node).type_ == libxml2_sys::XML_DOCUMENT_FRAG_NODE
            && (*child_node).children.is_null()
        {
            crate::dom_object::report_dom_warning(native_context, "Document Fragment is empty");
            return Ok(false);
        }
        let child_type = (*child_node).type_;
        if (*parent_node).type_ == libxml2_sys::XML_ATTRIBUTE_NODE
            && child_type != libxml2_sys::XML_TEXT_NODE
            && child_type != libxml2_sys::XML_ENTITY_REF_NODE
        {
            raise_dom_error(native_context, HIERARCHY_REQUEST_ERR, is_strict)?;
            return Ok(false);
        }
        if child_type == libxml2_sys::XML_ATTRIBUTE_NODE
            && (*parent_node).type_ != libxml2_sys::XML_ELEMENT_NODE
        {
            raise_dom_error(native_context, HIERARCHY_REQUEST_ERR, is_strict)?;
            return Ok(false);
        }
        if child_type == libxml2_sys::XML_DOCUMENT_NODE
            || child_type == libxml2_sys::XML_HTML_DOCUMENT_NODE
        {
            raise_dom_error(native_context, HIERARCHY_REQUEST_ERR, is_strict)?;
            return Ok(false);
        }
    }
    Ok(true)
}

/// Gives a node made without a document (`new DOMElement`) the parent's
/// document, and its wrappers the parent's holder.
pub(crate) fn adopt_documentless_node(
    child_node: *mut xmlNode,
    parent_node: *mut xmlNode,
    parent_object: &DomObject,
) {
    // SAFETY: live nodes.
    unsafe {
        if (*child_node).doc.is_null() && !(*parent_node).doc.is_null() {
            libxml2_sys::xmlSetTreeDoc(child_node, (*parent_node).doc);
            set_document_holders(child_node, parent_object.read_holder());
        }
    }
}

/// Removes an attribute that an inserted attribute replaces, unless it
/// is the same one (php-src's `xmlHasNsProp()` check before
/// `xmlAddChild()`); true when it is the same.
pub(crate) fn remove_replaced_attribute(
    parent_node: *mut xmlNode,
    child_node: *mut xmlNode,
) -> bool {
    // SAFETY: live nodes.
    unsafe {
        let namespace_href = if (*child_node).ns.is_null() {
            std::ptr::null()
        } else {
            (*(*child_node).ns).href
        };
        let last_attribute =
            libxml2_sys::xmlHasNsProp(parent_node, (*child_node).name, namespace_href);
        if !last_attribute.is_null() && (*last_attribute).type_ != libxml2_sys::XML_ATTRIBUTE_DECL {
            if last_attribute.cast::<xmlNode>() != child_node {
                libxml2_sys::xmlUnlinkNode(last_attribute.cast());
                if !has_node_object(last_attribute.cast()) {
                    nphp_ext_libxml::free_node_resource(last_attribute.cast());
                }
                return false;
            }
            return true;
        }
    }
    false
}

/// Appends a text node to a parent whose last child is text, without
/// libxml2 merging (and freeing) it.
pub(crate) fn append_text_unmerged(parent_node: *mut xmlNode, child_node: *mut xmlNode) {
    // SAFETY: live nodes; the child is unlinked.
    unsafe {
        (*child_node).parent = parent_node;
        if (*parent_node).children.is_null() {
            (*parent_node).children = child_node;
            (*parent_node).last = child_node;
        } else {
            let last_node = (*parent_node).last;
            (*last_node).next = child_node;
            (*child_node).prev = last_node;
            (*parent_node).last = child_node;
        }
    }
}

// ---- ParentNode and ChildNode (parentnode/tree.c) ----

/// An argument of `append()`, `before()`, ...: a node or a text.
pub(crate) enum NodeArgument {
    /// The object stays held while its node is moved.
    ObjectNode(#[allow(dead_code)] DomObject, *mut xmlNode),
    TextNode(Vec<u8>),
}

/// php-src's `dom_sanity_check_node_list_types()` and the nodes of the
/// variadic argument.
pub(crate) fn read_node_arguments(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Result<Vec<NodeArgument>, NativeError> {
    let argument_value = native_context
        .read_argument(parameter_index)
        .resolve_reference();
    let argument_items: Vec<PhpValue> = match argument_value {
        PhpValue::Array(argument_array) => argument_array
            .iterate_entry_items()
            .map(|(_, entry_value)| entry_value.resolve_reference())
            .collect(),
        _ => Vec::new(),
    };
    let node_class = match native_context.get_this_object() {
        Some(this_object)
            if DomObject::find_dom_object(&this_object)
                .is_some_and(|this_dom| this_dom.read_payload().is_modern) =>
        {
            "Dom\\Node"
        }
        _ => "DOMNode",
    };
    let mut node_items = Vec::with_capacity(argument_items.len());
    for (argument_index, argument_item) in argument_items.into_iter().enumerate() {
        match &argument_item {
            PhpValue::Object(object_handle)
                if native_context.is_instance_of(object_handle, node_class) =>
            {
                let dom_object = DomObject::find_dom_object(object_handle).ok_or_else(|| {
                    NativeError::create_throw(
                        "Error",
                        format!("Couldn't fetch {}", object_handle.get_display_class_name()),
                    )
                })?;
                dom_object.register_node_link();
                let node_pointer = dom_object.get_node();
                node_items.push(NodeArgument::ObjectNode(dom_object, node_pointer));
            }
            PhpValue::String(argument_text) => {
                if argument_text.get_length() > i32::MAX as usize {
                    return Err(native_context.create_argument_error(
                        "ValueError",
                        argument_index + 1,
                        "",
                        &format!("must be less than or equal to {} bytes long", i32::MAX),
                    ));
                }
                node_items.push(NodeArgument::TextNode(
                    argument_text.get_byte_slice().to_vec(),
                ));
            }
            other_value => {
                return Err(NativeError::create_type_error(format!(
                    "{}(): Argument #{} must be of type {node_class}|string, {} given",
                    native_context.get_function_name(),
                    argument_index + 1,
                    describe_type_name(other_value)
                )));
            }
        }
    }
    Ok(node_items)
}

/// php-src's `zend_zval_type_name()`.
pub(crate) fn describe_type_name(php_value: &PhpValue) -> String {
    match php_value {
        PhpValue::Null | PhpValue::Uninitialized => "null".to_string(),
        PhpValue::Bool(_) => "bool".to_string(),
        PhpValue::Int(_) => "int".to_string(),
        PhpValue::Float(_) => "float".to_string(),
        PhpValue::String(_) => "string".to_string(),
        PhpValue::Array(_) => "array".to_string(),
        PhpValue::Object(object_handle) => object_handle.get_display_class_name(),
        PhpValue::Resource(_) => "resource".to_string(),
        _ => "mixed".to_string(),
    }
}

fn is_node_in_arguments(node_items: &[NodeArgument], node_pointer: *mut xmlNode) -> bool {
    node_items.iter().any(|node_item| {
        matches!(node_item, NodeArgument::ObjectNode(_, argument_node) if *argument_node == node_pointer)
    })
}

fn find_context_document(context_node: *mut xmlNode) -> *mut xmlDoc {
    // SAFETY: a live node.
    unsafe {
        let node_type = (*context_node).type_;
        if node_type == libxml2_sys::XML_DOCUMENT_NODE
            || node_type == libxml2_sys::XML_HTML_DOCUMENT_NODE
        {
            context_node.cast()
        } else {
            (*context_node).doc
        }
    }
}

/// php-src's `dom_add_child_without_merging()`.
fn add_child_unmerged(parent_node: *mut xmlNode, child_node: *mut xmlNode) {
    // SAFETY: live nodes; the child is unlinked.
    unsafe {
        if (*parent_node).children.is_null() {
            (*parent_node).children = child_node;
        } else {
            let last_node = (*parent_node).last;
            (*last_node).next = child_node;
            (*child_node).prev = last_node;
        }
        (*parent_node).last = child_node;
        (*child_node).parent = parent_node;
    }
}

/// php-src's `php_dom_pre_insert_is_parent_invalid()`.
pub(crate) fn is_parent_invalid(parent_node: *mut xmlNode) -> bool {
    // SAFETY: a live node.
    !matches!(
        unsafe { (*parent_node).type_ },
        libxml2_sys::XML_DOCUMENT_NODE
            | libxml2_sys::XML_HTML_DOCUMENT_NODE
            | libxml2_sys::XML_ELEMENT_NODE
            | libxml2_sys::XML_DOCUMENT_FRAG_NODE
    )
}

/// php-src's `dom_is_pre_insert_valid_without_step_1()` (legacy DOM).
fn check_pre_insert(
    native_context: &mut dyn NativeContext,
    is_strict: bool,
    parent_node: *mut xmlNode,
    node_pointer: *mut xmlNode,
    child_node: *mut xmlNode,
    document_node: *mut xmlDoc,
) -> Result<bool, NativeError> {
    if is_parent_invalid(parent_node) {
        raise_dom_error(native_context, HIERARCHY_REQUEST_ERR, is_strict)?;
        return Ok(false);
    }
    // SAFETY: live nodes.
    unsafe {
        if (*node_pointer).doc != document_node {
            raise_dom_error(native_context, WRONG_DOCUMENT_ERR, is_strict)?;
            return Ok(false);
        }
        if !child_node.is_null() && (*child_node).parent != parent_node {
            raise_dom_error(native_context, NOT_FOUND_ERR, is_strict)?;
            return Ok(false);
        }
        let is_modern = crate::namespace_map::is_modern_node(parent_node);
        let node_type = (*node_pointer).type_;
        if !is_hierarchy_valid(parent_node, node_pointer)
            || node_type == libxml2_sys::XML_ATTRIBUTE_NODE
            || (is_modern
                && (node_type == libxml2_sys::XML_ENTITY_REF_NODE
                    || node_type == libxml2_sys::XML_ENTITY_NODE
                    || node_type == libxml2_sys::XML_NOTATION_NODE
                    || node_type == libxml2_sys::XML_DOCUMENT_NODE
                    || node_type == libxml2_sys::XML_HTML_DOCUMENT_NODE
                    || node_type >= libxml2_sys::XML_ELEMENT_DECL))
        {
            raise_dom_error(native_context, HIERARCHY_REQUEST_ERR, is_strict)?;
            return Ok(false);
        }
        if is_modern {
            check_modern_hierarchy(native_context, parent_node, node_pointer, child_node)?;
        }
    }
    Ok(true)
}

/// A "HierarchyRequestError" `DOMException` with a message.
fn create_hierarchy_error(
    native_context: &mut dyn NativeContext,
    error_message: &str,
) -> NativeError {
    crate::dom_object::create_dom_exception(native_context, HIERARCHY_REQUEST_ERR, error_message)
}

/// php-src's `php_dom_has_child_of_type()`.
pub(crate) fn has_child_of_type(parent_node: *mut xmlNode, node_type: i32) -> bool {
    // SAFETY: walking a live node's children.
    unsafe {
        let mut child_node = (*parent_node).children;
        while !child_node.is_null() {
            if (*child_node).type_ == node_type {
                return true;
            }
            child_node = (*child_node).next;
        }
    }
    false
}

/// php-src's `php_dom_has_sibling_following_node()` and
/// `php_dom_has_sibling_preceding_node()`.
pub(crate) fn has_sibling_of_type(
    node_pointer: *mut xmlNode,
    node_type: i32,
    is_following: bool,
) -> bool {
    // SAFETY: walking a live node's siblings.
    unsafe {
        let mut sibling_node = if is_following {
            (*node_pointer).next
        } else {
            (*node_pointer).prev
        };
        while !sibling_node.is_null() {
            if (*sibling_node).type_ == node_type {
                return true;
            }
            sibling_node = if is_following {
                (*sibling_node).next
            } else {
                (*sibling_node).prev
            };
        }
    }
    false
}

/// php-src's `dom_fragment_common_hierarchy_check_part()`: whether the
/// fragment has an element child.
pub(crate) fn check_fragment_children(
    native_context: &mut dyn NativeContext,
    fragment_node: *mut xmlNode,
) -> Result<bool, NativeError> {
    let mut has_element = false;
    // SAFETY: walking a live fragment's children.
    unsafe {
        let mut child_node = (*fragment_node).children;
        while !child_node.is_null() {
            let child_type = (*child_node).type_;
            if child_type == libxml2_sys::XML_ELEMENT_NODE {
                if has_element {
                    return Err(create_hierarchy_error(
                        native_context,
                        "Cannot have more than one element child in a document",
                    ));
                }
                has_element = true;
            } else if child_type == libxml2_sys::XML_TEXT_NODE
                || child_type == libxml2_sys::XML_CDATA_SECTION_NODE
            {
                return Err(create_hierarchy_error(
                    native_context,
                    "Cannot insert text as a child of a document",
                ));
            }
            child_node = (*child_node).next;
        }
    }
    Ok(has_element)
}

/// The modern steps 5 and 6 of php-src's
/// `dom_is_pre_insert_valid_without_step_1()`.
fn check_modern_hierarchy(
    native_context: &mut dyn NativeContext,
    parent_node: *mut xmlNode,
    node_pointer: *mut xmlNode,
    child_node: *mut xmlNode,
) -> Result<(), NativeError> {
    // SAFETY: live nodes.
    let (parent_type, node_type) = unsafe { ((*parent_node).type_, (*node_pointer).type_) };
    let is_parent_document = parent_type == libxml2_sys::XML_DOCUMENT_NODE
        || parent_type == libxml2_sys::XML_HTML_DOCUMENT_NODE;
    if is_parent_document
        && (node_type == libxml2_sys::XML_TEXT_NODE
            || node_type == libxml2_sys::XML_CDATA_SECTION_NODE)
    {
        return Err(create_hierarchy_error(
            native_context,
            "Cannot insert text as a child of a document",
        ));
    }
    if !is_parent_document && node_type == libxml2_sys::XML_DTD_NODE {
        return Err(create_hierarchy_error(
            native_context,
            "Cannot insert a document type into anything other than a document",
        ));
    }
    if !is_parent_document {
        return Ok(());
    }
    // SAFETY: a live child.
    let is_child_doctype =
        !child_node.is_null() && unsafe { (*child_node).type_ } == libxml2_sys::XML_DTD_NODE;
    let mut has_element = node_type == libxml2_sys::XML_ELEMENT_NODE;
    if node_type == libxml2_sys::XML_DOCUMENT_FRAG_NODE {
        has_element = check_fragment_children(native_context, node_pointer)?;
    }
    if has_element {
        if has_child_of_type(parent_node, libxml2_sys::XML_ELEMENT_NODE) {
            return Err(create_hierarchy_error(
                native_context,
                "Cannot have more than one element child in a document",
            ));
        }
        if !child_node.is_null()
            && (is_child_doctype
                || has_sibling_of_type(child_node, libxml2_sys::XML_DTD_NODE, true))
        {
            return Err(create_hierarchy_error(
                native_context,
                "Document types must be the first child in a document",
            ));
        }
    } else if node_type == libxml2_sys::XML_DTD_NODE {
        if has_child_of_type(parent_node, libxml2_sys::XML_DTD_NODE) {
            return Err(create_hierarchy_error(
                native_context,
                "Cannot have more than one document type",
            ));
        }
        if (!child_node.is_null()
            && has_sibling_of_type(child_node, libxml2_sys::XML_ELEMENT_NODE, false))
            || (child_node.is_null()
                && has_child_of_type(parent_node, libxml2_sys::XML_ELEMENT_NODE))
        {
            return Err(create_hierarchy_error(
                native_context,
                "Document types must be the first child in a document",
            ));
        }
    }
    Ok(())
}

/// php-src's `dom_free_node_after_zval_single_node_creation()` and
/// freeing the temporary fragment.
fn free_temporary_fragment(fragment_node: *mut xmlNode) {
    // SAFETY: a temporary fragment this module made.
    unsafe {
        let mut child_node = (*fragment_node).children;
        while !child_node.is_null() {
            let next_node = (*child_node).next;
            libxml2_sys::xmlUnlinkNode(child_node);
            if !has_node_object(child_node) {
                libxml2_sys::xmlFreeNode(child_node);
            }
            child_node = next_node;
        }
        libxml2_sys::nphp_xml_free(fragment_node.cast());
    }
}

/// php-src's `dom_zvals_to_single_node()`: one node, a new text node, or
/// a temporary fragment holding them all; `Ok(None)` after an error
/// that wasn't thrown.
fn convert_to_single_node(
    native_context: &mut dyn NativeContext,
    is_strict: bool,
    context_node: *mut xmlNode,
    node_items: &[NodeArgument],
) -> Result<Option<*mut xmlNode>, NativeError> {
    let document_node = find_context_document(context_node);
    if node_items.len() == 1 {
        return Ok(Some(match &node_items[0] {
            NodeArgument::ObjectNode(_, node_pointer) => *node_pointer,
            // SAFETY: plain libxml2 call.
            NodeArgument::TextNode(text_bytes) => unsafe {
                libxml2_sys::xmlNewDocTextLen(
                    document_node,
                    crate::dom_object::read_byte_pointer(text_bytes),
                    text_bytes.len() as i32,
                )
            },
        }));
    }
    // SAFETY: plain libxml2 call.
    let fragment_node = unsafe { libxml2_sys::xmlNewDocFragment(document_node) };
    if fragment_node.is_null() {
        return Err(NativeError::create_throw(
            "Error",
            "Unable to allocate temporary nodes",
        ));
    }
    for node_item in node_items {
        match node_item {
            NodeArgument::ObjectNode(_, node_pointer) => {
                let node_pointer = *node_pointer;
                if node_pointer.is_null() {
                    free_temporary_fragment(fragment_node);
                    raise_dom_error(native_context, INVALID_STATE_ERR, true)?;
                    return Ok(None);
                }
                match check_pre_insert(
                    native_context,
                    is_strict,
                    fragment_node,
                    node_pointer,
                    std::ptr::null_mut(),
                    document_node,
                ) {
                    Ok(true) => {}
                    Ok(false) => {
                        free_temporary_fragment(fragment_node);
                        return Ok(None);
                    }
                    Err(native_error) => {
                        free_temporary_fragment(fragment_node);
                        return Err(native_error);
                    }
                }
                // SAFETY: live nodes.
                unsafe {
                    if !(*node_pointer).parent.is_null() {
                        libxml2_sys::xmlUnlinkNode(node_pointer);
                    }
                    if (*node_pointer).type_ == libxml2_sys::XML_DOCUMENT_FRAG_NODE {
                        let mut moved_node = (*node_pointer).children;
                        while !moved_node.is_null() {
                            let next_node = (*moved_node).next;
                            libxml2_sys::xmlUnlinkNode(moved_node);
                            add_child_unmerged(fragment_node, moved_node);
                            moved_node = next_node;
                        }
                    } else {
                        add_child_unmerged(fragment_node, node_pointer);
                    }
                }
            }
            NodeArgument::TextNode(text_bytes) => {
                // SAFETY: plain libxml2 calls.
                unsafe {
                    let text_node = libxml2_sys::xmlNewDocTextLen(
                        document_node,
                        crate::dom_object::read_byte_pointer(text_bytes),
                        text_bytes.len() as i32,
                    );
                    add_child_unmerged(fragment_node, text_node);
                }
            }
        }
    }
    Ok(Some(fragment_node))
}

/// php-src's `php_dom_pre_insert_helper()`.
fn link_before(
    insertion_point: *mut xmlNode,
    parent_node: *mut xmlNode,
    new_child: *mut xmlNode,
    last_node: *mut xmlNode,
) {
    // SAFETY: live nodes being linked in.
    unsafe {
        if insertion_point.is_null() {
            if !(*parent_node).children.is_null() {
                (*new_child).prev = (*parent_node).last;
                (*(*parent_node).last).next = new_child;
            } else {
                (*parent_node).children = new_child;
            }
            (*parent_node).last = last_node;
        } else {
            (*last_node).next = insertion_point;
            if !(*insertion_point).prev.is_null() {
                (*(*insertion_point).prev).next = new_child;
                (*new_child).prev = (*insertion_point).prev;
            }
            (*insertion_point).prev = last_node;
            if (*parent_node).children == insertion_point {
                (*parent_node).children = new_child;
            }
        }
    }
}

/// php-src's `dom_insert_node_list_cleanup()`.
fn clean_up_inserted_node(node_pointer: *mut xmlNode) {
    if has_node_object(node_pointer) {
        return;
    }
    // SAFETY: a temporary node this module made.
    unsafe {
        match (*node_pointer).type_ {
            libxml2_sys::XML_DOCUMENT_FRAG_NODE => free_temporary_fragment(node_pointer),
            libxml2_sys::XML_TEXT_NODE => libxml2_sys::xmlFreeNode(node_pointer),
            _ => {}
        }
    }
}

/// php-src's `dom_insert_node_list_unchecked()` (legacy DOM).
fn insert_node_unchecked(
    node_pointer: *mut xmlNode,
    parent_node: *mut xmlNode,
    mut insertion_point: *mut xmlNode,
) {
    // SAFETY: live nodes, checked by the caller.
    unsafe {
        if (*node_pointer).type_ == libxml2_sys::XML_DOCUMENT_FRAG_NODE {
            let new_child = (*node_pointer).children;
            if !new_child.is_null() {
                let last_node = (*node_pointer).last;
                link_before(insertion_point, parent_node, new_child, last_node);
                let mut moved_node = new_child;
                while !moved_node.is_null() {
                    (*moved_node).parent = parent_node;
                    if moved_node == last_node {
                        break;
                    }
                    moved_node = (*moved_node).next;
                }
                if !crate::namespace_map::is_modern_node(parent_node) {
                    reconcile_namespace_list((*parent_node).doc, new_child, last_node);
                }
                if !(*parent_node).doc.is_null() && (*new_child).type_ == libxml2_sys::XML_DTD_NODE
                {
                    (*(*parent_node).doc).intSubset = new_child.cast();
                    (*new_child).parent = (*parent_node).doc.cast();
                }
            }
            if has_node_object(node_pointer) {
                (*node_pointer).children = std::ptr::null_mut();
                (*node_pointer).last = std::ptr::null_mut();
            } else {
                libxml2_sys::nphp_xml_free(node_pointer.cast());
            }
        } else {
            if insertion_point == node_pointer {
                insertion_point = (*node_pointer).next;
            }
            libxml2_sys::xmlUnlinkNode(node_pointer);
            link_before(insertion_point, parent_node, node_pointer, node_pointer);
            (*node_pointer).parent = parent_node;
            if !(*parent_node).doc.is_null() && (*node_pointer).type_ == libxml2_sys::XML_DTD_NODE {
                (*(*parent_node).doc).intSubset = node_pointer.cast();
                (*node_pointer).parent = (*parent_node).doc.cast();
            } else if !crate::namespace_map::is_modern_node(parent_node) {
                reconcile_namespaces((*parent_node).doc, node_pointer);
            }
        }
    }
}

/// php-src's `php_dom_pre_insert()`.
fn pre_insert_node(
    native_context: &mut dyn NativeContext,
    is_strict: bool,
    node_pointer: *mut xmlNode,
    parent_node: *mut xmlNode,
    insertion_point: *mut xmlNode,
) -> Result<bool, NativeError> {
    if node_pointer.is_null() {
        return Ok(false);
    }
    // SAFETY: a live parent.
    let document_node = unsafe { (*parent_node).doc };
    match check_pre_insert(
        native_context,
        is_strict,
        parent_node,
        node_pointer,
        insertion_point,
        document_node,
    ) {
        Ok(true) => {
            insert_node_unchecked(node_pointer, parent_node, insertion_point);
            Ok(true)
        }
        other_result => {
            clean_up_inserted_node(node_pointer);
            other_result
        }
    }
}

/// The context of a ParentNode/ChildNode method: `$this`, its node and
/// whether errors are strict.
pub(crate) struct ParentContext {
    pub this_object: DomObject,
    pub this_node: *mut xmlNode,
}

impl ParentContext {
    fn is_strict(&self) -> bool {
        self.this_object.is_strict_error()
    }
}

/// php-src's `dom_parent_node_append()`.
pub(crate) fn append_node_items(
    native_context: &mut dyn NativeContext,
    parent_context: &ParentContext,
    node_items: &[NodeArgument],
) -> Result<(), NativeError> {
    parent_context.this_object.invalidate_list_cache();
    let Some(single_node) = convert_to_single_node(
        native_context,
        parent_context.is_strict(),
        parent_context.this_node,
        node_items,
    )?
    else {
        return Ok(());
    };
    pre_insert_node(
        native_context,
        parent_context.is_strict(),
        single_node,
        parent_context.this_node,
        std::ptr::null_mut(),
    )?;
    Ok(())
}

/// php-src's `dom_parent_node_prepend()`.
pub(crate) fn prepend_node_items(
    native_context: &mut dyn NativeContext,
    parent_context: &ParentContext,
    node_items: &[NodeArgument],
) -> Result<(), NativeError> {
    // SAFETY: a live node.
    let first_child = unsafe { (*parent_context.this_node).children };
    if first_child.is_null() {
        return append_node_items(native_context, parent_context, node_items);
    }
    parent_context.this_object.invalidate_list_cache();
    let Some(single_node) = convert_to_single_node(
        native_context,
        parent_context.is_strict(),
        parent_context.this_node,
        node_items,
    )?
    else {
        return Ok(());
    };
    // SAFETY: a live node.
    let first_child = unsafe { (*parent_context.this_node).children };
    pre_insert_node(
        native_context,
        parent_context.is_strict(),
        single_node,
        parent_context.this_node,
        first_child,
    )?;
    Ok(())
}

/// php-src's `dom_parent_node_after()`.
pub(crate) fn insert_items_after(
    native_context: &mut dyn NativeContext,
    parent_context: &ParentContext,
    node_items: &[NodeArgument],
) -> Result<(), NativeError> {
    // SAFETY: a live node and its siblings.
    let (parent_node, mut viable_next) = unsafe {
        (
            (*parent_context.this_node).parent,
            (*parent_context.this_node).next,
        )
    };
    if parent_node.is_null() {
        return Ok(());
    }
    while !viable_next.is_null() && is_node_in_arguments(node_items, viable_next) {
        // SAFETY: a live sibling.
        viable_next = unsafe { (*viable_next).next };
    }
    parent_context.this_object.invalidate_list_cache();
    let single_node = convert_to_single_node(
        native_context,
        parent_context.is_strict(),
        parent_node,
        node_items,
    )?;
    if let Some(single_node) = single_node {
        pre_insert_node(
            native_context,
            parent_context.is_strict(),
            single_node,
            parent_node,
            viable_next,
        )?;
    }
    Ok(())
}

/// php-src's `dom_parent_node_before()`.
pub(crate) fn insert_items_before(
    native_context: &mut dyn NativeContext,
    parent_context: &ParentContext,
    node_items: &[NodeArgument],
) -> Result<(), NativeError> {
    // SAFETY: a live node and its siblings.
    let (parent_node, mut viable_previous) = unsafe {
        (
            (*parent_context.this_node).parent,
            (*parent_context.this_node).prev,
        )
    };
    if parent_node.is_null() {
        return Ok(());
    }
    while !viable_previous.is_null() && is_node_in_arguments(node_items, viable_previous) {
        // SAFETY: a live sibling.
        viable_previous = unsafe { (*viable_previous).prev };
    }
    parent_context.this_object.invalidate_list_cache();
    let single_node = convert_to_single_node(
        native_context,
        parent_context.is_strict(),
        parent_node,
        node_items,
    )?;
    // SAFETY: live nodes.
    let insertion_point = unsafe {
        if viable_previous.is_null() {
            (*parent_node).children
        } else {
            (*viable_previous).next
        }
    };
    if let Some(single_node) = single_node {
        pre_insert_node(
            native_context,
            parent_context.is_strict(),
            single_node,
            parent_node,
            insertion_point,
        )?;
    }
    Ok(())
}

/// php-src's `dom_child_removal_preconditions()`.
fn check_child_removal(
    native_context: &mut dyn NativeContext,
    parent_context: &ParentContext,
) -> Result<bool, NativeError> {
    let child_node = parent_context.this_node;
    // SAFETY: a live node.
    unsafe {
        if is_read_only(child_node)
            || (!(*child_node).parent.is_null() && is_read_only((*child_node).parent))
        {
            raise_dom_error(
                native_context,
                NO_MODIFICATION_ALLOWED_ERR,
                parent_context.is_strict(),
            )?;
            return Ok(false);
        }
        if (*child_node).parent.is_null() {
            raise_dom_error(native_context, NOT_FOUND_ERR, parent_context.is_strict())?;
            return Ok(false);
        }
    }
    Ok(true)
}

/// php-src's `dom_child_node_remove()`.
pub(crate) fn remove_child_node(
    native_context: &mut dyn NativeContext,
    parent_context: &ParentContext,
) -> Result<(), NativeError> {
    if !check_child_removal(native_context, parent_context)? {
        return Ok(());
    }
    parent_context.this_object.invalidate_list_cache();
    // SAFETY: a live node.
    unsafe { libxml2_sys::xmlUnlinkNode(parent_context.this_node) };
    Ok(())
}

/// php-src's `dom_child_replace_with()`.
pub(crate) fn replace_with_items(
    native_context: &mut dyn NativeContext,
    parent_context: &ParentContext,
    node_items: &[NodeArgument],
) -> Result<(), NativeError> {
    let child_node = parent_context.this_node;
    // SAFETY: a live node and its siblings.
    let (parent_node, mut viable_next) = unsafe { ((*child_node).parent, (*child_node).next) };
    if parent_node.is_null() {
        return Ok(());
    }
    while !viable_next.is_null() && is_node_in_arguments(node_items, viable_next) {
        // SAFETY: a live sibling.
        viable_next = unsafe { (*viable_next).next };
    }
    if !check_child_removal(native_context, parent_context)? {
        return Ok(());
    }
    parent_context.this_object.invalidate_list_cache();
    let Some(single_node) = convert_to_single_node(
        native_context,
        parent_context.is_strict(),
        parent_node,
        node_items,
    )?
    else {
        return Ok(());
    };
    // SAFETY: a live parent.
    let document_node = unsafe { (*parent_node).doc };
    match check_pre_insert(
        native_context,
        parent_context.is_strict(),
        parent_node,
        single_node,
        viable_next,
        document_node,
    ) {
        Ok(true) => {
            // SAFETY: live nodes.
            unsafe {
                if (*child_node).parent != single_node {
                    libxml2_sys::xmlUnlinkNode(child_node);
                }
            }
            insert_node_unchecked(single_node, parent_node, viable_next);
            Ok(())
        }
        Ok(false) => {
            clean_up_inserted_node(single_node);
            Ok(())
        }
        Err(native_error) => {
            clean_up_inserted_node(single_node);
            Err(native_error)
        }
    }
}

/// php-src's `dom_parent_node_replace_children()`.
pub(crate) fn replace_children_items(
    native_context: &mut dyn NativeContext,
    parent_context: &ParentContext,
    node_items: &[NodeArgument],
) -> Result<(), NativeError> {
    let this_node = parent_context.this_node;
    parent_context.this_object.invalidate_list_cache();
    let Some(single_node) = convert_to_single_node(
        native_context,
        parent_context.is_strict(),
        this_node,
        node_items,
    )?
    else {
        return Ok(());
    };
    // SAFETY: a live node.
    let document_node = unsafe { (*this_node).doc };
    match check_pre_insert(
        native_context,
        parent_context.is_strict(),
        this_node,
        single_node,
        std::ptr::null_mut(),
        document_node,
    ) {
        Ok(true) => {
            remove_all_children(this_node);
            pre_insert_node(
                native_context,
                parent_context.is_strict(),
                single_node,
                this_node,
                std::ptr::null_mut(),
            )?;
            Ok(())
        }
        Ok(false) => {
            clean_up_inserted_node(single_node);
            Ok(())
        }
        Err(native_error) => {
            clean_up_inserted_node(single_node);
            Err(native_error)
        }
    }
}

/// php-src's `php_dom_pre_insert()` for the other modules: inserts
/// `node_pointer` into `parent_node` before `insertion_point`; false
/// after an error that wasn't thrown (the temporary node is freed).
pub(crate) fn pre_insert_checked(
    native_context: &mut dyn NativeContext,
    is_strict: bool,
    node_pointer: *mut xmlNode,
    parent_node: *mut xmlNode,
    insertion_point: *mut xmlNode,
) -> Result<bool, NativeError> {
    pre_insert_node(
        native_context,
        is_strict,
        node_pointer,
        parent_node,
        insertion_point,
    )
}
