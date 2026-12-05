//! HTML5 parsing for `Dom\\HTMLDocument` and the HTML fragment parsing
//! algorithm: lexbor parses, and its tree is copied into libxml2 nodes,
//! ported from php-src's `html5_parser.c` (the lexbor to libxml2
//! bridge) and the parsing parts of `html_document.c`.
//!
//! One difference: a `template` element's contents become its children
//! (php-src 8.5 keeps them in a separate fragment).

use std::ffi::{CStr, c_char, c_int, c_void};

use nphp_ext_api::NativeContext;
use nphp_lexbor_sys as lexbor_sys;
use nphp_lexbor_sys::lxb_dom_node_t;
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlDoc, xmlNode, xmlNs};

use crate::dom_object::{XML_NAMESPACE_URI, XMLNS_NAMESPACE_URI, make_c_text, read_byte_pointer};
use crate::namespace_map::{
    MATHML_NAMESPACE_URI, SVG_NAMESPACE_URI, XLINK_NAMESPACE_URI, find_html_namespace,
    find_mapped_namespace,
};

/// What parsing a whole document gives.
pub(crate) struct ParsedHtml {
    pub document_pointer: *mut xmlDoc,
    /// The encoding the input was read in (lexbor's name).
    pub encoding_name: Vec<u8>,
    pub has_explicit_html_tag: bool,
    pub has_explicit_head_tag: bool,
    pub has_explicit_body_tag: bool,
    pub quirks_mode: i32,
}

/// One parse error, reported after the parse.
struct ParseErrorItem {
    message_text: String,
}

unsafe extern "C" fn collect_parse_error(
    error_context: *mut c_void,
    message_text: *const c_char,
    _line_number: usize,
    _column_number: usize,
) {
    // SAFETY: the context is the error list `parse_html_document()` passes
    // and the message a NUL-terminated string.
    unsafe {
        let error_items = &mut *error_context.cast::<Vec<ParseErrorItem>>();
        error_items.push(ParseErrorItem {
            message_text: CStr::from_ptr(message_text).to_string_lossy().into_owned(),
        });
    }
}

/// php-src's `php_dom_create_html_doc()`.
pub(crate) fn create_html_document() -> *mut xmlDoc {
    // SAFETY: a plain libxml2 constructor.
    unsafe { libxml2_sys::htmlNewDocNoDtD(std::ptr::null(), std::ptr::null()) }
}

/// Parses an HTML document (php-src's `Dom\\HTMLDocument::createFromString()`
/// and `createFromFile()` up to the conversion): the parse errors are
/// reported (warnings, or entries of the libxml error list) unless
/// `reports_errors` is false. `None` when lexbor or libxml2 failed.
pub(crate) fn parse_html_document(
    native_context: &mut dyn NativeContext,
    source_bytes: &[u8],
    override_encoding: Option<&[u8]>,
    input_name: &[u8],
    html_no_implied: bool,
    reports_errors: bool,
    create_default_ns: bool,
) -> Option<ParsedHtml> {
    let mut error_items: Vec<ParseErrorItem> = Vec::new();
    let input_name_c = make_c_text(input_name);
    let mut parse_result = lexbor_sys::HtmlParseResult {
        html_document: std::ptr::null_mut(),
        encoding_name: std::ptr::null(),
        has_explicit_html_tag: 0,
        has_explicit_head_tag: 0,
        has_explicit_body_tag: 0,
        quirks_mode: 0,
    };
    let (override_pointer, override_length) = match override_encoding {
        Some(override_bytes) => (read_byte_pointer(override_bytes), override_bytes.len()),
        None => (std::ptr::null(), 0),
    };
    // SAFETY: the buffers outlive the call; the callback gets our list.
    let is_parsed = unsafe {
        lexbor_sys::nphp_html_parse_document(
            read_byte_pointer(source_bytes),
            source_bytes.len(),
            override_pointer,
            override_length,
            input_name_c.as_ptr(),
            c_int::from(html_no_implied),
            c_int::from(reports_errors),
            Some(collect_parse_error),
            (&mut error_items as *mut Vec<ParseErrorItem>).cast(),
            &mut parse_result,
        )
    } != 0;
    for error_item in &error_items {
        nphp_ext_libxml::issue_libxml_error(native_context, &error_item.message_text);
    }
    if !is_parsed {
        return None;
    }
    let document_pointer = create_html_document();
    let mut is_converted = !document_pointer.is_null();
    // SAFETY: the parsed lexbor document is live until destroyed below.
    unsafe {
        if is_converted {
            crate::namespace_map::mark_modern_document(document_pointer);
            let document_node = lexbor_sys::nphp_html_document_node(parse_result.html_document);
            is_converted = convert_html_nodes(
                lexbor_sys::nphp_html_node_last_child(document_node),
                document_pointer,
                document_pointer.cast(),
                create_default_ns,
            );
        }
        let encoding_name = nphp_ext_libxml::read_c_bytes(parse_result.encoding_name).to_vec();
        lexbor_sys::nphp_html_destroy_document(parse_result.html_document);
        if !is_converted {
            if !document_pointer.is_null() {
                libxml2_sys::xmlFreeDoc(document_pointer);
            }
            return None;
        }
        Some(ParsedHtml {
            document_pointer,
            encoding_name,
            has_explicit_html_tag: parse_result.has_explicit_html_tag != 0,
            has_explicit_head_tag: parse_result.has_explicit_head_tag != 0,
            has_explicit_body_tag: parse_result.has_explicit_body_tag != 0,
            quirks_mode: parse_result.quirks_mode,
        })
    }
}

/// php-src's `dom_html_fragment_parsing_algorithm()`: `input_bytes`
/// parsed as the children of `context_node`, in a new fragment of the
/// context's document; NULL when parsing failed.
pub(crate) fn parse_html_fragment(context_node: *mut xmlNode, input_bytes: &[u8]) -> *mut xmlNode {
    // SAFETY: a live element of a live document.
    unsafe {
        let document_pointer = (*context_node).doc;
        let context_name = crate::dom_object::read_text((*context_node).name);
        let namespace_pointer = (*context_node).ns;
        let namespace_bytes = if namespace_pointer.is_null() {
            &[][..]
        } else {
            crate::dom_object::read_text((*namespace_pointer).href)
        };
        let quirks_mode = crate::namespace_map::read_quirks_mode(document_pointer);
        let mut html_document = std::ptr::null_mut();
        let fragment_root = lexbor_sys::nphp_html_parse_fragment(
            read_byte_pointer(context_name),
            context_name.len(),
            read_byte_pointer(namespace_bytes),
            namespace_bytes.len(),
            quirks_mode,
            read_byte_pointer(input_bytes),
            input_bytes.len(),
            &mut html_document,
        );
        let mut fragment_node = std::ptr::null_mut();
        if !fragment_root.is_null() {
            fragment_node = libxml2_sys::xmlNewDocFragment(document_pointer);
            if !fragment_node.is_null()
                && !convert_html_nodes(
                    lexbor_sys::nphp_html_node_last_child(fragment_root),
                    document_pointer,
                    fragment_node,
                    true,
                )
            {
                libxml2_sys::xmlFreeNode(fragment_node);
                fragment_node = std::ptr::null_mut();
            }
        }
        lexbor_sys::nphp_html_destroy_document(html_document);
        fragment_node
    }
}

/// A node still to copy (php-src's `work_list_item`).
struct WorkItem {
    html_node: *mut lxb_dom_node_t,
    current_namespace: c_int,
    libxml_parent: *mut xmlNode,
    libxml_namespace: *mut xmlNs,
    is_in_template: bool,
}

/// Lexbor's string as a slice.
///
/// # Safety
/// `text_pointer` points at `text_length` live bytes.
unsafe fn make_byte_slice<'text>(text_pointer: *const u8, text_length: usize) -> &'text [u8] {
    if text_pointer.is_null() || text_length == 0 {
        return &[];
    }
    // SAFETY: as the caller promises.
    unsafe { std::slice::from_raw_parts(text_pointer, text_length) }
}

/// The namespace URI of lexbor's namespace ids.
fn find_namespace_uri(namespace_id: c_int) -> &'static [u8] {
    match namespace_id {
        lexbor_sys::HTML_NAMESPACE_SVG => SVG_NAMESPACE_URI,
        lexbor_sys::HTML_NAMESPACE_MATHML => MATHML_NAMESPACE_URI,
        lexbor_sys::HTML_NAMESPACE_XLINK => XLINK_NAMESPACE_URI,
        lexbor_sys::HTML_NAMESPACE_XML => XML_NAMESPACE_URI,
        lexbor_sys::HTML_NAMESPACE_XMLNS => XMLNS_NAMESPACE_URI,
        _ => b"",
    }
}

/// php-src's `lexbor_libxml2_bridge_convert()`: copies `start_node` and
/// its previous siblings (and their subtrees) under `root_node`,
/// iteratively. False when libxml2 ran out of memory.
fn convert_html_nodes(
    start_node: *mut lxb_dom_node_t,
    document_pointer: *mut xmlDoc,
    root_node: *mut xmlNode,
    create_default_ns: bool,
) -> bool {
    let html_namespace = if create_default_ns {
        find_html_namespace(document_pointer)
    } else {
        std::ptr::null_mut()
    };
    let mut work_items: Vec<WorkItem> = Vec::new();
    // SAFETY: walking lexbor's live tree and building libxml2 nodes in a
    // live document.
    unsafe {
        let mut html_node = start_node;
        while !html_node.is_null() {
            work_items.push(WorkItem {
                html_node,
                current_namespace: -1,
                libxml_parent: root_node,
                libxml_namespace: std::ptr::null_mut(),
                is_in_template: false,
            });
            html_node = lexbor_sys::nphp_html_node_previous(html_node);
        }
        while let Some(work_item) = work_items.pop() {
            let html_node = work_item.html_node;
            let libxml_parent = work_item.libxml_parent;
            match lexbor_sys::nphp_html_node_type(html_node) {
                lexbor_sys::LXB_DOM_NODE_TYPE_ELEMENT => {
                    let mut name_length = 0;
                    let name_pointer =
                        lexbor_sys::nphp_html_element_name(html_node, &mut name_length);
                    let name_c = make_c_text(make_byte_slice(name_pointer, name_length));
                    let element_node = libxml2_sys::xmlNewDocNode(
                        document_pointer,
                        std::ptr::null_mut(),
                        name_c.as_ptr().cast(),
                        std::ptr::null(),
                    );
                    if element_node.is_null() {
                        return false;
                    }
                    libxml2_sys::xmlAddChild(libxml_parent, element_node);
                    (*element_node).line =
                        lexbor_sys::nphp_html_node_line(html_node).min(u16::MAX as usize) as u16;
                    let entering_namespace = lexbor_sys::nphp_html_node_namespace(html_node);
                    let mut libxml_namespace = work_item.libxml_namespace;
                    if create_default_ns && entering_namespace != work_item.current_namespace {
                        libxml_namespace = if entering_namespace == lexbor_sys::HTML_NAMESPACE_HTML
                        {
                            html_namespace
                        } else {
                            find_mapped_namespace(
                                document_pointer,
                                None,
                                Some(find_namespace_uri(entering_namespace)),
                            )
                        };
                    }
                    (*element_node).ns = libxml_namespace;
                    let mut child_node = lexbor_sys::nphp_html_node_last_child(html_node);
                    let mut is_child_in_template = work_item.is_in_template;
                    let mut template_child = std::ptr::null_mut();
                    if lexbor_sys::nphp_html_template_last_child(html_node, &mut template_child)
                        != 0
                    {
                        is_child_in_template = true;
                        child_node = template_child;
                    }
                    while !child_node.is_null() {
                        work_items.push(WorkItem {
                            html_node: child_node,
                            current_namespace: entering_namespace,
                            libxml_parent: element_node,
                            libxml_namespace,
                            is_in_template: is_child_in_template,
                        });
                        child_node = lexbor_sys::nphp_html_node_previous(child_node);
                    }
                    if !convert_html_attributes(
                        html_node,
                        document_pointer,
                        element_node,
                        work_item.is_in_template,
                    ) {
                        return false;
                    }
                }
                lexbor_sys::LXB_DOM_NODE_TYPE_TEXT => {
                    let mut data_length = 0;
                    let data_pointer =
                        lexbor_sys::nphp_html_character_data(html_node, &mut data_length);
                    if data_length >= i32::MAX as usize {
                        return false;
                    }
                    let text_node = libxml2_sys::xmlNewDocTextLen(
                        document_pointer,
                        read_byte_pointer(make_byte_slice(data_pointer, data_length)),
                        data_length as c_int,
                    );
                    if text_node.is_null() {
                        return false;
                    }
                    libxml2_sys::xmlAddChild(libxml_parent, text_node);
                    let line_number = lexbor_sys::nphp_html_node_line(html_node);
                    if line_number >= u16::MAX as usize {
                        (*text_node).line = u16::MAX;
                        (*text_node).psvi = line_number as *mut c_void;
                    } else {
                        (*text_node).line = line_number as u16;
                    }
                }
                lexbor_sys::LXB_DOM_NODE_TYPE_DOCUMENT_TYPE => {
                    let read_part = |part_kind: c_int| {
                        let mut part_length = 0;
                        let part_pointer = lexbor_sys::nphp_html_doctype_part(
                            html_node,
                            part_kind,
                            &mut part_length,
                        );
                        make_byte_slice(part_pointer, part_length).to_vec()
                    };
                    let doctype_name = make_c_text(&read_part(0));
                    let public_id = read_part(1);
                    let system_id = read_part(2);
                    let public_c = make_c_text(&public_id);
                    let system_c = make_c_text(&system_id);
                    let doctype_node = libxml2_sys::xmlCreateIntSubset(
                        document_pointer,
                        doctype_name.as_ptr().cast(),
                        if public_id.is_empty() {
                            std::ptr::null()
                        } else {
                            public_c.as_ptr().cast()
                        },
                        if system_id.is_empty() {
                            std::ptr::null()
                        } else {
                            system_c.as_ptr().cast()
                        },
                    );
                    if doctype_node.is_null() {
                        return false;
                    }
                }
                lexbor_sys::LXB_DOM_NODE_TYPE_COMMENT => {
                    let mut data_length = 0;
                    let data_pointer =
                        lexbor_sys::nphp_html_character_data(html_node, &mut data_length);
                    let comment_c = make_c_text(make_byte_slice(data_pointer, data_length));
                    let comment_node =
                        libxml2_sys::xmlNewDocComment(document_pointer, comment_c.as_ptr().cast());
                    if comment_node.is_null() {
                        return false;
                    }
                    libxml2_sys::xmlAddChild(libxml_parent, comment_node);
                    (*comment_node).line =
                        lexbor_sys::nphp_html_node_line(html_node).min(u16::MAX as usize) as u16;
                }
                _ => {}
            }
        }
    }
    true
}

/// The attributes of an element, in order (the attribute part of
/// php-src's `lexbor_libxml2_bridge_convert()`).
///
/// # Safety
/// `html_node` is a live lexbor element; `element_node` a new libxml2
/// element of `document_pointer`.
unsafe fn convert_html_attributes(
    html_node: *mut lxb_dom_node_t,
    document_pointer: *mut xmlDoc,
    element_node: *mut xmlNode,
    is_in_template: bool,
) -> bool {
    // SAFETY: as the caller promises.
    unsafe {
        let mut last_attribute: *mut libxml2_sys::xmlAttr = std::ptr::null_mut();
        let mut html_attribute = lexbor_sys::nphp_html_element_first_attribute(html_node);
        while !html_attribute.is_null() {
            let attribute_node = lexbor_sys::nphp_html_attribute_node(html_attribute);
            let has_prefix = lexbor_sys::nphp_html_node_has_prefix(attribute_node) != 0;
            let attribute_namespace = lexbor_sys::nphp_html_node_namespace(attribute_node);
            let mut name_length = 0;
            let name_pointer =
                lexbor_sys::nphp_html_attribute_name(html_attribute, &mut name_length);
            let mut local_name = make_byte_slice(name_pointer, name_length);
            if has_prefix
                && let Some(colon_index) =
                    local_name.iter().position(|name_byte| *name_byte == b':')
            {
                local_name = &local_name[colon_index + 1..];
            }
            let mut value_length = 0;
            let value_pointer =
                lexbor_sys::nphp_html_attribute_value(html_attribute, &mut value_length);
            let value_bytes = make_byte_slice(value_pointer, value_length);
            if local_name.len() >= i32::MAX as usize || value_bytes.len() >= i32::MAX as usize {
                return false;
            }
            let name_c = make_c_text(local_name);
            let attribute_pointer = libxml2_sys::xmlNewDocProp(
                document_pointer,
                name_c.as_ptr().cast(),
                std::ptr::null(),
            );
            if attribute_pointer.is_null() {
                return false;
            }
            let text_node = libxml2_sys::xmlNewDocTextLen(
                document_pointer,
                read_byte_pointer(value_bytes),
                value_bytes.len() as c_int,
            );
            if text_node.is_null() {
                libxml2_sys::xmlFreeProp(attribute_pointer);
                return false;
            }
            (*attribute_pointer).children = text_node;
            (*attribute_pointer).last = text_node;
            (*text_node).parent = attribute_pointer.cast();
            (*attribute_pointer).parent = element_node;
            if attribute_namespace == lexbor_sys::HTML_NAMESPACE_XMLNS
                && (has_prefix || local_name == b"xmlns")
            {
                (*attribute_pointer).ns = if local_name != b"xmlns" {
                    find_mapped_namespace(
                        document_pointer,
                        Some(b"xmlns"),
                        Some(XMLNS_NAMESPACE_URI),
                    )
                } else {
                    find_mapped_namespace(document_pointer, None, Some(XMLNS_NAMESPACE_URI))
                };
            } else if has_prefix && attribute_namespace == lexbor_sys::HTML_NAMESPACE_XLINK {
                (*attribute_pointer).ns = find_mapped_namespace(
                    document_pointer,
                    Some(b"xlink"),
                    Some(XLINK_NAMESPACE_URI),
                );
            } else if has_prefix && attribute_namespace == lexbor_sys::HTML_NAMESPACE_XML {
                (*attribute_pointer).ns =
                    find_mapped_namespace(document_pointer, Some(b"xml"), Some(XML_NAMESPACE_URI));
            }
            if last_attribute.is_null() {
                (*element_node).properties = attribute_pointer;
            } else {
                (*last_attribute).next = attribute_pointer;
                (*attribute_pointer).prev = last_attribute;
            }
            last_attribute = attribute_pointer;
            if local_name == b"id" && (*attribute_pointer).ns.is_null() {
                if !is_in_template {
                    let value_c = make_c_text(value_bytes);
                    libxml2_sys::xmlAddID(
                        std::ptr::null_mut(),
                        document_pointer,
                        value_c.as_ptr().cast(),
                        attribute_pointer,
                    );
                }
                // Also when the id was already taken.
                (*attribute_pointer).atype = libxml2_sys::XML_ATTRIBUTE_ID;
            }
            html_attribute = lexbor_sys::nphp_html_attribute_next(html_attribute);
        }
    }
    true
}
