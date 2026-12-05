//! `innerHTML`, `outerHTML` and `insertAdjacentHTML()` of the modern
//! elements, ported from php-src's `inner_outer_html_mixin.c` and
//! `element.c`: the HTML serializer and HTML fragment parser for HTML
//! documents, the XML serializer (requiring well-formed output) and the
//! XML fragment parsing algorithm for XML documents.

use std::ffi::{c_char, c_int};

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpString, PhpValue,
};
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlDoc, xmlNode};

use crate::dom_object::{
    DomObject, INVALID_STATE_ERR, NO_MODIFICATION_ALLOWED_ERR, SYNTAX_ERR, XML_NAMESPACE_URI,
    XMLNS_NAMESPACE_URI, create_dom_exception, describe_error_code, read_text, read_this_node,
};
use crate::namespace_map::{XHTML_NAMESPACE_URI, find_html_namespace, has_namespace_uri};
use crate::xml_serializer::{SerializeFailure, serialize_xml_node};

/// php-src's `INVALID_MODIFICATION_ERR`.
const INVALID_MODIFICATION_ERR: i64 = 13;

unsafe extern "C" {
    fn nphp_dom_parser_is_ns_well_formed(parser_context: *mut libxml2_sys::xmlParserCtxt) -> c_int;
}

fn read_element_node(dom_object: &DomObject) -> Result<*mut xmlNode, NativeError> {
    let node_pointer = dom_object.get_node();
    if node_pointer.is_null() {
        return Err(NativeError::create_throw(
            "Error",
            "Couldn't fetch Dom\\Element",
        ));
    }
    Ok(node_pointer)
}

fn create_strict_error(native_context: &mut dyn NativeContext, error_code: i64) -> NativeError {
    create_dom_exception(native_context, error_code, describe_error_code(error_code))
}

/// php-src's `dom_element_html_fragment_serialize()`: the markup of the
/// children of `node_pointer`.
fn serialize_fragment(
    native_context: &mut dyn NativeContext,
    node_pointer: *mut xmlNode,
) -> Result<Vec<u8>, NativeError> {
    // SAFETY: a live node of a live document.
    let is_html = unsafe {
        let document_pointer = (*node_pointer).doc;
        !document_pointer.is_null()
            && (*document_pointer).type_ == libxml2_sys::XML_HTML_DOCUMENT_NODE
    };
    if is_html {
        return Ok(crate::html_serializer::serialize_html_children(
            node_pointer,
        ));
    }
    let mut output_bytes = Vec::new();
    // SAFETY: walking a live node's children.
    let mut child_node = unsafe { (*node_pointer).children };
    while !child_node.is_null() {
        match serialize_xml_node(child_node, 0, false, true, std::ptr::null()) {
            Ok(child_bytes) => output_bytes.extend_from_slice(&child_bytes),
            Err(SerializeFailure::TooDeep) => {
                return Err(NativeError::create_throw(
                    "Error",
                    "Maximum call stack size reached. Infinite recursion?",
                ));
            }
            Err(SerializeFailure::Failed) => {
                return Err(create_dom_exception(
                    native_context,
                    SYNTAX_ERR,
                    "The resulting XML serialization is not well-formed",
                ));
            }
        }
        // SAFETY: a live sibling list.
        child_node = unsafe { (*child_node).next };
    }
    Ok(output_bytes)
}

pub(crate) fn read_inner_html(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let element_node = read_element_node(dom_object)?;
    let output_bytes = serialize_fragment(native_context, element_node)?;
    Ok(PhpValue::String(PhpString::from(output_bytes)))
}

/// php-src's `dom_element_outer_html_read()`: the element serialized as
/// the only child of a temporary fragment.
pub(crate) fn read_outer_html(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let element_node = read_element_node(dom_object)?;
    // SAFETY: the element is linked into a temporary fragment node and
    // its links are put back before returning.
    let serialize_result = unsafe {
        let mut fragment_node: xmlNode = std::mem::zeroed();
        fragment_node.type_ = libxml2_sys::XML_DOCUMENT_FRAG_NODE;
        fragment_node.children = element_node;
        fragment_node.last = element_node;
        fragment_node.doc = (*element_node).doc;
        let old_parent = (*element_node).parent;
        let old_next = (*element_node).next;
        (*element_node).parent = &mut fragment_node;
        (*element_node).next = std::ptr::null_mut();
        let serialize_result = serialize_fragment(native_context, &mut fragment_node);
        (*element_node).parent = old_parent;
        (*element_node).next = old_next;
        serialize_result
    };
    Ok(PhpValue::String(PhpString::from(serialize_result?)))
}

/// php-src's `dom_locate_a_namespace()` for an element: the namespace
/// `prefix_bytes` (`None`: the default namespace) means there.
pub(crate) fn locate_element_namespace(
    mut element_node: *const xmlNode,
    prefix_bytes: Option<&[u8]>,
) -> Option<Vec<u8>> {
    if let Some(prefix_bytes) = prefix_bytes {
        if prefix_bytes.eq_ignore_ascii_case(b"xml") {
            return Some(XML_NAMESPACE_URI.to_vec());
        }
        if prefix_bytes.eq_ignore_ascii_case(b"xmlns") {
            return Some(XMLNS_NAMESPACE_URI.to_vec());
        }
    }
    // SAFETY: walking live ancestors.
    unsafe {
        loop {
            let namespace_pointer = (*element_node).ns;
            if !namespace_pointer.is_null() {
                let namespace_prefix = (*namespace_pointer).prefix;
                let is_same_prefix = match prefix_bytes {
                    Some(prefix_bytes) => {
                        !namespace_prefix.is_null() && read_text(namespace_prefix) == prefix_bytes
                    }
                    None => namespace_prefix.is_null(),
                };
                if is_same_prefix {
                    return Some(read_text((*namespace_pointer).href).to_vec());
                }
            }
            let mut attribute_pointer = (*element_node).properties;
            while !attribute_pointer.is_null() {
                let attribute_namespace = (*attribute_pointer).ns;
                if !attribute_namespace.is_null()
                    && read_text((*attribute_namespace).href) == XMLNS_NAMESPACE_URI
                {
                    let attribute_prefix = (*attribute_namespace).prefix;
                    let attribute_name = read_text((*attribute_pointer).name);
                    let is_match = match prefix_bytes {
                        Some(prefix_bytes) => {
                            read_text(attribute_prefix) == b"xmlns"
                                && attribute_name == prefix_bytes
                        }
                        None => attribute_prefix.is_null() && attribute_name == b"xmlns",
                    };
                    if is_match {
                        let value_child = (*attribute_pointer).children;
                        if !value_child.is_null() && !read_text((*value_child).content).is_empty() {
                            return Some(read_text((*value_child).content).to_vec());
                        }
                        return None;
                    }
                }
                attribute_pointer = (*attribute_pointer).next;
            }
            let parent_node = (*element_node).parent;
            if parent_node.is_null() || (*parent_node).type_ != libxml2_sys::XML_ELEMENT_NODE {
                return None;
            }
            element_node = parent_node;
        }
    }
}

/// php-src's `php_dom_get_in_scope_ns(..., true)`: the prefixed
/// namespaces the `xmlns:` attributes of an element and its ancestors
/// declare, nearest first, one per prefix.
pub(crate) fn collect_in_scope_namespaces(
    mut node_pointer: *const xmlNode,
    includes_elements: bool,
) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut namespace_items: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    let mut add_namespace = |prefix_bytes: &[u8], uri_bytes: &[u8]| {
        if !namespace_items
            .iter()
            .any(|(known_prefix, _)| known_prefix == prefix_bytes)
        {
            namespace_items.push((prefix_bytes.to_vec(), uri_bytes.to_vec()));
        }
    };
    // SAFETY: walking live ancestors.
    unsafe {
        while !node_pointer.is_null() {
            if (*node_pointer).type_ == libxml2_sys::XML_ELEMENT_NODE {
                let namespace_pointer = (*node_pointer).ns;
                if includes_elements
                    && !namespace_pointer.is_null()
                    && !(*namespace_pointer).prefix.is_null()
                {
                    add_namespace(
                        read_text((*namespace_pointer).prefix),
                        read_text((*namespace_pointer).href),
                    );
                }
                let mut attribute_pointer = (*node_pointer).properties;
                while !attribute_pointer.is_null() {
                    let attribute_namespace = (*attribute_pointer).ns;
                    let value_child = (*attribute_pointer).children;
                    if !attribute_namespace.is_null()
                        && !(*attribute_namespace).prefix.is_null()
                        && read_text((*attribute_namespace).href) == XMLNS_NAMESPACE_URI
                        && !value_child.is_null()
                        && !(*value_child).content.is_null()
                    {
                        add_namespace(
                            read_text((*attribute_pointer).name),
                            read_text((*value_child).content),
                        );
                    }
                    attribute_pointer = (*attribute_pointer).next;
                }
            }
            node_pointer = (*node_pointer).parent;
        }
    }
    namespace_items
}

/// The tag name of the context element, as the XML wrapper writes it.
fn make_context_tag_name(context_node: *const xmlNode) -> Vec<u8> {
    let mut tag_name = Vec::new();
    // SAFETY: a live element and its namespace.
    unsafe {
        let namespace_pointer = (*context_node).ns;
        if !namespace_pointer.is_null() && !(*namespace_pointer).prefix.is_null() {
            tag_name.extend_from_slice(read_text((*namespace_pointer).prefix));
            tag_name.push(b':');
        }
        tag_name.extend_from_slice(read_text((*context_node).name));
    }
    tag_name
}

/// php-src's `dom_xml_fragment_parsing_algorithm()`: `input_bytes`
/// parsed inside a copy of the context element's start tag with the
/// namespaces in scope; the children, in a new fragment.
fn parse_xml_fragment(
    native_context: &mut dyn NativeContext,
    context_node: *mut xmlNode,
    input_bytes: &[u8],
) -> Result<*mut xmlNode, NativeError> {
    let tag_name = make_context_tag_name(context_node);
    let mut wrapped_bytes = Vec::with_capacity(input_bytes.len() + 64);
    wrapped_bytes.push(b'<');
    wrapped_bytes.extend_from_slice(&tag_name);
    for (prefix_bytes, uri_bytes) in collect_in_scope_namespaces(context_node, false) {
        wrapped_bytes.extend_from_slice(b" xmlns:");
        wrapped_bytes.extend_from_slice(&prefix_bytes);
        wrapped_bytes.extend_from_slice(b"=\"");
        wrapped_bytes.extend_from_slice(&uri_bytes);
        wrapped_bytes.push(b'"');
    }
    if let Some(default_namespace) = locate_element_namespace(context_node, None) {
        wrapped_bytes.extend_from_slice(b" xmlns=\"");
        wrapped_bytes.extend_from_slice(&default_namespace);
        wrapped_bytes.push(b'"');
    }
    wrapped_bytes.push(b'>');
    let content_start = wrapped_bytes.len();
    wrapped_bytes.extend_from_slice(input_bytes);
    let content_end = wrapped_bytes.len();
    let mut closing_bytes = b"</".to_vec();
    closing_bytes.extend_from_slice(&tag_name);
    closing_bytes.push(b'>');
    // SAFETY: plain libxml2 push parser calls; the context and the
    // temporary document are freed here.
    unsafe {
        let parser_context = libxml2_sys::xmlCreatePushParserCtxt(
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
            0,
            std::ptr::null(),
        );
        if parser_context.is_null() {
            return Err(create_strict_error(native_context, INVALID_STATE_ERR));
        }
        libxml2_sys::nphp_parser_sanitize_options(parser_context);
        libxml2_sys::xmlCtxtUseOptions(
            parser_context,
            crate::modern_document::XML_PARSE_IGNORE_ENC
                | libxml2_sys::XML_PARSE_NOERROR
                | libxml2_sys::XML_PARSE_NOWARNING
                | libxml2_sys::XML_PARSE_NODICT,
        );
        let encoding_handler = libxml2_sys::xmlFindCharEncodingHandler(c"UTF-8".as_ptr());
        libxml2_sys::xmlSwitchToEncoding(parser_context, encoding_handler);
        let push_chunk = |chunk_bytes: &[u8], is_last: bool| {
            // Chunks of at most i32::MAX bytes.
            for piece_bytes in chunk_bytes.chunks(i32::MAX as usize) {
                libxml2_sys::xmlParseChunk(
                    parser_context,
                    piece_bytes.as_ptr().cast::<c_char>(),
                    piece_bytes.len() as c_int,
                    0,
                );
            }
            if is_last {
                libxml2_sys::xmlParseChunk(parser_context, std::ptr::null(), 0, 1);
            }
        };
        push_chunk(&wrapped_bytes[..content_start], false);
        push_chunk(&wrapped_bytes[content_start..content_end], false);
        push_chunk(&closing_bytes, true);
        let is_well_formed = nphp_dom_parser_is_ns_well_formed(parser_context) != 0;
        let parsed_document = libxml2_sys::nphp_parser_take_document(parser_context);
        libxml2_sys::xmlFreeParserCtxt(parser_context);
        let malformed_error = |native_context: &mut dyn NativeContext| {
            create_dom_exception(
                native_context,
                SYNTAX_ERR,
                "XML fragment is not well-formed",
            )
        };
        if !is_well_formed {
            if !parsed_document.is_null() {
                libxml2_sys::xmlFreeDoc(parsed_document);
            }
            return Err(malformed_error(native_context));
        }
        if parsed_document.is_null() {
            return Ok(std::ptr::null_mut());
        }
        let document_element = (*parsed_document).children;
        if document_element.is_null() || !(*document_element).next.is_null() {
            libxml2_sys::xmlFreeDoc(parsed_document);
            return Err(malformed_error(native_context));
        }
        let target_document = (*context_node).doc;
        let fragment_node = libxml2_sys::xmlNewDocFragment(target_document);
        if !fragment_node.is_null() {
            let first_child = (*document_element).children;
            libxml2_sys::xmlSetTreeDoc(document_element, target_document);
            // The children keep pointing at the wrapper's declarations,
            // which move to the target document with the others.
            crate::namespace_map::mark_attribute_list(target_document, document_element);
            crate::namespace_map::mark_subtree_namespaces(target_document, document_element);
            libxml2_sys::xmlAddChildList(fragment_node, first_child);
            (*document_element).children = std::ptr::null_mut();
            (*document_element).last = std::ptr::null_mut();
        }
        libxml2_sys::xmlFreeDoc(parsed_document);
        Ok(fragment_node)
    }
}

/// php-src's `dom_parse_fragment()`: the fragment parsing algorithm of
/// the context's document kind.
pub(crate) fn parse_fragment(
    native_context: &mut dyn NativeContext,
    context_node: *mut xmlNode,
    input_bytes: &[u8],
) -> Result<*mut xmlNode, NativeError> {
    // SAFETY: a live node.
    let document_pointer: *mut xmlDoc = unsafe { (*context_node).doc };
    // SAFETY: a live document.
    if unsafe { (*document_pointer).type_ } == libxml2_sys::XML_DOCUMENT_NODE {
        return parse_xml_fragment(native_context, context_node, input_bytes);
    }
    let fragment_node = crate::html_parser::parse_html_fragment(context_node, input_bytes);
    if fragment_node.is_null() {
        return Err(create_strict_error(native_context, INVALID_STATE_ERR));
    }
    Ok(fragment_node)
}

/// Inserts a parsed fragment, freeing it if that failed.
fn insert_parsed_fragment(
    native_context: &mut dyn NativeContext,
    fragment_node: *mut xmlNode,
    parent_node: *mut xmlNode,
    insertion_point: *mut xmlNode,
) -> Result<bool, NativeError> {
    if fragment_node.is_null() {
        return Ok(false);
    }
    crate::tree_edit::pre_insert_checked(
        native_context,
        true,
        fragment_node,
        parent_node,
        insertion_point,
    )
}

/// php-src's `dom_element_inner_html_write()`.
pub(crate) fn write_inner_html(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    let context_node = read_element_node(dom_object)?;
    let PhpValue::String(input_text) = new_value else {
        return Ok(());
    };
    let fragment_node = parse_fragment(native_context, context_node, input_text.get_byte_slice())?;
    dom_object.invalidate_list_cache();
    crate::tree_edit::remove_all_children(context_node);
    insert_parsed_fragment(
        native_context,
        fragment_node,
        context_node,
        std::ptr::null_mut(),
    )?;
    Ok(())
}

/// php-src's `dom_element_outer_html_write()`.
pub(crate) fn write_outer_html(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    let this_node = read_element_node(dom_object)?;
    let PhpValue::String(input_text) = new_value else {
        return Ok(());
    };
    // SAFETY: a live node and its parent.
    unsafe {
        let mut parent_node = (*this_node).parent;
        if parent_node.is_null() {
            return Ok(());
        }
        let parent_type = (*parent_node).type_;
        if parent_type == libxml2_sys::XML_DOCUMENT_NODE
            || parent_type == libxml2_sys::XML_HTML_DOCUMENT_NODE
        {
            return Err(create_strict_error(
                native_context,
                INVALID_MODIFICATION_ERR,
            ));
        }
        let mut created_parent = std::ptr::null_mut();
        if parent_type == libxml2_sys::XML_DOCUMENT_FRAG_NODE {
            let document_pointer = (*parent_node).doc;
            created_parent = libxml2_sys::xmlNewDocNode(
                document_pointer,
                find_html_namespace(document_pointer),
                c"body".as_ptr().cast(),
                std::ptr::null(),
            );
            if created_parent.is_null() {
                return Err(create_strict_error(native_context, INVALID_STATE_ERR));
            }
            parent_node = created_parent;
        }
        let fragment_result =
            parse_fragment(native_context, parent_node, input_text.get_byte_slice());
        let fragment_node = match fragment_result {
            Ok(fragment_node) => fragment_node,
            Err(native_error) => {
                if !created_parent.is_null() {
                    libxml2_sys::xmlFreeNode(created_parent);
                }
                return Err(native_error);
            }
        };
        dom_object.invalidate_list_cache();
        let insert_result = insert_parsed_fragment(
            native_context,
            fragment_node,
            (*this_node).parent,
            this_node,
        );
        if !created_parent.is_null() {
            libxml2_sys::xmlFreeNode(created_parent);
        }
        if insert_result? {
            libxml2_sys::xmlUnlinkNode(this_node);
        }
    }
    Ok(())
}

/// `Dom\\Element::insertAdjacentHTML()` (php-src's
/// `dom_element_insert_adjacent_html()`).
pub(crate) fn run_element_insert_adjacent_html(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let position_name = crate::element::read_position_argument(native_context)
        .get_byte_slice()
        .to_vec();
    let input_text = native_context.read_string_argument(1);
    let (this_object, this_node) = read_this_node(native_context)?;
    // SAFETY: a live node and its parent.
    unsafe {
        let is_outside = position_name == b"beforebegin" || position_name == b"afterend";
        let mut context_node = this_node;
        let mut created_context = std::ptr::null_mut();
        if is_outside {
            context_node = (*this_node).parent;
            if context_node.is_null()
                || (*context_node).type_ == libxml2_sys::XML_DOCUMENT_NODE
                || (*context_node).type_ == libxml2_sys::XML_HTML_DOCUMENT_NODE
            {
                return Err(create_strict_error(
                    native_context,
                    NO_MODIFICATION_ALLOWED_ERR,
                ));
            }
        }
        let document_pointer = (*this_node).doc;
        if (*context_node).type_ != libxml2_sys::XML_ELEMENT_NODE
            || ((*document_pointer).type_ == libxml2_sys::XML_HTML_DOCUMENT_NODE
                && read_text((*context_node).name) == b"html"
                && has_namespace_uri(context_node, XHTML_NAMESPACE_URI))
        {
            created_context = libxml2_sys::xmlNewDocNode(
                document_pointer,
                find_html_namespace(document_pointer),
                c"body".as_ptr().cast(),
                std::ptr::null(),
            );
            if created_context.is_null() {
                return Err(create_strict_error(native_context, INVALID_STATE_ERR));
            }
            context_node = created_context;
        }
        let fragment_result =
            parse_fragment(native_context, context_node, input_text.get_byte_slice());
        if !created_context.is_null() {
            libxml2_sys::xmlFreeNode(created_context);
        }
        let fragment_node = fragment_result?;
        this_object.invalidate_list_cache();
        let (parent_node, insertion_point) = match position_name.as_slice() {
            b"beforebegin" => ((*this_node).parent, this_node),
            b"afterbegin" => (this_node, (*this_node).children),
            b"beforeend" => (this_node, std::ptr::null_mut()),
            _ => ((*this_node).parent, (*this_node).next),
        };
        insert_parsed_fragment(native_context, fragment_node, parent_node, insertion_point)?;
    }
    Ok(PhpValue::Null)
}
