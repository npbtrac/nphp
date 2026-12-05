//! The HTML fragment serialization algorithm of the HTML spec, ported
//! from php-src's `html5_serializer.c`, for `Dom\\HTMLDocument::saveHtml()`
//! and the `innerHTML`/`outerHTML` of HTML documents. It walks the tree
//! without recursion.

use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::xmlNode;

use crate::dom_object::{XML_NAMESPACE_URI, XMLNS_NAMESPACE_URI, read_text};
use crate::namespace_map::{
    MATHML_NAMESPACE_URI, SVG_NAMESPACE_URI, XHTML_NAMESPACE_URI, XLINK_NAMESPACE_URI,
    has_namespace_uri, is_html_element,
};

const VOID_NAME_ITEMS: &[&[u8]] = &[
    b"area",
    b"base",
    b"br",
    b"col",
    b"embed",
    b"hr",
    b"img",
    b"input",
    b"link",
    b"meta",
    b"source",
    b"track",
    b"wbr",
    b"basefont",
    b"bgsound",
    b"frame",
    b"keygen",
    b"param",
];

const RAW_TEXT_NAME_ITEMS: &[&[u8]] = &[
    b"style",
    b"script",
    b"xmp",
    b"iframe",
    b"noembed",
    b"noframes",
    b"plaintext",
];

/// php-src's `dom_html5_escape_string()`.
fn escape_html_text(output_bytes: &mut Vec<u8>, content_bytes: &[u8], is_attribute: bool) {
    let mut byte_index = 0;
    while byte_index < content_bytes.len() {
        let content_byte = content_bytes[byte_index];
        match content_byte {
            b'&' => output_bytes.extend_from_slice(b"&amp;"),
            0xC2 if content_bytes.get(byte_index + 1) == Some(&0xA0) => {
                output_bytes.extend_from_slice(b"&nbsp;");
                byte_index += 1;
            }
            b'"' if is_attribute => output_bytes.extend_from_slice(b"&quot;"),
            b'<' if !is_attribute => output_bytes.extend_from_slice(b"&lt;"),
            b'>' if !is_attribute => output_bytes.extend_from_slice(b"&gt;"),
            _ => output_bytes.push(content_byte),
        }
        byte_index += 1;
    }
}

/// php-src's `dom_html5_serializes_as_void()`.
fn serializes_as_void(node_pointer: *const xmlNode) -> bool {
    // SAFETY: a live node.
    is_html_element(node_pointer)
        && VOID_NAME_ITEMS.contains(&read_text(unsafe { (*node_pointer).name }))
}

fn write_tag_name(output_bytes: &mut Vec<u8>, node_pointer: *const xmlNode) {
    // SAFETY: a live element and its namespace.
    unsafe {
        let namespace_pointer = (*node_pointer).ns;
        if !namespace_pointer.is_null()
            && !(*namespace_pointer).prefix.is_null()
            && !(has_namespace_uri(node_pointer, XHTML_NAMESPACE_URI)
                || has_namespace_uri(node_pointer, MATHML_NAMESPACE_URI)
                || has_namespace_uri(node_pointer, SVG_NAMESPACE_URI))
        {
            output_bytes.extend_from_slice(read_text((*namespace_pointer).prefix));
            output_bytes.push(b':');
        }
        output_bytes.extend_from_slice(read_text((*node_pointer).name));
    }
}

fn write_element_start(output_bytes: &mut Vec<u8>, node_pointer: *const xmlNode) {
    output_bytes.push(b'<');
    write_tag_name(output_bytes, node_pointer);
    // SAFETY: walking a live element's attributes.
    unsafe {
        let mut attribute_pointer = (*node_pointer).properties;
        while !attribute_pointer.is_null() {
            output_bytes.push(b' ');
            let attribute_name = read_text((*attribute_pointer).name);
            let namespace_pointer = (*attribute_pointer).ns;
            let attribute_node = attribute_pointer.cast::<xmlNode>().cast_const();
            if namespace_pointer.is_null() {
                output_bytes.extend_from_slice(attribute_name);
            } else if has_namespace_uri(attribute_node, XML_NAMESPACE_URI) {
                output_bytes.extend_from_slice(b"xml:");
                output_bytes.extend_from_slice(attribute_name);
            } else if has_namespace_uri(attribute_node, XMLNS_NAMESPACE_URI) {
                if attribute_name == b"xmlns" {
                    output_bytes.extend_from_slice(b"xmlns");
                } else {
                    output_bytes.extend_from_slice(b"xmlns:");
                    output_bytes.extend_from_slice(attribute_name);
                }
            } else if has_namespace_uri(attribute_node, XLINK_NAMESPACE_URI) {
                output_bytes.extend_from_slice(b"xlink:");
                output_bytes.extend_from_slice(attribute_name);
            } else if (*namespace_pointer).prefix.is_null() {
                output_bytes.extend_from_slice(attribute_name);
            } else {
                output_bytes.extend_from_slice(read_text((*namespace_pointer).prefix));
                output_bytes.push(b':');
                output_bytes.extend_from_slice(attribute_name);
            }
            output_bytes.extend_from_slice(b"=\"");
            let mut child_node = (*attribute_pointer).children;
            while !child_node.is_null() {
                match (*child_node).type_ {
                    libxml2_sys::XML_TEXT_NODE => {
                        escape_html_text(output_bytes, read_text((*child_node).content), true);
                    }
                    libxml2_sys::XML_ENTITY_REF_NODE => {
                        output_bytes.push(b'&');
                        escape_html_text(output_bytes, read_text((*child_node).name), true);
                        output_bytes.push(b';');
                    }
                    _ => {}
                }
                child_node = (*child_node).next;
            }
            output_bytes.push(b'"');
            attribute_pointer = (*attribute_pointer).next;
        }
    }
    output_bytes.push(b'>');
}

fn write_element_end(output_bytes: &mut Vec<u8>, node_pointer: *const xmlNode) {
    if !serializes_as_void(node_pointer) {
        output_bytes.extend_from_slice(b"</");
        write_tag_name(output_bytes, node_pointer);
        output_bytes.push(b'>');
    }
}

fn write_text_node(output_bytes: &mut Vec<u8>, node_pointer: *const xmlNode) {
    // SAFETY: a live node and its parent.
    unsafe {
        if (*node_pointer).content.is_null() {
            return;
        }
        let content_bytes = read_text((*node_pointer).content);
        let parent_node = (*node_pointer).parent;
        if !parent_node.is_null()
            && (*parent_node).type_ == libxml2_sys::XML_ELEMENT_NODE
            && is_html_element(parent_node)
            && RAW_TEXT_NAME_ITEMS.contains(&read_text((*parent_node).name))
        {
            output_bytes.extend_from_slice(content_bytes);
            return;
        }
        escape_html_text(output_bytes, content_bytes, false);
    }
}

/// php-src's `dom_html5_serialize_node()`: `start_node`, its following
/// siblings and their subtrees, up to `bound_node`.
fn serialize_html_nodes(
    output_bytes: &mut Vec<u8>,
    start_node: *const xmlNode,
    bound_node: *const xmlNode,
) {
    let mut node_pointer = start_node;
    // SAFETY: walking a live tree.
    unsafe {
        while !node_pointer.is_null() {
            match (*node_pointer).type_ {
                libxml2_sys::XML_DTD_NODE => {
                    output_bytes.extend_from_slice(b"<!DOCTYPE ");
                    output_bytes.extend_from_slice(read_text((*node_pointer).name));
                    output_bytes.push(b'>');
                }
                libxml2_sys::XML_CDATA_SECTION_NODE | libxml2_sys::XML_TEXT_NODE => {
                    write_text_node(output_bytes, node_pointer);
                }
                libxml2_sys::XML_PI_NODE => {
                    output_bytes.extend_from_slice(b"<?");
                    output_bytes.extend_from_slice(read_text((*node_pointer).name));
                    output_bytes.push(b' ');
                    output_bytes.extend_from_slice(read_text((*node_pointer).content));
                    output_bytes.push(b'>');
                }
                libxml2_sys::XML_COMMENT_NODE => {
                    output_bytes.extend_from_slice(b"<!--");
                    output_bytes.extend_from_slice(read_text((*node_pointer).content));
                    output_bytes.extend_from_slice(b"-->");
                }
                libxml2_sys::XML_ELEMENT_NODE => {
                    write_element_start(output_bytes, node_pointer);
                    let child_node = (*node_pointer).children;
                    if !child_node.is_null() {
                        if !serializes_as_void(node_pointer) {
                            node_pointer = child_node;
                            continue;
                        }
                    } else {
                        write_element_end(output_bytes, node_pointer);
                    }
                }
                libxml2_sys::XML_DOCUMENT_FRAG_NODE => {
                    if !(*node_pointer).children.is_null() {
                        node_pointer = (*node_pointer).children;
                        continue;
                    }
                }
                libxml2_sys::XML_ENTITY_REF_NODE => {
                    output_bytes.push(b'&');
                    output_bytes.extend_from_slice(read_text((*node_pointer).name));
                    output_bytes.push(b';');
                }
                _ => {}
            }
            if !(*node_pointer).next.is_null() {
                node_pointer = (*node_pointer).next;
                continue;
            }
            loop {
                node_pointer = (*node_pointer).parent;
                if node_pointer == bound_node || node_pointer.is_null() {
                    return;
                }
                if (*node_pointer).type_ == libxml2_sys::XML_ELEMENT_NODE {
                    write_element_end(output_bytes, node_pointer);
                }
                if !(*node_pointer).next.is_null() {
                    break;
                }
            }
            node_pointer = (*node_pointer).next;
        }
    }
}

/// php-src's `dom_html5_serialize()`: the markup of a node's children.
pub(crate) fn serialize_html_children(node_pointer: *const xmlNode) -> Vec<u8> {
    let mut output_bytes = Vec::new();
    // SAFETY: a live node.
    unsafe {
        if !matches!(
            (*node_pointer).type_,
            libxml2_sys::XML_ELEMENT_NODE
                | libxml2_sys::XML_DOCUMENT_FRAG_NODE
                | libxml2_sys::XML_DOCUMENT_NODE
                | libxml2_sys::XML_HTML_DOCUMENT_NODE
        ) {
            return output_bytes;
        }
        if (*node_pointer).type_ == libxml2_sys::XML_ELEMENT_NODE
            && serializes_as_void(node_pointer)
        {
            return output_bytes;
        }
        serialize_html_nodes(&mut output_bytes, (*node_pointer).children, node_pointer);
    }
    output_bytes
}

/// php-src's `dom_html5_serialize_outer()`: the markup of a node itself.
pub(crate) fn serialize_html_outer(node_pointer: *mut xmlNode) -> Vec<u8> {
    let mut output_bytes = Vec::new();
    // SAFETY: a live node; its `next` is put back before returning.
    unsafe {
        match (*node_pointer).type_ {
            libxml2_sys::XML_DOCUMENT_NODE
            | libxml2_sys::XML_HTML_DOCUMENT_NODE
            | libxml2_sys::XML_DOCUMENT_FRAG_NODE => {
                let first_child = (*node_pointer).children;
                if !first_child.is_null() {
                    serialize_html_nodes(&mut output_bytes, first_child, node_pointer);
                }
            }
            _ => {
                let old_next = (*node_pointer).next;
                (*node_pointer).next = std::ptr::null_mut();
                serialize_html_nodes(&mut output_bytes, node_pointer, (*node_pointer).parent);
                (*node_pointer).next = old_next;
            }
        }
    }
    output_bytes
}
