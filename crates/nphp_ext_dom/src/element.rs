//! `DOMElement`, ported from php-src's `element.c` (legacy DOM paths:
//! `php_dom_follow_spec_intern()` is false for every classic object).

use std::ffi::{c_int, c_void};

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpString, PhpValue,
};
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlAttr, xmlDoc, xmlNode, xmlNs};

use crate::dom_object::{
    DomObject, INUSE_ATTRIBUTE_ERR, INVALID_CHARACTER_ERR, INVALID_STATE_ERR, NAMESPACE_ERR,
    NOT_FOUND_ERR, SYNTAX_ERR, WRONG_DOCUMENT_ERR, XML_NAMESPACE_URI, XMLNS_NAMESPACE_URI,
    create_node_value, find_node_object, make_c_text, raise_dom_error, read_node_argument,
    read_text, read_this_node, read_this_object, take_text,
};
use crate::property_handler::{make_qualified_name, mark_ids_modified, prepare_attribute_change};
use crate::tree_edit::{
    find_next_in_tree, has_node_object, pre_insert_checked, reconcile_attribute_namespace,
    unlink_held_nodes,
};

/// php-src's `php_set_attribute_id()`.
pub(crate) fn set_attribute_id(
    dom_object: &DomObject,
    attribute_pointer: *mut xmlAttr,
    is_id: bool,
) {
    // SAFETY: a live attribute.
    unsafe {
        if is_id && (*attribute_pointer).atype != libxml2_sys::XML_ATTRIBUTE_ID {
            (*attribute_pointer).atype = libxml2_sys::XML_ATTRIBUTE_ID;
        } else if !is_id && (*attribute_pointer).atype == libxml2_sys::XML_ATTRIBUTE_ID {
            libxml2_sys::xmlRemoveID((*attribute_pointer).doc, attribute_pointer);
            (*attribute_pointer).atype = 0;
        }
    }
    mark_ids_modified(dom_object);
}

/// libxml2's `xmlAttribute` (a DTD attribute declaration), up to its
/// default value.
#[repr(C)]
struct AttributeDeclaration {
    _private: *mut c_void,
    type_: c_int,
    name: *const u8,
    children: *mut xmlNode,
    last: *mut xmlNode,
    parent: *mut c_void,
    next: *mut xmlNode,
    prev: *mut xmlNode,
    doc: *mut xmlDoc,
    nexth: *mut c_void,
    atype: c_int,
    default_kind: c_int,
    default_value: *const u8,
}

/// A libxml2 string argument: NULL for `None`.
fn make_optional_c_text(text_bytes: Option<&[u8]>) -> Option<std::ffi::CString> {
    text_bytes.map(make_c_text)
}

fn get_c_pointer(text_c: &Option<std::ffi::CString>) -> *const u8 {
    text_c
        .as_ref()
        .map_or(std::ptr::null(), |text_c| text_c.as_ptr().cast())
}

/// `xmlSplitQName2()`: the prefix and the local name of `prefix:local`,
/// or `None` when the name has no (valid) prefix.
fn split_qualified_name(qualified_name: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let name_c = make_c_text(qualified_name);
    let mut prefix_pointer: *mut u8 = std::ptr::null_mut();
    // SAFETY: plain libxml2 call; both results are ours to free.
    let local_pointer =
        unsafe { libxml2_sys::xmlSplitQName2(name_c.as_ptr().cast(), &mut prefix_pointer) };
    let local_bytes = take_text(local_pointer)?;
    let prefix_bytes = take_text(prefix_pointer).unwrap_or_default();
    Some((prefix_bytes, local_bytes))
}

/// php-src's `dom_check_qname()`: the error code, the local name and the
/// prefix.
pub(crate) fn check_qualified_name(
    qualified_name: &[u8],
    uri_length: usize,
) -> (i64, Vec<u8>, Option<Vec<u8>>) {
    if qualified_name.is_empty() {
        return (NAMESPACE_ERR, Vec::new(), None);
    }
    let (local_bytes, prefix_bytes) = match split_qualified_name(qualified_name) {
        Some((prefix_bytes, local_bytes)) => (local_bytes, Some(prefix_bytes)),
        None => {
            if uri_length == 0 {
                return (0, qualified_name.to_vec(), None);
            }
            (qualified_name.to_vec(), None)
        }
    };
    let name_c = make_c_text(qualified_name);
    // SAFETY: plain libxml2 call.
    if unsafe { libxml2_sys::xmlValidateQName(name_c.as_ptr().cast(), 0) } != 0 {
        return (NAMESPACE_ERR, local_bytes, prefix_bytes);
    }
    if prefix_bytes.is_some() && uri_length == 0 {
        return (NAMESPACE_ERR, local_bytes, prefix_bytes);
    }
    (0, local_bytes, prefix_bytes)
}

/// php-src's `dom_get_ns_resolve_prefix_conflict()`.
pub(crate) fn resolve_prefix_conflict(tree_node: *mut xmlNode, uri_bytes: &[u8]) -> *mut xmlNs {
    // SAFETY: a live node; plain libxml2 calls.
    unsafe {
        let document_pointer = (*tree_node).doc;
        if document_pointer.is_null() {
            return std::ptr::null_mut();
        }
        let mut prefix_text = b"default".to_vec();
        let mut counter_value = 1;
        loop {
            let prefix_c = make_c_text(&prefix_text);
            let found_namespace =
                libxml2_sys::xmlSearchNs(document_pointer, tree_node, prefix_c.as_ptr().cast());
            if found_namespace.is_null() {
                let uri_c = make_c_text(uri_bytes);
                return libxml2_sys::xmlNewNs(
                    tree_node,
                    uri_c.as_ptr().cast(),
                    prefix_c.as_ptr().cast(),
                );
            }
            if counter_value > 1000 {
                return std::ptr::null_mut();
            }
            prefix_text = format!("default{counter_value}").into_bytes();
            counter_value += 1;
        }
    }
}

/// php-src's `dom_get_ns_unchecked()`.
pub(crate) fn create_namespace_unchecked(
    node_pointer: *mut xmlNode,
    uri_bytes: &[u8],
    prefix_bytes: Option<&[u8]>,
) -> *mut xmlNs {
    let uri_c = make_c_text(uri_bytes);
    let prefix_c = make_optional_c_text(prefix_bytes);
    // SAFETY: plain libxml2 call on a live node.
    let namespace_pointer = unsafe {
        libxml2_sys::xmlNewNs(
            node_pointer,
            uri_c.as_ptr().cast(),
            get_c_pointer(&prefix_c),
        )
    };
    if namespace_pointer.is_null() {
        return resolve_prefix_conflict(node_pointer, uri_bytes);
    }
    namespace_pointer
}

/// php-src's `dom_get_ns()`: `Err` with `NAMESPACE_ERR`.
pub(crate) fn create_checked_namespace(
    node_pointer: *mut xmlNode,
    uri_bytes: &[u8],
    prefix_bytes: Option<&[u8]>,
) -> Result<*mut xmlNs, i64> {
    let is_invalid = match prefix_bytes {
        Some(prefix_bytes) => {
            (prefix_bytes == b"xml" && uri_bytes != XML_NAMESPACE_URI)
                || (prefix_bytes == b"xmlns" && uri_bytes != XMLNS_NAMESPACE_URI)
                || (uri_bytes == XMLNS_NAMESPACE_URI && prefix_bytes != b"xmlns")
        }
        None => false,
    };
    if is_invalid {
        return Err(NAMESPACE_ERR);
    }
    let namespace_pointer = create_namespace_unchecked(node_pointer, uri_bytes, prefix_bytes);
    if namespace_pointer.is_null() {
        return Err(NAMESPACE_ERR);
    }
    Ok(namespace_pointer)
}

/// php-src's `dom_get_nsdecl()`: the declaration of `local_name` (the
/// default one for an empty name) on the element itself.
pub(crate) fn find_namespace_declaration(
    node_pointer: *mut xmlNode,
    local_name: &[u8],
) -> *mut xmlNs {
    if node_pointer.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: walking a live element's declarations.
    unsafe {
        let mut current_namespace = (*node_pointer).nsDef;
        while !current_namespace.is_null() {
            if local_name.is_empty() {
                if (*current_namespace).prefix.is_null() && !(*current_namespace).href.is_null() {
                    return current_namespace;
                }
            } else if !(*current_namespace).prefix.is_null()
                && read_text((*current_namespace).prefix) == local_name
            {
                return current_namespace;
            }
            current_namespace = (*current_namespace).next;
        }
    }
    std::ptr::null_mut()
}

/// php-src's `php_dom_create_fake_namespace_decl()`: a `DOMNameSpaceNode`
/// for a declaration, which keeps its element's object alive.
pub(crate) fn create_namespace_node(
    native_context: &mut dyn NativeContext,
    element_node: *mut xmlNode,
    original_namespace: *mut xmlNs,
    element_object: &DomObject,
) -> NativeResult {
    // SAFETY: a live element and declaration; the new node is DOM's own.
    let fake_node = unsafe {
        let document_pointer = (*element_node).doc;
        let copied_namespace = libxml2_sys::xmlNewNs(
            std::ptr::null_mut(),
            (*original_namespace).href,
            std::ptr::null(),
        );
        let node_name = if (*original_namespace).prefix.is_null() {
            c"xmlns".as_ptr().cast()
        } else {
            if !copied_namespace.is_null() {
                (*copied_namespace).prefix = libxml2_sys::xmlStrdup((*original_namespace).prefix);
            }
            (*original_namespace).prefix
        };
        let fake_node = libxml2_sys::xmlNewDocNode(
            document_pointer,
            std::ptr::null_mut(),
            node_name,
            (*original_namespace).href,
        );
        if fake_node.is_null() {
            if !copied_namespace.is_null() {
                libxml2_sys::xmlFreeNs(copied_namespace);
            }
            return Ok(PhpValue::Null);
        }
        (*fake_node).type_ = libxml2_sys::XML_NAMESPACE_DECL;
        (*fake_node).parent = element_node;
        (*fake_node).ns = copied_namespace;
        fake_node
    };
    let node_value = create_node_value(native_context, fake_node, Some(element_object))?;
    if let PhpValue::Object(node_object) = &node_value
        && let Some(namespace_object) = DomObject::find_dom_object(node_object)
    {
        *namespace_object.read_payload().parent_object.borrow_mut() =
            Some(element_object.object_handle.clone());
    }
    Ok(node_value)
}

/// php-src's `dom_get_attribute_or_nsdecl()` (legacy): an attribute, a
/// namespace declaration (as an `xmlNs`) or a DTD attribute declaration.
fn find_attribute_or_declaration(
    element_node: *mut xmlNode,
    attribute_name: &[u8],
) -> *mut xmlNode {
    let name_c = make_c_text(attribute_name);
    // SAFETY: plain libxml2 calls on a live element.
    unsafe {
        let mut prefix_length: c_int = 0;
        let local_pointer = libxml2_sys::xmlSplitQName3(name_c.as_ptr().cast(), &mut prefix_length);
        if !local_pointer.is_null() {
            let prefix_length = prefix_length.max(0) as usize;
            let local_bytes = read_text(local_pointer);
            if prefix_length == 5 && attribute_name.starts_with(b"xmlns:") {
                let mut current_namespace = (*element_node).nsDef;
                while !current_namespace.is_null() {
                    if libxml2_sys::xmlStrEqual((*current_namespace).prefix, local_pointer) != 0 {
                        break;
                    }
                    current_namespace = (*current_namespace).next;
                }
                return current_namespace.cast();
            }
            let prefix_c = make_c_text(&attribute_name[..prefix_length]);
            let found_namespace = libxml2_sys::xmlSearchNs(
                (*element_node).doc,
                element_node,
                prefix_c.as_ptr().cast(),
            );
            if !found_namespace.is_null() {
                let local_c = make_c_text(local_bytes);
                return libxml2_sys::xmlHasNsProp(
                    element_node,
                    local_c.as_ptr().cast(),
                    (*found_namespace).href,
                )
                .cast();
            }
        } else if attribute_name == b"xmlns" {
            let mut current_namespace = (*element_node).nsDef;
            while !current_namespace.is_null() {
                if (*current_namespace).prefix.is_null() {
                    return current_namespace.cast();
                }
                current_namespace = (*current_namespace).next;
            }
            return std::ptr::null_mut();
        }
        libxml2_sys::xmlHasNsProp(element_node, name_c.as_ptr().cast(), std::ptr::null()).cast()
    }
}

/// php-src's `php_dom_get_attribute_node()`: the first attribute whose
/// qualified name is `qualified_name` (lowercased first on an HTML
/// element of an HTML document).
pub(crate) fn find_attribute_by_qualified_name(
    element_node: *mut xmlNode,
    qualified_name: &[u8],
) -> *mut xmlNode {
    let wanted_name = if crate::namespace_map::is_html_in_html_document(element_node) {
        qualified_name.to_ascii_lowercase()
    } else {
        qualified_name.to_vec()
    };
    // SAFETY: walking a live element's attributes.
    unsafe {
        let mut attribute_pointer = (*element_node).properties;
        while !attribute_pointer.is_null() {
            if crate::property_handler::make_qualified_name(attribute_pointer.cast()) == wanted_name
            {
                return attribute_pointer.cast();
            }
            attribute_pointer = (*attribute_pointer).next;
        }
    }
    std::ptr::null_mut()
}

/// Whether an object is of a `Dom\` class (php-src's
/// `php_dom_follow_spec_intern()`).
fn is_modern_object(dom_object: &DomObject) -> bool {
    dom_object.read_payload().is_modern
}

/// php-src's `dom_get_attribute_or_nsdecl()`: the modern API matches
/// qualified names only.
fn find_attribute_for(
    dom_object: &DomObject,
    element_node: *mut xmlNode,
    attribute_name: &[u8],
) -> *mut xmlNode {
    if is_modern_object(dom_object) {
        find_attribute_by_qualified_name(element_node, attribute_name)
    } else {
        find_attribute_or_declaration(element_node, attribute_name)
    }
}

/// php-src's `dom_check_register_attribute_id()`.
fn register_attribute_id(dom_object: &DomObject, attribute_pointer: *mut xmlAttr) {
    mark_ids_modified(dom_object);
    // SAFETY: a live attribute and its document.
    unsafe {
        let document_pointer = (*attribute_pointer).doc;
        if (*attribute_pointer).atype != libxml2_sys::XML_ATTRIBUTE_ID
            && !document_pointer.is_null()
            && (*document_pointer).type_ == libxml2_sys::XML_HTML_DOCUMENT_NODE
            && (*attribute_pointer).ns.is_null()
            && read_text((*attribute_pointer).name) == b"id"
        {
            (*attribute_pointer).atype = libxml2_sys::XML_ATTRIBUTE_ID;
        }
    }
}

/// The type of what [`find_attribute_or_declaration`] found (an `xmlNs`
/// keeps its type second as well).
fn read_found_type(found_node: *mut xmlNode) -> c_int {
    // SAFETY: an attribute, an attribute declaration or a namespace;
    // `xmlNs` has its type in its second field too.
    unsafe {
        let namespace_pointer = found_node.cast::<xmlNs>();
        if (*namespace_pointer).type_ == libxml2_sys::XML_NAMESPACE_DECL {
            return libxml2_sys::XML_NAMESPACE_DECL;
        }
        (*found_node).type_
    }
}

pub(crate) fn run_element_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let qualified_name = native_context.read_string_argument(0);
    let value_text = native_context.read_optional_string_argument(1);
    let namespace_text = native_context
        .read_optional_string_argument(2)
        .unwrap_or_else(PhpString::create_empty);
    let name_bytes = qualified_name.get_byte_slice();
    let name_c = make_c_text(name_bytes);
    // SAFETY: plain libxml2 call.
    if unsafe { libxml2_sys::xmlValidateName(name_c.as_ptr().cast(), 0) } != 0 {
        raise_dom_error(native_context, INVALID_CHARACTER_ERR, true)?;
        return Ok(PhpValue::Null);
    }
    let uri_bytes = namespace_text.get_byte_slice();
    let node_pointer = if !uri_bytes.is_empty() {
        let (mut error_code, local_bytes, prefix_bytes) =
            check_qualified_name(name_bytes, uri_bytes.len());
        let mut new_node = std::ptr::null_mut();
        if error_code == 0 {
            let local_c = make_c_text(&local_bytes);
            // SAFETY: plain libxml2 calls on a new node.
            unsafe {
                new_node = libxml2_sys::xmlNewDocNode(
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    local_c.as_ptr().cast(),
                    std::ptr::null(),
                );
                if !new_node.is_null() {
                    match create_checked_namespace(new_node, uri_bytes, prefix_bytes.as_deref()) {
                        Ok(namespace_pointer) => libxml2_sys::xmlSetNs(new_node, namespace_pointer),
                        Err(namespace_error) => {
                            error_code = namespace_error;
                            libxml2_sys::xmlSetNs(new_node, std::ptr::null_mut());
                        }
                    }
                }
            }
        }
        if error_code != 0 {
            if !new_node.is_null() {
                // SAFETY: the node was made here and nobody holds it.
                unsafe { libxml2_sys::xmlFreeNode(new_node) };
            }
            raise_dom_error(native_context, error_code, true)?;
            return Ok(PhpValue::Null);
        }
        new_node
    } else {
        if split_qualified_name(name_bytes).is_some() {
            raise_dom_error(native_context, NAMESPACE_ERR, true)?;
            return Ok(PhpValue::Null);
        }
        // SAFETY: plain libxml2 call.
        unsafe {
            libxml2_sys::xmlNewDocNode(
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                name_c.as_ptr().cast(),
                std::ptr::null(),
            )
        }
    };
    if node_pointer.is_null() {
        raise_dom_error(native_context, INVALID_STATE_ERR, true)?;
        return Ok(PhpValue::Null);
    }
    if let Some(value_text) = &value_text
        && value_text.get_length() > 0
    {
        let value_bytes = value_text.get_byte_slice();
        // SAFETY: a new node.
        unsafe {
            libxml2_sys::xmlNodeSetContentLen(
                node_pointer,
                crate::dom_object::read_byte_pointer(value_bytes),
                value_bytes.len() as c_int,
            );
        }
    }
    let this_object = read_this_object(native_context)?;
    let dom_payload = this_object.read_payload();
    dom_payload.release_node();
    *dom_payload.document_holder.borrow_mut() = None;
    this_object.attach_node(node_pointer, None);
    Ok(PhpValue::Null)
}

pub(crate) fn run_element_get_attribute(native_context: &mut dyn NativeContext) -> NativeResult {
    let attribute_name = native_context.read_string_argument(0);
    let (this_object, element_node) = read_this_node(native_context)?;
    let found_node =
        find_attribute_for(&this_object, element_node, attribute_name.get_byte_slice());
    if found_node.is_null() {
        if is_modern_object(&this_object) {
            return Ok(PhpValue::Null);
        }
        return Ok(PhpValue::String(PhpString::create_empty()));
    }
    // SAFETY: what was found is live.
    let value_bytes = unsafe {
        match read_found_type(found_node) {
            libxml2_sys::XML_ATTRIBUTE_NODE => take_text(libxml2_sys::xmlNodeListGetString(
                (*found_node).doc,
                (*found_node).children,
                1,
            )),
            libxml2_sys::XML_NAMESPACE_DECL => {
                let namespace_pointer = found_node.cast::<xmlNs>();
                (!(*namespace_pointer).href.is_null())
                    .then(|| read_text((*namespace_pointer).href).to_vec())
            }
            _ => {
                let attribute_declaration = found_node.cast::<AttributeDeclaration>();
                (!(*attribute_declaration).default_value.is_null())
                    .then(|| read_text((*attribute_declaration).default_value).to_vec())
            }
        }
    };
    Ok(PhpValue::String(PhpString::from(
        value_bytes.unwrap_or_default(),
    )))
}

pub(crate) fn run_element_get_attribute_names(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let (this_object, element_node) = read_this_node(native_context)?;
    let mut name_array = PhpArray::create_empty();
    // SAFETY: walking a live element's declarations and attributes.
    unsafe {
        let mut current_namespace = if is_modern_object(&this_object) {
            std::ptr::null_mut()
        } else {
            (*element_node).nsDef
        };
        while !current_namespace.is_null() {
            let mut name_bytes = b"xmlns".to_vec();
            if !(*current_namespace).prefix.is_null() {
                name_bytes.push(b':');
                name_bytes.extend_from_slice(read_text((*current_namespace).prefix));
            }
            let _ = name_array.push_value(PhpValue::String(PhpString::from(name_bytes)));
            current_namespace = (*current_namespace).next;
        }
        let mut attribute_node = (*element_node).properties;
        while !attribute_node.is_null() {
            let _ = name_array.push_value(PhpValue::String(PhpString::from(make_qualified_name(
                attribute_node.cast(),
            ))));
            attribute_node = (*attribute_node).next;
        }
    }
    Ok(PhpValue::Array(name_array))
}

/// php-src's `dom_create_attribute()`.
fn create_attribute(
    element_node: *mut xmlNode,
    attribute_name: &[u8],
    value_bytes: &[u8],
) -> *mut xmlNode {
    let value_c = make_c_text(value_bytes);
    // SAFETY: plain libxml2 calls on a live element.
    unsafe {
        if attribute_name == b"xmlns" {
            libxml2_sys::xmlNewNs(element_node, value_c.as_ptr().cast(), std::ptr::null()).cast()
        } else {
            let name_c = make_c_text(attribute_name);
            libxml2_sys::xmlSetProp(
                element_node,
                name_c.as_ptr().cast(),
                value_c.as_ptr().cast(),
            )
            .cast()
        }
    }
}

pub(crate) fn run_element_set_attribute(native_context: &mut dyn NativeContext) -> NativeResult {
    let attribute_name = native_context.read_string_argument(0);
    let value_text = native_context.read_string_argument(1);
    let name_bytes = attribute_name.get_byte_slice();
    if name_bytes.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "qualifiedName",
            "must not be empty",
        ));
    }
    let name_c = make_c_text(name_bytes);
    // SAFETY: plain libxml2 call.
    if unsafe { libxml2_sys::xmlValidateName(name_c.as_ptr().cast(), 0) } != 0 {
        raise_dom_error(native_context, INVALID_CHARACTER_ERR, true)?;
        return Ok(PhpValue::Null);
    }
    let (this_object, element_node) = read_this_node(native_context)?;
    if is_modern_object(&this_object) {
        set_modern_attribute(
            &this_object,
            element_node,
            name_bytes,
            value_text.get_byte_slice(),
        );
        return Ok(PhpValue::Null);
    }
    let found_node = find_attribute_or_declaration(element_node, name_bytes);
    if !found_node.is_null() {
        match read_found_type(found_node) {
            libxml2_sys::XML_ATTRIBUTE_NODE => {
                prepare_attribute_change(&this_object, found_node.cast());
                // SAFETY: a live attribute.
                unlink_held_nodes(unsafe { (*found_node).children });
            }
            libxml2_sys::XML_NAMESPACE_DECL => return Ok(PhpValue::Bool(false)),
            _ => {}
        }
    }
    let new_node = create_attribute(element_node, name_bytes, value_text.get_byte_slice());
    if new_node.is_null() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "qualifiedName",
            "must be a valid XML attribute",
        ));
    }
    if read_found_type(new_node) == libxml2_sys::XML_NAMESPACE_DECL {
        return Ok(PhpValue::Bool(true));
    }
    create_node_value(native_context, new_node, Some(&this_object))
}

/// The modern `setAttribute()`: the value of the attribute with that
/// qualified name, or a new attribute without a namespace.
fn set_modern_attribute(
    this_object: &DomObject,
    element_node: *mut xmlNode,
    name_bytes: &[u8],
    value_bytes: &[u8],
) {
    let found_node = find_attribute_by_qualified_name(element_node, name_bytes);
    // SAFETY: a live element and attribute.
    unsafe {
        if !found_node.is_null() {
            prepare_attribute_change(this_object, found_node.cast());
            crate::tree_edit::remove_all_children(found_node);
            let value_c = make_c_text(value_bytes);
            let text_node = libxml2_sys::xmlNewDocText((*found_node).doc, value_c.as_ptr().cast());
            libxml2_sys::xmlAddChild(found_node, text_node);
            return;
        }
        let processed_name = if crate::namespace_map::is_html_in_html_document(element_node) {
            name_bytes.to_ascii_lowercase()
        } else {
            name_bytes.to_vec()
        };
        let name_c = make_c_text(&processed_name);
        let value_c = make_c_text(value_bytes);
        let attribute_pointer = libxml2_sys::xmlSetNsProp(
            element_node,
            std::ptr::null_mut(),
            name_c.as_ptr().cast(),
            value_c.as_ptr().cast(),
        );
        if !attribute_pointer.is_null() {
            register_attribute_id(this_object, attribute_pointer);
        }
    }
}

/// php-src's `dom_deep_ns_redef()`.
fn redefine_namespace_deeply(node_pointer: *mut xmlNode, redefined_namespace: *mut xmlNs) {
    let mut work_items: Vec<(*mut xmlNode, *mut xmlNs)> =
        vec![(node_pointer, std::ptr::null_mut())];
    while let Some((current_node, mut defined_namespace)) = work_items.pop() {
        // SAFETY: walking a live subtree.
        unsafe {
            if (*current_node).ns == redefined_namespace {
                if defined_namespace.is_null() {
                    defined_namespace = libxml2_sys::xmlNewNs(
                        current_node,
                        (*redefined_namespace).href,
                        (*redefined_namespace).prefix,
                    );
                }
                (*current_node).ns = defined_namespace;
            }
            let mut attribute_node = (*current_node).properties;
            while !attribute_node.is_null() {
                if (*attribute_node).ns == redefined_namespace {
                    if defined_namespace.is_null() {
                        defined_namespace = libxml2_sys::xmlNewNs(
                            current_node,
                            (*redefined_namespace).href,
                            (*redefined_namespace).prefix,
                        );
                    }
                    (*attribute_node).ns = defined_namespace;
                }
                attribute_node = (*attribute_node).next;
            }
            let mut child_node = (*current_node).children;
            while !child_node.is_null() {
                if (*child_node).type_ == libxml2_sys::XML_ELEMENT_NODE {
                    work_items.push((child_node, defined_namespace));
                }
                child_node = (*child_node).next;
            }
        }
    }
}

/// php-src's `dom_remove_attribute()`.
fn remove_attribute(
    this_object: &DomObject,
    element_node: *mut xmlNode,
    found_node: *mut xmlNode,
) -> bool {
    match read_found_type(found_node) {
        libxml2_sys::XML_ATTRIBUTE_NODE => {
            // SAFETY: a live attribute of the element.
            unsafe {
                if !has_node_object(found_node) {
                    unlink_held_nodes((*found_node).children);
                    libxml2_sys::xmlUnlinkNode(found_node);
                    libxml2_sys::xmlFreeProp(found_node.cast());
                } else {
                    libxml2_sys::xmlUnlinkNode(found_node);
                }
            }
        }
        libxml2_sys::XML_NAMESPACE_DECL => {
            let namespace_pointer = found_node.cast::<xmlNs>();
            // SAFETY: a declaration of the live element.
            unsafe {
                if (*element_node).nsDef == namespace_pointer {
                    (*element_node).nsDef = (*namespace_pointer).next;
                } else if !(*element_node).nsDef.is_null() {
                    let mut previous_namespace = (*element_node).nsDef;
                    let mut current_namespace = (*previous_namespace).next;
                    while !current_namespace.is_null() {
                        if current_namespace == namespace_pointer {
                            (*previous_namespace).next = (*current_namespace).next;
                            break;
                        }
                        previous_namespace = current_namespace;
                        current_namespace = (*current_namespace).next;
                    }
                } else {
                    return true;
                }
                (*namespace_pointer).next = std::ptr::null_mut();
                nphp_ext_libxml::set_old_namespace((*element_node).doc, namespace_pointer);
            }
            redefine_namespace_deeply(element_node, namespace_pointer);
        }
        _ => return false,
    }
    this_object.invalidate_list_cache();
    true
}

pub(crate) fn run_element_remove_attribute(native_context: &mut dyn NativeContext) -> NativeResult {
    let attribute_name = native_context.read_string_argument(0);
    let (this_object, element_node) = read_this_node(native_context)?;
    let found_node =
        find_attribute_for(&this_object, element_node, attribute_name.get_byte_slice());
    if is_modern_object(&this_object) {
        if !found_node.is_null() {
            remove_attribute(&this_object, element_node, found_node);
        }
        return Ok(PhpValue::Null);
    }
    if found_node.is_null() {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(remove_attribute(
        &this_object,
        element_node,
        found_node,
    )))
}

pub(crate) fn run_element_get_attribute_node(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let attribute_name = native_context.read_string_argument(0);
    let (this_object, element_node) = read_this_node(native_context)?;
    let found_node =
        find_attribute_for(&this_object, element_node, attribute_name.get_byte_slice());
    if found_node.is_null() {
        if is_modern_object(&this_object) {
            return Ok(PhpValue::Null);
        }
        return Ok(PhpValue::Bool(false));
    }
    if read_found_type(found_node) == libxml2_sys::XML_NAMESPACE_DECL {
        return create_namespace_node(
            native_context,
            element_node,
            found_node.cast(),
            &this_object,
        );
    }
    create_node_value(native_context, found_node, Some(&this_object))
}

/// php-src's `dom_element_set_attribute_node_common()` (legacy).
fn set_attribute_node(native_context: &mut dyn NativeContext, use_namespace: bool) -> NativeResult {
    let (this_object, element_node) = read_this_node(native_context)?;
    let (_, attribute_node) = read_node_argument(native_context, 0)?;
    let attribute_pointer = attribute_node.cast::<xmlAttr>();
    let is_modern = is_modern_object(&this_object);
    // SAFETY: live nodes.
    unsafe {
        if is_modern {
            if !(*attribute_pointer).parent.is_null() && (*attribute_pointer).parent != element_node
            {
                raise_dom_error(native_context, INUSE_ATTRIBUTE_ERR, true)?;
                return Ok(PhpValue::Null);
            }
            if !(*attribute_pointer).doc.is_null()
                && (*attribute_pointer).doc != (*element_node).doc
            {
                crate::modern_tree::adopt_modern_node(
                    attribute_node,
                    &this_object,
                    (*element_node).doc,
                );
            }
        } else if !((*attribute_pointer).doc.is_null()
            || (*attribute_pointer).doc == (*element_node).doc)
        {
            raise_dom_error(
                native_context,
                WRONG_DOCUMENT_ERR,
                this_object.is_strict_error(),
            )?;
            return Ok(PhpValue::Bool(false));
        }
        let attribute_namespace = (*attribute_pointer).ns;
        let mut existing_attribute = if use_namespace && !attribute_namespace.is_null() {
            libxml2_sys::xmlHasNsProp(
                element_node,
                (*attribute_pointer).name,
                (*attribute_namespace).href,
            )
        } else if attribute_namespace.is_null() {
            libxml2_sys::xmlHasNsProp(element_node, (*attribute_pointer).name, std::ptr::null())
        } else {
            libxml2_sys::xmlHasProp(element_node, (*attribute_pointer).name)
        };
        if !existing_attribute.is_null()
            && (*existing_attribute).type_ == libxml2_sys::XML_ATTRIBUTE_DECL
        {
            existing_attribute = std::ptr::null_mut();
        }
        if !existing_attribute.is_null() {
            if existing_attribute == attribute_pointer {
                return Ok(PhpValue::Null);
            }
            libxml2_sys::xmlUnlinkNode(existing_attribute.cast());
        }
        if !(*attribute_pointer).parent.is_null() {
            libxml2_sys::xmlUnlinkNode(attribute_node);
        }
        // php-src's `dom_set_document_ref_pointers_attr()`.
        if (*attribute_pointer).doc.is_null()
            && !(*element_node).doc.is_null()
            && let Some(document_holder) = this_object.read_holder()
        {
            set_attribute_holders(attribute_pointer, &document_holder);
        }
        libxml2_sys::xmlAddChild(element_node, attribute_node);
        if is_modern {
            register_attribute_id(&this_object, attribute_pointer);
        } else {
            mark_ids_modified(&this_object);
            reconcile_attribute_namespace(attribute_pointer);
        }
        if !existing_attribute.is_null() {
            return create_node_value(
                native_context,
                existing_attribute.cast(),
                Some(&this_object),
            );
        }
    }
    Ok(PhpValue::Null)
}

/// php-src's `dom_set_document_ref_pointers_attr()`: the attribute's and
/// its children's objects without a document get this one.
fn set_attribute_holders(
    attribute_pointer: *mut xmlAttr,
    document_holder: &std::rc::Rc<crate::dom_object::DocumentHolder>,
) {
    let set_single_holder = |node_pointer: *mut xmlNode| {
        if let Some(node_object) = find_node_object(node_pointer) {
            let dom_payload = node_object.read_payload();
            if dom_payload.document_holder.borrow().is_none() {
                *dom_payload.document_holder.borrow_mut() = Some(document_holder.clone());
            }
        }
    };
    set_single_holder(attribute_pointer.cast());
    // SAFETY: a live attribute.
    let mut child_node = unsafe { (*attribute_pointer).children };
    while !child_node.is_null() {
        set_single_holder(child_node);
        // SAFETY: a live sibling.
        child_node = unsafe { (*child_node).next };
    }
}

pub(crate) fn run_element_set_attribute_node(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    set_attribute_node(native_context, false)
}

pub(crate) fn run_element_set_attribute_node_ns(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    set_attribute_node(native_context, true)
}

pub(crate) fn run_element_remove_attribute_node(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let (this_object, element_node) = read_this_node(native_context)?;
    let (_, attribute_node) = read_node_argument(native_context, 0)?;
    // SAFETY: a live attribute.
    if unsafe { (*attribute_node).parent } != element_node {
        raise_dom_error(native_context, NOT_FOUND_ERR, this_object.is_strict_error())?;
        return Ok(PhpValue::Bool(false));
    }
    this_object.invalidate_list_cache();
    // SAFETY: a live attribute of the element.
    unsafe { libxml2_sys::xmlUnlinkNode(attribute_node) };
    create_node_value(native_context, attribute_node, Some(&this_object))
}

/// php-src's `dom_get_attribute_ns()` (legacy).
fn read_attribute_ns(
    element_node: *mut xmlNode,
    uri_bytes: Option<&[u8]>,
    local_name: &[u8],
    is_modern: bool,
) -> Option<Vec<u8>> {
    let uri_bytes = if is_modern {
        uri_bytes.filter(|uri_bytes| !uri_bytes.is_empty())
    } else {
        uri_bytes
    };
    let name_c = make_c_text(local_name);
    let uri_c = make_optional_c_text(uri_bytes);
    // SAFETY: plain libxml2 call on a live element.
    let attribute_value = take_text(unsafe {
        libxml2_sys::xmlGetNsProp(element_node, name_c.as_ptr().cast(), get_c_pointer(&uri_c))
    });
    if attribute_value.is_some() {
        return attribute_value;
    }
    if !is_modern && uri_bytes == Some(XMLNS_NAMESPACE_URI) {
        let namespace_pointer = find_namespace_declaration(element_node, local_name);
        if !namespace_pointer.is_null() {
            // SAFETY: a live declaration.
            return Some(read_text(unsafe { (*namespace_pointer).href }).to_vec());
        }
    }
    None
}

pub(crate) fn run_element_get_attribute_ns(native_context: &mut dyn NativeContext) -> NativeResult {
    let namespace_text = native_context.read_optional_string_argument(0);
    let local_name = native_context.read_string_argument(1);
    let (this_object, element_node) = read_this_node(native_context)?;
    let is_modern = is_modern_object(&this_object);
    let attribute_value = read_attribute_ns(
        element_node,
        namespace_text.as_ref().map(PhpString::get_byte_slice),
        local_name.get_byte_slice(),
        is_modern,
    );
    match attribute_value {
        Some(value_bytes) => Ok(PhpValue::String(PhpString::from(value_bytes))),
        None if is_modern => Ok(PhpValue::Null),
        None => Ok(PhpValue::String(PhpString::create_empty())),
    }
}

pub(crate) fn run_element_has_attribute(native_context: &mut dyn NativeContext) -> NativeResult {
    let attribute_name = native_context.read_string_argument(0);
    let (this_object, element_node) = read_this_node(native_context)?;
    let found_node =
        find_attribute_for(&this_object, element_node, attribute_name.get_byte_slice());
    Ok(PhpValue::Bool(!found_node.is_null()))
}

pub(crate) fn run_element_has_attribute_ns(native_context: &mut dyn NativeContext) -> NativeResult {
    let namespace_text = native_context.read_optional_string_argument(0);
    let local_name = native_context.read_string_argument(1);
    let (this_object, element_node) = read_this_node(native_context)?;
    let attribute_value = read_attribute_ns(
        element_node,
        namespace_text.as_ref().map(PhpString::get_byte_slice),
        local_name.get_byte_slice(),
        is_modern_object(&this_object),
    );
    Ok(PhpValue::Bool(attribute_value.is_some()))
}

/// php-src's `dom_set_attribute_ns_legacy()`.
fn set_attribute_ns(
    native_context: &mut dyn NativeContext,
    this_object: &DomObject,
    element_node: *mut xmlNode,
    uri_bytes: &[u8],
    name_bytes: &[u8],
    value_bytes: &[u8],
) -> Result<(), NativeError> {
    if name_bytes.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "qualifiedName",
            "must not be empty",
        ));
    }
    let mut is_strict = this_object.is_strict_error();
    let (mut error_code, local_bytes, prefix_bytes) =
        check_qualified_name(name_bytes, uri_bytes.len());
    if error_code == 0 {
        mark_ids_modified(this_object);
        let local_c = make_c_text(&local_bytes);
        let value_c = make_c_text(value_bytes);
        if !uri_bytes.is_empty() {
            let uri_c = make_c_text(uri_bytes);
            // SAFETY: plain libxml2 calls on a live element.
            unsafe {
                let existing_node = libxml2_sys::xmlHasNsProp(
                    element_node,
                    local_c.as_ptr().cast(),
                    uri_c.as_ptr().cast(),
                );
                if !existing_node.is_null()
                    && (*existing_node).type_ != libxml2_sys::XML_ATTRIBUTE_DECL
                {
                    unlink_held_nodes((*existing_node).children);
                }
                let mut is_xmlns = false;
                let mut namespace_pointer;
                if (prefix_bytes.as_deref() == Some(b"xmlns")
                    || (prefix_bytes.is_none() && local_bytes == b"xmlns"))
                    && uri_bytes == XMLNS_NAMESPACE_URI
                {
                    is_xmlns = true;
                    namespace_pointer = if prefix_bytes.is_none() {
                        find_namespace_declaration(element_node, b"")
                    } else {
                        find_namespace_declaration(element_node, &local_bytes)
                    };
                } else {
                    namespace_pointer = libxml2_sys::xmlSearchNsByHref(
                        (*element_node).doc,
                        element_node,
                        uri_c.as_ptr().cast(),
                    );
                    if !namespace_pointer.is_null() && (*namespace_pointer).prefix.is_null() {
                        let mut other_namespace = (*namespace_pointer).next;
                        while !other_namespace.is_null() {
                            if !(*other_namespace).prefix.is_null()
                                && !(*other_namespace).href.is_null()
                                && read_text((*other_namespace).href) == uri_bytes
                            {
                                namespace_pointer = other_namespace;
                                break;
                            }
                            other_namespace = (*other_namespace).next;
                        }
                        if other_namespace.is_null() {
                            let href_bytes = read_text((*namespace_pointer).href).to_vec();
                            namespace_pointer = resolve_prefix_conflict(element_node, &href_bytes);
                        }
                    }
                }
                if namespace_pointer.is_null() {
                    if is_xmlns {
                        let prefix_c = if prefix_bytes.is_none() {
                            None
                        } else {
                            Some(make_c_text(&local_bytes))
                        };
                        libxml2_sys::xmlNewNs(
                            element_node,
                            value_c.as_ptr().cast(),
                            get_c_pointer(&prefix_c),
                        );
                    } else {
                        match create_checked_namespace(
                            element_node,
                            uri_bytes,
                            prefix_bytes.as_deref(),
                        ) {
                            Ok(new_namespace) => namespace_pointer = new_namespace,
                            Err(namespace_error) => error_code = namespace_error,
                        }
                    }
                    libxml2_sys::xmlReconciliateNs((*element_node).doc, element_node);
                } else if is_xmlns {
                    if !(*namespace_pointer).href.is_null() {
                        libxml2_sys::nphp_xml_free((*namespace_pointer).href as *mut c_void);
                    }
                    (*namespace_pointer).href = libxml2_sys::xmlStrdup(value_c.as_ptr().cast());
                }
                if error_code == 0 && !is_xmlns {
                    libxml2_sys::xmlSetNsProp(
                        element_node,
                        namespace_pointer,
                        local_c.as_ptr().cast(),
                        value_c.as_ptr().cast(),
                    );
                }
            }
        } else {
            // SAFETY: plain libxml2 calls on a live element.
            unsafe {
                if libxml2_sys::xmlValidateName(local_c.as_ptr().cast(), 0) != 0 {
                    error_code = INVALID_CHARACTER_ERR;
                    is_strict = true;
                } else {
                    let existing_attribute =
                        libxml2_sys::xmlHasProp(element_node, local_c.as_ptr().cast());
                    if !existing_attribute.is_null()
                        && (*existing_attribute).type_ != libxml2_sys::XML_ATTRIBUTE_DECL
                    {
                        unlink_held_nodes((*existing_attribute).children);
                    }
                    libxml2_sys::xmlSetProp(
                        element_node,
                        local_c.as_ptr().cast(),
                        value_c.as_ptr().cast(),
                    );
                }
            }
        }
    }
    if error_code != 0 {
        raise_dom_error(native_context, error_code, is_strict)?;
    }
    Ok(())
}

pub(crate) fn run_element_set_attribute_ns(native_context: &mut dyn NativeContext) -> NativeResult {
    let namespace_text = native_context.read_optional_string_argument(0);
    let qualified_name = native_context.read_string_argument(1);
    let value_text = native_context.read_string_argument(2);
    let (this_object, element_node) = read_this_node(native_context)?;
    if is_modern_object(&this_object) {
        return set_modern_attribute_ns(
            native_context,
            &this_object,
            element_node,
            namespace_text.as_ref().map(PhpString::get_byte_slice),
            qualified_name.get_byte_slice(),
            value_text.get_byte_slice(),
        );
    }
    set_attribute_ns(
        native_context,
        &this_object,
        element_node,
        namespace_text
            .as_ref()
            .map_or(b"".as_slice(), PhpString::get_byte_slice),
        qualified_name.get_byte_slice(),
        value_text.get_byte_slice(),
    )?;
    Ok(PhpValue::Null)
}

/// php-src's `dom_set_attribute_ns_modern()`.
fn set_modern_attribute_ns(
    native_context: &mut dyn NativeContext,
    this_object: &DomObject,
    element_node: *mut xmlNode,
    uri_bytes: Option<&[u8]>,
    qualified_name: &[u8],
    value_bytes: &[u8],
) -> NativeResult {
    let uri_bytes = uri_bytes.unwrap_or_default();
    match crate::modern_document::validate_and_extract(uri_bytes, qualified_name) {
        Ok((local_name, prefix_bytes)) => {
            // SAFETY: a live element.
            let document_pointer = unsafe { (*element_node).doc };
            let namespace_pointer = crate::namespace_map::find_mapped_namespace(
                document_pointer,
                prefix_bytes.as_deref(),
                Some(uri_bytes),
            );
            let attribute_pointer = crate::tree_edit::set_attribute_value(
                element_node,
                namespace_pointer,
                &local_name,
                value_bytes,
            );
            if attribute_pointer.is_null() {
                raise_dom_error(native_context, INVALID_STATE_ERR, true)?;
            } else {
                register_attribute_id(this_object, attribute_pointer);
            }
        }
        Err(error_code) => raise_dom_error(native_context, error_code, true)?,
    }
    Ok(PhpValue::Null)
}

/// php-src's `dom_remove_eliminated_ns()`.
fn remove_eliminated_namespace(base_node: *mut xmlNode, eliminated_namespace: *mut xmlNs) {
    let clear_single_element = |element_node: *mut xmlNode| {
        // SAFETY: a live element and its attributes.
        unsafe {
            if (*element_node).ns == eliminated_namespace {
                (*element_node).ns = std::ptr::null_mut();
            }
            let mut attribute_node = (*element_node).properties;
            while !attribute_node.is_null() {
                if (*attribute_node).ns == eliminated_namespace {
                    (*attribute_node).ns = std::ptr::null_mut();
                }
                attribute_node = (*attribute_node).next;
            }
        }
    };
    clear_single_element(base_node);
    // SAFETY: walking a live subtree.
    let mut current_node = unsafe { (*base_node).children };
    while !current_node.is_null() {
        // SAFETY: a live node of the subtree.
        if unsafe { (*current_node).type_ } == libxml2_sys::XML_ELEMENT_NODE {
            clear_single_element(current_node);
        }
        current_node = find_next_in_tree(current_node, base_node);
    }
}

/// php-src's `dom_eliminate_ns()`.
fn eliminate_namespace(element_node: *mut xmlNode, namespace_pointer: *mut xmlNs) {
    // SAFETY: a declaration of the live element.
    unsafe {
        if !(*namespace_pointer).href.is_null() {
            libxml2_sys::nphp_xml_free((*namespace_pointer).href as *mut c_void);
            (*namespace_pointer).href = std::ptr::null();
        }
        if !(*namespace_pointer).prefix.is_null() {
            libxml2_sys::nphp_xml_free((*namespace_pointer).prefix as *mut c_void);
            (*namespace_pointer).prefix = std::ptr::null();
        }
        let mut current_namespace = (*element_node).nsDef;
        if current_namespace == namespace_pointer {
            (*element_node).nsDef = (*namespace_pointer).next;
        } else {
            while !current_namespace.is_null() {
                if (*current_namespace).next == namespace_pointer {
                    (*current_namespace).next = (*namespace_pointer).next;
                    break;
                }
                current_namespace = (*current_namespace).next;
            }
        }
        (*namespace_pointer).next = std::ptr::null_mut();
        nphp_ext_libxml::set_old_namespace((*element_node).doc, namespace_pointer);
    }
    remove_eliminated_namespace(element_node, namespace_pointer);
}

pub(crate) fn run_element_remove_attribute_ns(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let namespace_text = native_context.read_optional_string_argument(0);
    let local_name = native_context.read_string_argument(1);
    let (this_object, element_node) = read_this_node(native_context)?;
    let is_modern = is_modern_object(&this_object);
    let name_c = make_c_text(local_name.get_byte_slice());
    let uri_c = make_optional_c_text(
        namespace_text
            .as_ref()
            .map(PhpString::get_byte_slice)
            .filter(|uri_bytes| !is_modern || !uri_bytes.is_empty()),
    );
    // SAFETY: plain libxml2 call on a live element.
    let attribute_pointer = unsafe {
        libxml2_sys::xmlHasNsProp(element_node, name_c.as_ptr().cast(), get_c_pointer(&uri_c))
    };
    let namespace_pointer = if is_modern {
        std::ptr::null_mut()
    } else {
        find_namespace_declaration(element_node, local_name.get_byte_slice())
    };
    if !namespace_pointer.is_null() {
        // SAFETY: a live declaration.
        let is_same_uri = unsafe {
            libxml2_sys::xmlStrEqual(get_c_pointer(&uri_c), (*namespace_pointer).href) != 0
        };
        if is_same_uri {
            eliminate_namespace(element_node, namespace_pointer);
            this_object.invalidate_list_cache();
        } else {
            return Ok(PhpValue::Null);
        }
    }
    // SAFETY: a live attribute of the element.
    unsafe {
        if !attribute_pointer.is_null()
            && (*attribute_pointer).type_ != libxml2_sys::XML_ATTRIBUTE_DECL
        {
            let attribute_node = attribute_pointer.cast::<xmlNode>();
            if has_node_object(attribute_node) {
                libxml2_sys::xmlUnlinkNode(attribute_node);
            } else {
                unlink_held_nodes((*attribute_node).children);
                libxml2_sys::xmlUnlinkNode(attribute_node);
                libxml2_sys::xmlFreeProp(attribute_pointer);
            }
            this_object.invalidate_list_cache();
        }
    }
    Ok(PhpValue::Null)
}

pub(crate) fn run_element_get_attribute_node_ns(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let namespace_text = native_context.read_optional_string_argument(0);
    let local_name = native_context.read_string_argument(1);
    let (this_object, element_node) = read_this_node(native_context)?;
    let is_modern = is_modern_object(&this_object);
    let uri_bytes = namespace_text
        .as_ref()
        .map(PhpString::get_byte_slice)
        .filter(|uri_bytes| !is_modern || !uri_bytes.is_empty());
    let name_c = make_c_text(local_name.get_byte_slice());
    let uri_c = make_optional_c_text(uri_bytes);
    // SAFETY: plain libxml2 call on a live element.
    let attribute_pointer = unsafe {
        libxml2_sys::xmlHasNsProp(element_node, name_c.as_ptr().cast(), get_c_pointer(&uri_c))
    };
    if attribute_pointer.is_null() {
        if !is_modern && uri_bytes == Some(XMLNS_NAMESPACE_URI) {
            let namespace_pointer =
                find_namespace_declaration(element_node, local_name.get_byte_slice());
            if !namespace_pointer.is_null() {
                return create_namespace_node(
                    native_context,
                    element_node,
                    namespace_pointer,
                    &this_object,
                );
            }
        }
        return Ok(PhpValue::Null);
    }
    create_node_value(native_context, attribute_pointer.cast(), Some(&this_object))
}

pub(crate) fn run_element_set_id_attribute(native_context: &mut dyn NativeContext) -> NativeResult {
    let attribute_name = native_context.read_string_argument(0);
    let is_id = native_context.read_bool_argument(1);
    let (this_object, element_node) = read_this_node(native_context)?;
    let name_c = make_c_text(attribute_name.get_byte_slice());
    // SAFETY: plain libxml2 call on a live element.
    let attribute_pointer = unsafe {
        libxml2_sys::xmlHasNsProp(element_node, name_c.as_ptr().cast(), std::ptr::null())
    };
    finish_set_id(native_context, &this_object, attribute_pointer, is_id)
}

/// The end of `setIdAttribute()` and `setIdAttributeNS()`.
fn finish_set_id(
    native_context: &mut dyn NativeContext,
    this_object: &DomObject,
    attribute_pointer: *mut xmlAttr,
    is_id: bool,
) -> NativeResult {
    // SAFETY: a live attribute or declaration, when not null.
    if attribute_pointer.is_null()
        || unsafe { (*attribute_pointer).type_ } == libxml2_sys::XML_ATTRIBUTE_DECL
    {
        raise_dom_error(native_context, NOT_FOUND_ERR, this_object.is_strict_error())?;
    } else {
        set_attribute_id(this_object, attribute_pointer, is_id);
    }
    Ok(PhpValue::Null)
}

pub(crate) fn run_element_set_id_attribute_ns(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let namespace_text = native_context.read_optional_string_argument(0);
    let local_name = native_context.read_string_argument(1);
    let is_id = native_context.read_bool_argument(2);
    let (this_object, element_node) = read_this_node(native_context)?;
    let is_modern = is_modern_object(&this_object);
    let name_c = make_c_text(local_name.get_byte_slice());
    let uri_c = make_optional_c_text(
        namespace_text
            .as_ref()
            .map(PhpString::get_byte_slice)
            .filter(|uri_bytes| !is_modern || !uri_bytes.is_empty()),
    );
    // SAFETY: plain libxml2 call on a live element.
    let attribute_pointer = unsafe {
        libxml2_sys::xmlHasNsProp(element_node, name_c.as_ptr().cast(), get_c_pointer(&uri_c))
    };
    finish_set_id(native_context, &this_object, attribute_pointer, is_id)
}

pub(crate) fn run_element_set_id_attribute_node(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let is_id = native_context.read_bool_argument(1);
    let (this_object, element_node) = read_this_node(native_context)?;
    let (_, attribute_node) = read_node_argument(native_context, 0)?;
    // SAFETY: a live attribute.
    if unsafe { (*attribute_node).parent } != element_node {
        raise_dom_error(native_context, NOT_FOUND_ERR, this_object.is_strict_error())?;
    } else {
        set_attribute_id(&this_object, attribute_node.cast(), is_id);
    }
    Ok(PhpValue::Null)
}

pub(crate) fn run_element_toggle_attribute(native_context: &mut dyn NativeContext) -> NativeResult {
    let qualified_name = native_context.read_string_argument(0);
    let force_value = if native_context.get_argument_count() > 1 {
        match native_context.read_argument(1).resolve_reference() {
            PhpValue::Null => None,
            other_value => Some(native_context.convert_to_bool(&other_value)),
        }
    } else {
        None
    };
    let (this_object, element_node) = read_this_node(native_context)?;
    let mut name_bytes = qualified_name.get_byte_slice().to_vec();
    let name_c = make_c_text(&name_bytes);
    // SAFETY: plain libxml2 call.
    if unsafe { libxml2_sys::xmlValidateName(name_c.as_ptr().cast(), 0) } != 0 {
        raise_dom_error(native_context, INVALID_CHARACTER_ERR, true)?;
        return Ok(PhpValue::Null);
    }
    // SAFETY: a live element and its document.
    unsafe {
        let document_pointer = (*element_node).doc;
        let is_modern = is_modern_object(&this_object);
        if !document_pointer.is_null()
            && (*document_pointer).type_ == libxml2_sys::XML_HTML_DOCUMENT_NODE
            && ((!is_modern && (*element_node).ns.is_null())
                || (!(*element_node).ns.is_null()
                    && read_text((*(*element_node).ns).href) == b"http://www.w3.org/1999/xhtml"))
        {
            name_bytes.make_ascii_lowercase();
        }
    }
    let found_node = find_attribute_for(&this_object, element_node, &name_bytes);
    if found_node.is_null() {
        if force_value.unwrap_or(true) && is_modern_object(&this_object) {
            let name_c = make_c_text(&name_bytes);
            // SAFETY: plain libxml2 call on a live element.
            unsafe {
                libxml2_sys::xmlSetNsProp(
                    element_node,
                    std::ptr::null_mut(),
                    name_c.as_ptr().cast(),
                    std::ptr::null(),
                );
            }
            return Ok(PhpValue::Bool(true));
        }
        if force_value.unwrap_or(true) {
            let name_c = make_c_text(&name_bytes);
            let mut prefix_length: c_int = 0;
            // SAFETY: plain libxml2 calls on a live element.
            unsafe {
                let local_pointer =
                    libxml2_sys::xmlSplitQName3(name_c.as_ptr().cast(), &mut prefix_length);
                let prefix_length = prefix_length.max(0) as usize;
                if local_pointer.is_null()
                    || prefix_length != 5
                    || !name_bytes.starts_with(b"xmlns:")
                {
                    create_attribute(element_node, &name_bytes, b"");
                } else {
                    libxml2_sys::xmlNewNs(element_node, c"".as_ptr().cast(), local_pointer);
                }
            }
            return Ok(PhpValue::Bool(true));
        }
        return Ok(PhpValue::Bool(false));
    }
    if !force_value.unwrap_or(false) {
        return Ok(PhpValue::Bool(!remove_attribute(
            &this_object,
            element_node,
            found_node,
        )));
    }
    Ok(PhpValue::Bool(true))
}

/// php-src's `php_dom_adopt_node()` (legacy): moves a node into
/// `new_document`, its objects taking the document's holder.
pub(crate) fn adopt_node_into(
    this_object: &DomObject,
    node_pointer: *mut xmlNode,
    new_document: *mut xmlDoc,
) -> bool {
    // SAFETY: a live node and document.
    unsafe {
        let old_document = (*node_pointer).doc;
        if let Some(old_object) = find_node_object(old_document.cast()) {
            old_object.invalidate_list_cache();
        }
        if old_document != new_document {
            this_object.invalidate_list_cache();
            let adopt_result = libxml2_sys::xmlDOMWrapAdoptNode(
                std::ptr::null_mut(),
                old_document,
                node_pointer,
                new_document,
                std::ptr::null_mut(),
                0,
            );
            if adopt_result != 0 {
                return false;
            }
            transfer_document_holders(node_pointer, this_object);
        } else {
            libxml2_sys::xmlUnlinkNode(node_pointer);
        }
    }
    true
}

/// php-src's `php_dom_transfer_document_ref()`.
fn transfer_document_holders(base_node: *mut xmlNode, this_object: &DomObject) {
    let new_holder = this_object.read_holder();
    let transfer_single_node = |node_pointer: *mut xmlNode| {
        if let Some(node_object) = find_node_object(node_pointer) {
            *node_object.read_payload().document_holder.borrow_mut() = new_holder.clone();
        }
    };
    let transfer_with_attributes = |node_pointer: *mut xmlNode| {
        transfer_single_node(node_pointer);
        // SAFETY: a live node and its attributes.
        unsafe {
            if (*node_pointer).type_ == libxml2_sys::XML_ELEMENT_NODE {
                let mut attribute_node = (*node_pointer).properties;
                while !attribute_node.is_null() {
                    transfer_single_node(attribute_node.cast());
                    let mut child_node = (*attribute_node).children;
                    while !child_node.is_null() {
                        transfer_single_node(child_node);
                        child_node = (*child_node).next;
                    }
                    attribute_node = (*attribute_node).next;
                }
            }
        }
    };
    transfer_with_attributes(base_node);
    // SAFETY: a live subtree.
    let mut current_node = unsafe { (*base_node).children };
    while !current_node.is_null() {
        transfer_with_attributes(current_node);
        current_node = find_next_in_tree(current_node, base_node);
    }
}

/// What [`insert_adjacent`] did.
enum AdjacentResult {
    /// No parent: nothing was inserted (php-src returns NULL).
    NotInserted,
    Inserted,
    /// An unknown position: the error, unless it was only a warning.
    SyntaxFailed(Option<NativeError>),
    AdoptFailed,
    InsertFailed,
}

/// php-src's `dom_insert_adjacent()`.
fn insert_adjacent(
    native_context: &mut dyn NativeContext,
    where_text: &[u8],
    this_node: *mut xmlNode,
    this_object: &DomObject,
    other_node: *mut xmlNode,
) -> Result<AdjacentResult, NativeError> {
    let is_strict = this_object.is_strict_error();
    // SAFETY: live nodes.
    let (parent_node, document_pointer, first_child, next_node) = unsafe {
        (
            (*this_node).parent,
            (*this_node).doc,
            (*this_node).children,
            (*this_node).next,
        )
    };
    let (target_parent, insertion_point) = if where_text.eq_ignore_ascii_case(b"beforebegin") {
        if parent_node.is_null() {
            return Ok(AdjacentResult::NotInserted);
        }
        (parent_node, this_node)
    } else if where_text.eq_ignore_ascii_case(b"afterbegin") {
        (this_node, first_child)
    } else if where_text.eq_ignore_ascii_case(b"beforeend") {
        (this_node, std::ptr::null_mut())
    } else if where_text.eq_ignore_ascii_case(b"afterend") {
        if parent_node.is_null() {
            return Ok(AdjacentResult::NotInserted);
        }
        (parent_node, next_node)
    } else {
        return Ok(AdjacentResult::SyntaxFailed(
            raise_dom_error(native_context, SYNTAX_ERR, is_strict).err(),
        ));
    };
    if !adopt_node_into(this_object, other_node, document_pointer) {
        return Ok(AdjacentResult::AdoptFailed);
    }
    // The adoption may have unlinked `this_node`'s next sibling, which
    // php-src reads afterwards.
    let insertion_point = if where_text.eq_ignore_ascii_case(b"afterend") {
        // SAFETY: a live node.
        unsafe { (*this_node).next }
    } else if where_text.eq_ignore_ascii_case(b"afterbegin") {
        // SAFETY: a live node.
        unsafe { (*this_node).children }
    } else {
        insertion_point
    };
    if !pre_insert_checked(
        native_context,
        is_strict,
        other_node,
        target_parent,
        insertion_point,
    )? {
        return Ok(AdjacentResult::InsertFailed);
    }
    Ok(AdjacentResult::Inserted)
}

/// The position argument: a string, or a `Dom\\AdjacentPosition` case
/// (its value).
pub(crate) fn read_position_argument(native_context: &mut dyn NativeContext) -> PhpString {
    if let PhpValue::Object(position_object) = native_context.read_argument(0).resolve_reference()
        && let Some(PhpValue::String(position_text)) =
            position_object.read_property(&PhpString::from("value"))
    {
        return position_text;
    }
    native_context.read_string_argument(0)
}

pub(crate) fn run_element_insert_adjacent_element(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let where_text = read_position_argument(native_context);
    let (this_object, this_node) = read_this_node(native_context)?;
    let (other_object, other_node) = read_node_argument(native_context, 1)?;
    match insert_adjacent(
        native_context,
        where_text.get_byte_slice(),
        this_node,
        &this_object,
        other_node,
    )? {
        AdjacentResult::NotInserted => Ok(PhpValue::Null),
        AdjacentResult::Inserted => {
            create_node_value(native_context, other_node, Some(&other_object))
        }
        AdjacentResult::SyntaxFailed(Some(native_error)) => Err(native_error),
        AdjacentResult::SyntaxFailed(None)
        | AdjacentResult::AdoptFailed
        | AdjacentResult::InsertFailed => Ok(PhpValue::Null),
    }
}

pub(crate) fn run_element_insert_adjacent_text(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let where_text = read_position_argument(native_context);
    let data_text = native_context.read_string_argument(1);
    let (this_object, this_node) = read_this_node(native_context)?;
    if data_text.get_length() > i32::MAX as usize {
        return Err(native_context.create_argument_error("ValueError", 2, "data", "is too long"));
    }
    let data_bytes = data_text.get_byte_slice();
    // SAFETY: plain libxml2 call.
    let text_node = unsafe {
        libxml2_sys::xmlNewDocTextLen(
            (*this_node).doc,
            crate::dom_object::read_byte_pointer(data_bytes),
            data_bytes.len() as c_int,
        )
    };
    let insert_result = insert_adjacent(
        native_context,
        where_text.get_byte_slice(),
        this_node,
        &this_object,
        text_node,
    )?;
    match insert_result {
        AdjacentResult::NotInserted
        | AdjacentResult::AdoptFailed
        | AdjacentResult::SyntaxFailed(_) => {
            // SAFETY: the text node was made here and nobody holds it.
            unsafe { libxml2_sys::xmlFreeNode(text_node) };
            if let AdjacentResult::SyntaxFailed(Some(native_error)) = insert_result {
                return Err(native_error);
            }
        }
        AdjacentResult::Inserted | AdjacentResult::InsertFailed => {}
    }
    Ok(PhpValue::Null)
}
