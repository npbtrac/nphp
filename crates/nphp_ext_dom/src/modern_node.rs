//! The methods of the modern DOM (`Dom\\Node`, `Dom\\Element`,
//! `Dom\\Attr`, `Dom\\Document`) whose behaviour differs from the classic
//! DOM's beyond a small switch, ported from php-src's `node.c`,
//! `element.c` and `document.c`: namespace lookups, namespace info,
//! renaming and importing.

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpString, PhpValue,
};
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlDoc, xmlNode};

use crate::document::read_this_document;
use crate::dom_object::{
    DomObject, INVALID_STATE_ERR, NOT_SUPPORTED_ERR, XMLNS_NAMESPACE_URI, create_dom_exception,
    create_node_value, describe_error_code, make_c_text, read_node_argument, read_text,
    read_this_node,
};
use crate::namespace_map::{XHTML_NAMESPACE_URI, find_mapped_namespace, is_html_element};

/// php-src's `INVALID_MODIFICATION_ERR`.
const INVALID_MODIFICATION_ERR: i64 = 13;

fn create_strict_error(native_context: &mut dyn NativeContext, error_code: i64) -> NativeError {
    create_dom_exception(native_context, error_code, describe_error_code(error_code))
}

/// php-src's `dom_locate_a_namespace()`: the namespace `prefix_bytes`
/// (`None`: the default namespace) means at a node.
pub(crate) fn locate_namespace(
    node_pointer: *const xmlNode,
    prefix_bytes: Option<&[u8]>,
) -> Option<Vec<u8>> {
    // SAFETY: a live node and its relatives.
    unsafe {
        let element_node = match (*node_pointer).type_ {
            libxml2_sys::XML_ELEMENT_NODE => node_pointer,
            libxml2_sys::XML_DOCUMENT_NODE | libxml2_sys::XML_HTML_DOCUMENT_NODE => {
                let root_node = libxml2_sys::xmlDocGetRootElement(node_pointer.cast_mut().cast());
                if root_node.is_null() {
                    return None;
                }
                root_node
            }
            libxml2_sys::XML_DTD_NODE | libxml2_sys::XML_DOCUMENT_FRAG_NODE => return None,
            _ => {
                let parent_node = (*node_pointer).parent;
                if parent_node.is_null() || (*parent_node).type_ != libxml2_sys::XML_ELEMENT_NODE {
                    return None;
                }
                parent_node
            }
        };
        crate::inner_html::locate_element_namespace(element_node, prefix_bytes)
    }
}

/// php-src's `dom_locate_a_namespace_prefix()`.
fn locate_namespace_prefix(mut element_node: *const xmlNode, uri_bytes: &[u8]) -> Option<Vec<u8>> {
    // SAFETY: walking live ancestors.
    unsafe {
        while !element_node.is_null() && (*element_node).type_ == libxml2_sys::XML_ELEMENT_NODE {
            let namespace_pointer = (*element_node).ns;
            if !namespace_pointer.is_null()
                && !(*namespace_pointer).prefix.is_null()
                && read_text((*namespace_pointer).href) == uri_bytes
            {
                return Some(read_text((*namespace_pointer).prefix).to_vec());
            }
            let mut attribute_pointer = (*element_node).properties;
            while !attribute_pointer.is_null() {
                let attribute_namespace = (*attribute_pointer).ns;
                let value_child = (*attribute_pointer).children;
                if !attribute_namespace.is_null()
                    && !value_child.is_null()
                    && read_text((*attribute_namespace).prefix) == b"xmlns"
                    && read_text((*value_child).content) == uri_bytes
                {
                    return Some(read_text((*attribute_pointer).name).to_vec());
                }
                attribute_pointer = (*attribute_pointer).next;
            }
            element_node = (*element_node).parent;
        }
    }
    None
}

fn make_optional_string(text_bytes: Option<Vec<u8>>) -> PhpValue {
    match text_bytes {
        Some(text_bytes) => PhpValue::String(PhpString::from(text_bytes)),
        None => PhpValue::Null,
    }
}

/// `Dom\\Node::lookupPrefix()`.
pub(crate) fn run_modern_lookup_prefix(native_context: &mut dyn NativeContext) -> NativeResult {
    let uri_text = native_context.read_optional_string_argument(0);
    let (_, node_pointer) = read_this_node(native_context)?;
    let Some(uri_text) = uri_text.filter(|uri_text| !uri_text.get_byte_slice().is_empty()) else {
        return Ok(PhpValue::Null);
    };
    // SAFETY: a live node.
    let lookup_node = unsafe {
        match (*node_pointer).type_ {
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
        }
    };
    if lookup_node.is_null() {
        return Ok(PhpValue::Null);
    }
    Ok(make_optional_string(locate_namespace_prefix(
        lookup_node,
        uri_text.get_byte_slice(),
    )))
}

/// `Dom\\Node::lookupNamespaceURI()`.
pub(crate) fn run_modern_lookup_namespace_uri(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let prefix_text = native_context.read_optional_string_argument(0);
    let (_, node_pointer) = read_this_node(native_context)?;
    let prefix_bytes = prefix_text
        .as_ref()
        .map(PhpString::get_byte_slice)
        .filter(|prefix_bytes| !prefix_bytes.is_empty());
    Ok(make_optional_string(locate_namespace(
        node_pointer,
        prefix_bytes,
    )))
}

/// `Dom\\Node::isDefaultNamespace()`.
pub(crate) fn run_modern_is_default_namespace(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let uri_text = native_context.read_optional_string_argument(0);
    let (_, node_pointer) = read_this_node(native_context)?;
    let uri_bytes = uri_text
        .as_ref()
        .map(PhpString::get_byte_slice)
        .filter(|uri_bytes| !uri_bytes.is_empty());
    let found_uri = locate_namespace(node_pointer, None);
    Ok(PhpValue::Bool(found_uri.as_deref() == uri_bytes))
}

/// php-src's `dom_element_get_in_scope_namespace_info()`: appends a
/// `Dom\\NamespaceInfo` per namespace in scope at an element.
fn append_namespace_info(
    native_context: &mut dyn NativeContext,
    result_array: &mut PhpArray,
    element_node: *mut xmlNode,
    this_object: &DomObject,
) -> Result<(), NativeError> {
    // (prefix, URI) by prefix ("" for the default), first seen wins.
    let mut prefix_items: Vec<(Vec<u8>, Option<Vec<u8>>)> = Vec::new();
    // SAFETY: walking live ancestors and their attributes.
    unsafe {
        let mut current_node: *const xmlNode = element_node;
        while !current_node.is_null() {
            if (*current_node).type_ == libxml2_sys::XML_ELEMENT_NODE {
                let mut last_attribute = (*current_node).properties;
                while !last_attribute.is_null() && !(*last_attribute).next.is_null() {
                    last_attribute = (*last_attribute).next;
                }
                let mut attribute_pointer = last_attribute;
                while !attribute_pointer.is_null() {
                    let attribute_namespace = (*attribute_pointer).ns;
                    let value_child = (*attribute_pointer).children;
                    if !attribute_namespace.is_null()
                        && read_text((*attribute_namespace).href) == XMLNS_NAMESPACE_URI
                        && !value_child.is_null()
                        && !(*value_child).content.is_null()
                    {
                        let prefix_key = if (*attribute_namespace).prefix.is_null() {
                            Vec::new()
                        } else {
                            read_text((*attribute_pointer).name).to_vec()
                        };
                        if !prefix_items
                            .iter()
                            .any(|(known_prefix, _)| *known_prefix == prefix_key)
                        {
                            let uri_bytes = read_text((*value_child).content);
                            prefix_items.push((
                                prefix_key,
                                (!uri_bytes.is_empty()).then(|| uri_bytes.to_vec()),
                            ));
                        }
                    }
                    attribute_pointer = (*attribute_pointer).prev;
                }
            }
            current_node = (*current_node).parent;
        }
    }
    for (prefix_bytes, uri_bytes) in prefix_items.into_iter().rev() {
        if prefix_bytes.is_empty() && uri_bytes.is_none() {
            continue;
        }
        let info_object = native_context.create_bare_object("Dom\\NamespaceInfo")?;
        let prefix_value = if prefix_bytes.is_empty() {
            PhpValue::Null
        } else {
            PhpValue::String(PhpString::from(prefix_bytes))
        };
        let element_value = create_node_value(native_context, element_node, Some(this_object))?;
        for (property_name, property_value) in [
            (b"prefix".as_slice(), prefix_value),
            (b"namespaceURI".as_slice(), make_optional_string(uri_bytes)),
            (b"element".as_slice(), element_value),
        ] {
            native_context
                .get_engine_inspector()
                .write_scoped_property(
                    &info_object,
                    b"Dom\\NamespaceInfo",
                    property_name,
                    property_value,
                    true,
                )?;
        }
        let _ = result_array.push_value(PhpValue::Object(info_object));
    }
    Ok(())
}

/// `Dom\\Element::getInScopeNamespaces()`.
pub(crate) fn run_element_get_in_scope_namespaces(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let (this_object, element_node) = read_this_node(native_context)?;
    let mut result_array = PhpArray::create_empty();
    append_namespace_info(
        native_context,
        &mut result_array,
        element_node,
        &this_object,
    )?;
    Ok(PhpValue::Array(result_array))
}

/// `Dom\\Element::getDescendantNamespaces()`.
pub(crate) fn run_element_get_descendant_namespaces(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let (this_object, element_node) = read_this_node(native_context)?;
    let mut result_array = PhpArray::create_empty();
    append_namespace_info(
        native_context,
        &mut result_array,
        element_node,
        &this_object,
    )?;
    // SAFETY: walking a live subtree.
    let mut current_node = unsafe { (*element_node).children };
    while !current_node.is_null() {
        // SAFETY: a live node of the subtree.
        if unsafe { (*current_node).type_ } == libxml2_sys::XML_ELEMENT_NODE {
            append_namespace_info(
                native_context,
                &mut result_array,
                current_node,
                &this_object,
            )?;
        }
        current_node = crate::tree_edit::find_next_in_tree(current_node, element_node);
    }
    Ok(PhpValue::Array(result_array))
}

/// `Dom\\Element::rename()` and `Dom\\Attr::rename()`.
pub(crate) fn run_node_rename(native_context: &mut dyn NativeContext) -> NativeResult {
    let namespace_text = native_context.read_optional_string_argument(0);
    let qualified_name = native_context.read_string_argument(1);
    let (this_object, node_pointer) = read_this_node(native_context)?;
    let uri_bytes = namespace_text
        .as_ref()
        .map_or(b"".as_slice(), PhpString::get_byte_slice);
    let (local_name, prefix_bytes) = match crate::modern_document::validate_and_extract(
        uri_bytes,
        qualified_name.get_byte_slice(),
    ) {
        Ok(name_parts) => name_parts,
        Err(error_code) => return Err(create_strict_error(native_context, error_code)),
    };
    // SAFETY: a live node.
    unsafe {
        if (*node_pointer).type_ == libxml2_sys::XML_ATTRIBUTE_NODE {
            let parent_node = (*node_pointer).parent;
            if !parent_node.is_null() {
                let local_c = make_c_text(&local_name);
                let uri_c = (!uri_bytes.is_empty()).then(|| make_c_text(uri_bytes));
                let existing_attribute = libxml2_sys::xmlHasNsProp(
                    parent_node,
                    local_c.as_ptr().cast(),
                    uri_c
                        .as_ref()
                        .map_or(std::ptr::null(), |uri_c| uri_c.as_ptr().cast()),
                );
                if !existing_attribute.is_null() && existing_attribute.cast() != node_pointer {
                    return Err(create_dom_exception(
                        native_context,
                        INVALID_MODIFICATION_ERR,
                        "An attribute with the given name in the given namespace already exists",
                    ));
                }
            }
        } else {
            let is_html_now = is_html_element(node_pointer);
            let will_be_html = namespace_text.as_ref().is_some_and(|namespace_text| {
                namespace_text.get_byte_slice() == XHTML_NAMESPACE_URI
            });
            if is_html_now != will_be_html {
                let error_message = if is_html_now {
                    "It is not possible to move an element out of the HTML namespace because the HTML namespace is tied to the HTMLElement class"
                } else {
                    "It is not possible to move an element into the HTML namespace because the HTML namespace is tied to the HTMLElement class"
                };
                return Err(create_dom_exception(
                    native_context,
                    INVALID_MODIFICATION_ERR,
                    error_message,
                ));
            }
            if is_html_now
                && read_text((*node_pointer).name) == b"template"
                && local_name != b"template"
            {
                return Err(create_dom_exception(
                    native_context,
                    INVALID_MODIFICATION_ERR,
                    "It is not possible to rename the template element because it hosts a document fragment",
                ));
            }
        }
        this_object.invalidate_list_cache();
        let document_pointer = (*node_pointer).doc;
        (*node_pointer).ns =
            find_mapped_namespace(document_pointer, prefix_bytes.as_deref(), Some(uri_bytes));
        replace_node_name(node_pointer, document_pointer, &local_name);
    }
    Ok(PhpValue::Null)
}

/// Gives a node a new name, from the document's dictionary when it has
/// one, freeing the old name unless the dictionary owns it.
fn replace_node_name(node_pointer: *mut xmlNode, document_pointer: *mut xmlDoc, name_bytes: &[u8]) {
    let name_c = make_c_text(name_bytes);
    // SAFETY: a live node; its name is either the dictionary's or its own.
    unsafe {
        let dictionary_pointer = if document_pointer.is_null() {
            std::ptr::null_mut()
        } else {
            (*document_pointer).dict
        };
        let old_name = (*node_pointer).name;
        let is_dictionary_name = !dictionary_pointer.is_null()
            && libxml2_sys::xmlDictOwns(dictionary_pointer, old_name) == 1;
        let new_name = if dictionary_pointer.is_null() {
            std::ptr::null()
        } else {
            libxml2_sys::xmlDictLookup(dictionary_pointer, name_c.as_ptr().cast(), -1)
        };
        (*node_pointer).name = if new_name.is_null() {
            libxml2_sys::xmlStrdup(name_c.as_ptr().cast())
        } else {
            new_name
        };
        if !is_dictionary_name && !old_name.is_null() {
            libxml2_sys::nphp_xml_free(old_name.cast_mut().cast());
        }
    }
}

/// `Dom\\Document::importNode()` and `importLegacyNode()` (php-src's
/// `dom_modern_document_import_node()`).
pub(crate) fn run_modern_import_node(native_context: &mut dyn NativeContext) -> NativeResult {
    let is_recursive = native_context.is_argument_passed(1) && native_context.read_bool_argument(1);
    let (this_object, document_pointer) = read_this_document(native_context)?;
    let (_, node_pointer) = read_node_argument(native_context, 0)?;
    // SAFETY: live nodes.
    unsafe {
        let node_type = (*node_pointer).type_;
        if node_type == libxml2_sys::XML_HTML_DOCUMENT_NODE
            || node_type == libxml2_sys::XML_DOCUMENT_NODE
        {
            return Err(create_strict_error(native_context, NOT_SUPPORTED_ERR));
        }
        let imported_node = if (*node_pointer).doc == document_pointer {
            node_pointer
        } else {
            let cloned_node =
                crate::modern_tree::clone_modern_node(node_pointer, document_pointer, is_recursive);
            if cloned_node.is_null() {
                return Err(create_strict_error(native_context, INVALID_STATE_ERR));
            }
            cloned_node
        };
        create_node_value(native_context, imported_node, Some(&this_object))
    }
}
