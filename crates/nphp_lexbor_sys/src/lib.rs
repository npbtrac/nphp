//! lexbor as PHP 8.5 bundles it: the sources of php-src's `ext/lexbor`
//! (lexbor 2.7.0 with php-src's patches applied, from the `php-8.5.13`
//! tag), built by `build.rs` and linked statically. Using PHP's own copy
//! means URLs parse, serialize and fail exactly as in the reference PHP.
//!
//! Every module php-src's `ext/lexbor/config.m4` builds is built here
//! (core, css, dom, encoding, html, ns, punycode, tag, unicode and url;
//! the files are php-src's PHP-8.5 branch copies, unchanged). nphp reaches
//! the URL parser through a small C API, `shim/nphp_url_shim.c`, which
//! follows php-src's `ext/uri/uri_parser_whatwg.c`, and the HTML5 parser
//! through `shim/nphp_html_shim.c`, which follows php-src's
//! `ext/dom/html_document.c`, so Rust never depends on lexbor's struct
//! layouts. The URL parser state is per thread, and a URL belongs to the
//! thread that made it. The headers are exported to other crates' C code
//! as `DEP_NPHP_LEXBOR_INCLUDE` (dom's CSS selector engine uses them).
//!
//! To update lexbor, replace `lexbor/` with the copy of the PHP version the
//! test environment image runs (`docker/Dockerfile`).

use std::ffi::{c_int, c_uint, c_void};

/// A parsed URL (`lxb_url_t`).
#[repr(C)]
pub struct lxb_url_t {
    _opaque_data: [u8; 0],
}

/// Receives output bytes: the context pointer, the bytes and their length.
pub type AppendByteFn =
    unsafe extern "C" fn(append_context: *mut c_void, byte_data: *const u8, byte_length: usize);

unsafe extern "C" {
    /// Parses a URL against an optional base; null when it is invalid.
    /// `input_data` must have a NUL byte after `input_length`.
    pub fn nphp_parse_whatwg_url(
        input_data: *const u8,
        input_length: usize,
        base_url: *const lxb_url_t,
    ) -> *mut lxb_url_t;

    /// Takes the last validation error of the last parse or change;
    /// returns 0 when none is left.
    pub fn nphp_pop_url_error(
        error_type: *mut c_uint,
        context_data: *mut *const u8,
        context_length: *mut usize,
    ) -> c_int;

    pub fn nphp_clone_whatwg_url(source_url: *const lxb_url_t) -> *mut lxb_url_t;

    pub fn nphp_destroy_whatwg_url(target_url: *mut lxb_url_t);

    /// Reads a component (see [`UrlPartKind`]): 1 and the text appended,
    /// or 0 for null.
    pub fn nphp_read_url_part(
        source_url: *const lxb_url_t,
        part_kind: c_int,
        is_unicode: c_int,
        append_byte: AppendByteFn,
        append_context: *mut c_void,
    ) -> c_int;

    /// The port: 1 and the number, or 0 when there is none.
    pub fn nphp_read_url_port(source_url: *const lxb_url_t, port_number: *mut i64) -> c_int;

    /// Changes a component; 1 on success. `input_data` must have a NUL
    /// byte after `input_length`.
    pub fn nphp_write_url_part(
        target_url: *mut lxb_url_t,
        part_kind: c_int,
        input_data: *const u8,
        input_length: usize,
    ) -> c_int;

    pub fn nphp_serialize_whatwg_url(
        source_url: *const lxb_url_t,
        is_unicode: c_int,
        exclude_fragment: c_int,
        append_byte: AppendByteFn,
        append_context: *mut c_void,
    );
}

/// The components, as the shim numbers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum UrlPartKind {
    Scheme = 0,
    Username = 1,
    Password = 2,
    Host = 3,
    Port = 4,
    Path = 5,
    Query = 6,
    Fragment = 7,
}

/// A parsed HTML document (`lxb_html_document_t`).
#[repr(C)]
pub struct lxb_html_document_t {
    _opaque_data: [u8; 0],
}

/// A node of a parsed HTML document (`lxb_dom_node_t`).
#[repr(C)]
pub struct lxb_dom_node_t {
    _opaque_data: [u8; 0],
}

/// An attribute of a parsed HTML element (`lxb_dom_attr_t`).
#[repr(C)]
pub struct lxb_dom_attr_t {
    _opaque_data: [u8; 0],
}

/// Receives one parse error: the context, the message (NUL-terminated),
/// its line and its column.
pub type HtmlErrorFn = unsafe extern "C" fn(
    error_context: *mut c_void,
    message_text: *const std::ffi::c_char,
    line_number: usize,
    column_number: usize,
);

/// What `nphp_html_parse_document()` gives back.
#[repr(C)]
pub struct HtmlParseResult {
    pub html_document: *mut lxb_html_document_t,
    pub encoding_name: *const std::ffi::c_char,
    pub has_explicit_html_tag: c_int,
    pub has_explicit_head_tag: c_int,
    pub has_explicit_body_tag: c_int,
    /// 0: no quirks, 1: limited quirks, 2: quirks.
    pub quirks_mode: c_int,
}

/// lexbor's node types (`lxb_dom_node_type_t`).
pub const LXB_DOM_NODE_TYPE_ELEMENT: c_int = 0x01;
pub const LXB_DOM_NODE_TYPE_TEXT: c_int = 0x03;
pub const LXB_DOM_NODE_TYPE_COMMENT: c_int = 0x08;
pub const LXB_DOM_NODE_TYPE_DOCUMENT_TYPE: c_int = 0x0A;

/// The namespaces `nphp_html_node_namespace()` tells apart.
pub const HTML_NAMESPACE_OTHER: c_int = 0;
pub const HTML_NAMESPACE_HTML: c_int = 1;
pub const HTML_NAMESPACE_SVG: c_int = 2;
pub const HTML_NAMESPACE_MATHML: c_int = 3;
pub const HTML_NAMESPACE_XLINK: c_int = 4;
pub const HTML_NAMESPACE_XML: c_int = 5;
pub const HTML_NAMESPACE_XMLNS: c_int = 6;

unsafe extern "C" {
    /// The canonical name of an encoding lexbor knows, or null.
    pub fn nphp_html_find_encoding(
        encoding_name: *const u8,
        name_length: usize,
    ) -> *const std::ffi::c_char;

    /// Parses a whole HTML document; 1 and `parse_result` filled, or 0
    /// when lexbor ran out of memory. `override_name` may be null.
    #[allow(clippy::too_many_arguments)]
    pub fn nphp_html_parse_document(
        source_data: *const u8,
        source_length: usize,
        override_name: *const u8,
        override_length: usize,
        input_name: *const std::ffi::c_char,
        html_no_implied: c_int,
        reports_errors: c_int,
        report_error: Option<HtmlErrorFn>,
        error_context: *mut c_void,
        parse_result: *mut HtmlParseResult,
    ) -> c_int;

    pub fn nphp_html_destroy_document(html_document: *mut lxb_html_document_t);

    pub fn nphp_html_document_node(html_document: *mut lxb_html_document_t) -> *mut lxb_dom_node_t;

    /// Parses a fragment in the context of an element; the node whose
    /// children are the result, or null. The document to destroy is put
    /// in `document_out` (even on failure).
    #[allow(clippy::too_many_arguments)]
    pub fn nphp_html_parse_fragment(
        context_name: *const u8,
        name_length: usize,
        context_namespace: *const u8,
        namespace_length: usize,
        quirks_mode: c_int,
        input_data: *const u8,
        input_length: usize,
        document_out: *mut *mut lxb_html_document_t,
    ) -> *mut lxb_dom_node_t;

    pub fn nphp_html_node_type(html_node: *const lxb_dom_node_t) -> c_int;
    pub fn nphp_html_node_last_child(html_node: *const lxb_dom_node_t) -> *mut lxb_dom_node_t;
    pub fn nphp_html_node_previous(html_node: *const lxb_dom_node_t) -> *mut lxb_dom_node_t;
    pub fn nphp_html_node_line(html_node: *const lxb_dom_node_t) -> usize;
    pub fn nphp_html_node_namespace(html_node: *const lxb_dom_node_t) -> c_int;
    pub fn nphp_html_node_has_prefix(html_node: *const lxb_dom_node_t) -> c_int;
    pub fn nphp_html_element_name(
        html_node: *mut lxb_dom_node_t,
        name_length: *mut usize,
    ) -> *const u8;
    /// 1 and the last child of the contents of a template element, else 0.
    pub fn nphp_html_template_last_child(
        html_node: *mut lxb_dom_node_t,
        last_child: *mut *mut lxb_dom_node_t,
    ) -> c_int;
    pub fn nphp_html_element_first_attribute(html_node: *mut lxb_dom_node_t)
    -> *mut lxb_dom_attr_t;
    pub fn nphp_html_attribute_next(html_attribute: *mut lxb_dom_attr_t) -> *mut lxb_dom_attr_t;
    pub fn nphp_html_attribute_node(html_attribute: *mut lxb_dom_attr_t) -> *mut lxb_dom_node_t;
    pub fn nphp_html_attribute_name(
        html_attribute: *mut lxb_dom_attr_t,
        name_length: *mut usize,
    ) -> *const u8;
    pub fn nphp_html_attribute_value(
        html_attribute: *mut lxb_dom_attr_t,
        value_length: *mut usize,
    ) -> *const u8;
    pub fn nphp_html_character_data(
        html_node: *mut lxb_dom_node_t,
        data_length: *mut usize,
    ) -> *const u8;
    /// A doctype's name (0), public id (1) or system id (2).
    pub fn nphp_html_doctype_part(
        html_node: *mut lxb_dom_node_t,
        part_kind: c_int,
        part_length: *mut usize,
    ) -> *const u8;

    /// Converts UTF-8 into the named encoding (characters it lacks become
    /// "?"); 0 when the encoding is unknown.
    pub fn nphp_html_encode_output(
        encoding_name: *const u8,
        name_length: usize,
        input_data: *const u8,
        input_length: usize,
        append_bytes: AppendByteFn,
        append_context: *mut c_void,
    ) -> c_int;
}
