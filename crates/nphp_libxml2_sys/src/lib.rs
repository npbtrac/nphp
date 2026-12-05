//! Bindings to the vendored libxml2 2.13.9 (`libxml2/`), built statically
//! by `build.rs`, and to nphp's small C API over it
//! (`shim/nphp_libxml2_shim.c`).
//!
//! The tree structs (`xmlNode`, `xmlAttr`, `xmlDoc`, `xmlNs`, `xmlDtd`,
//! `xmlEntity`, `xmlError`) are libxml2's public, stable layouts from
//! `tree.h`, `entities.h` and `xmlerror.h`; the parser structs stay
//! opaque and are reached through the shim.

#![allow(non_camel_case_types, non_snake_case, non_upper_case_globals)]
#![allow(clippy::missing_safety_doc)]

use std::ffi::{c_char, c_double, c_int, c_long, c_uint, c_ushort, c_void};

pub type xmlChar = u8;

/// The version libxml2 reports (`LIBXML_VERSION`).
pub const LIBXML_VERSION_NUMBER: i64 = 21309;
/// `LIBXML_DOTTED_VERSION`.
pub const LIBXML_DOTTED_VERSION_TEXT: &str = "2.13.9";

// xmlElementType
pub const XML_ELEMENT_NODE: c_int = 1;
pub const XML_ATTRIBUTE_NODE: c_int = 2;
pub const XML_TEXT_NODE: c_int = 3;
pub const XML_CDATA_SECTION_NODE: c_int = 4;
pub const XML_ENTITY_REF_NODE: c_int = 5;
pub const XML_ENTITY_NODE: c_int = 6;
pub const XML_PI_NODE: c_int = 7;
pub const XML_COMMENT_NODE: c_int = 8;
pub const XML_DOCUMENT_NODE: c_int = 9;
pub const XML_DOCUMENT_TYPE_NODE: c_int = 10;
pub const XML_DOCUMENT_FRAG_NODE: c_int = 11;
pub const XML_NOTATION_NODE: c_int = 12;
pub const XML_HTML_DOCUMENT_NODE: c_int = 13;
pub const XML_DTD_NODE: c_int = 14;
pub const XML_ELEMENT_DECL: c_int = 15;
pub const XML_ATTRIBUTE_DECL: c_int = 16;
pub const XML_ENTITY_DECL: c_int = 17;
pub const XML_NAMESPACE_DECL: c_int = 18;
pub const XML_XINCLUDE_START: c_int = 19;
pub const XML_XINCLUDE_END: c_int = 20;

// xmlEntityType
pub const XML_INTERNAL_GENERAL_ENTITY: c_int = 1;
pub const XML_EXTERNAL_GENERAL_PARSED_ENTITY: c_int = 2;
pub const XML_EXTERNAL_GENERAL_UNPARSED_ENTITY: c_int = 3;
pub const XML_INTERNAL_PARAMETER_ENTITY: c_int = 4;
pub const XML_EXTERNAL_PARAMETER_ENTITY: c_int = 5;
pub const XML_INTERNAL_PREDEFINED_ENTITY: c_int = 6;

// xmlAttributeType
pub const XML_ATTRIBUTE_ID: c_int = 2;

// xmlErrorLevel
pub const XML_ERR_NONE: c_int = 0;
pub const XML_ERR_WARNING: c_int = 1;
pub const XML_ERR_ERROR: c_int = 2;
pub const XML_ERR_FATAL: c_int = 3;
pub const XML_ERR_INTERNAL_ERROR: c_int = 1;

// xmlParserOption
pub const XML_PARSE_RECOVER: c_int = 1 << 0;
pub const XML_PARSE_NOENT: c_int = 1 << 1;
pub const XML_PARSE_DTDLOAD: c_int = 1 << 2;
pub const XML_PARSE_DTDATTR: c_int = 1 << 3;
pub const XML_PARSE_DTDVALID: c_int = 1 << 4;
pub const XML_PARSE_NOERROR: c_int = 1 << 5;
pub const XML_PARSE_NOWARNING: c_int = 1 << 6;
pub const XML_PARSE_PEDANTIC: c_int = 1 << 7;
pub const XML_PARSE_NOBLANKS: c_int = 1 << 8;
pub const XML_PARSE_XINCLUDE: c_int = 1 << 10;
pub const XML_PARSE_NONET: c_int = 1 << 11;
pub const XML_PARSE_NODICT: c_int = 1 << 12;
pub const XML_PARSE_NSCLEAN: c_int = 1 << 13;
pub const XML_PARSE_NOCDATA: c_int = 1 << 14;
pub const XML_PARSE_NOXINCNODE: c_int = 1 << 15;
pub const XML_PARSE_COMPACT: c_int = 1 << 16;
pub const XML_PARSE_NOBASEFIX: c_int = 1 << 18;
pub const XML_PARSE_HUGE: c_int = 1 << 19;
pub const XML_PARSE_BIG_LINES: c_int = 1 << 22;

// htmlParserOption
pub const HTML_PARSE_RECOVER: c_int = 1 << 0;
pub const HTML_PARSE_NODEFDTD: c_int = 1 << 2;
pub const HTML_PARSE_NOERROR: c_int = 1 << 5;
pub const HTML_PARSE_NOWARNING: c_int = 1 << 6;
pub const HTML_PARSE_NOIMPLIED: c_int = 1 << 13;

// xmlSaveOption
pub const XML_SAVE_FORMAT: c_int = 1 << 0;
pub const XML_SAVE_NO_DECL: c_int = 1 << 1;
pub const XML_SAVE_NO_EMPTY: c_int = 1 << 2;
pub const XML_SAVE_NO_XHTML: c_int = 1 << 3;
pub const XML_SAVE_XHTML: c_int = 1 << 4;
pub const XML_SAVE_AS_XML: c_int = 1 << 5;
pub const XML_SAVE_AS_HTML: c_int = 1 << 6;
pub const XML_SAVE_WSNONSIG: c_int = 1 << 7;

// xmlXPathObjectType
pub const XPATH_UNDEFINED: c_int = 0;
pub const XPATH_NODESET: c_int = 1;
pub const XPATH_BOOLEAN: c_int = 2;
pub const XPATH_NUMBER: c_int = 3;
pub const XPATH_STRING: c_int = 4;
pub const XPATH_XSLT_TREE: c_int = 9;

// xmlCharEncoding
pub const XML_CHAR_ENCODING_ERROR: c_int = -1;
pub const XML_CHAR_ENCODING_NONE: c_int = 0;

#[repr(C)]
pub struct xmlNs {
    pub next: *mut xmlNs,
    pub type_: c_int,
    pub href: *const xmlChar,
    pub prefix: *const xmlChar,
    pub _private: *mut c_void,
    pub context: *mut xmlDoc,
}

#[repr(C)]
pub struct xmlNode {
    pub _private: *mut c_void,
    pub type_: c_int,
    pub name: *const xmlChar,
    pub children: *mut xmlNode,
    pub last: *mut xmlNode,
    pub parent: *mut xmlNode,
    pub next: *mut xmlNode,
    pub prev: *mut xmlNode,
    pub doc: *mut xmlDoc,
    pub ns: *mut xmlNs,
    pub content: *mut xmlChar,
    pub properties: *mut xmlAttr,
    pub nsDef: *mut xmlNs,
    pub psvi: *mut c_void,
    pub line: c_ushort,
    pub extra: c_ushort,
}

#[repr(C)]
pub struct xmlAttr {
    pub _private: *mut c_void,
    pub type_: c_int,
    pub name: *const xmlChar,
    pub children: *mut xmlNode,
    pub last: *mut xmlNode,
    pub parent: *mut xmlNode,
    pub next: *mut xmlAttr,
    pub prev: *mut xmlAttr,
    pub doc: *mut xmlDoc,
    pub ns: *mut xmlNs,
    pub atype: c_int,
    pub psvi: *mut c_void,
    pub id: *mut c_void,
}

#[repr(C)]
pub struct xmlDoc {
    pub _private: *mut c_void,
    pub type_: c_int,
    pub name: *mut c_char,
    pub children: *mut xmlNode,
    pub last: *mut xmlNode,
    pub parent: *mut xmlNode,
    pub next: *mut xmlNode,
    pub prev: *mut xmlNode,
    pub doc: *mut xmlDoc,
    pub compression: c_int,
    pub standalone: c_int,
    pub intSubset: *mut xmlDtd,
    pub extSubset: *mut xmlDtd,
    pub oldNs: *mut xmlNs,
    pub version: *const xmlChar,
    pub encoding: *const xmlChar,
    pub ids: *mut c_void,
    pub refs: *mut c_void,
    pub URL: *const xmlChar,
    pub charset: c_int,
    pub dict: *mut c_void,
    pub psvi: *mut c_void,
    pub parseFlags: c_int,
    pub properties: c_int,
}

#[repr(C)]
pub struct xmlDtd {
    pub _private: *mut c_void,
    pub type_: c_int,
    pub name: *const xmlChar,
    pub children: *mut xmlNode,
    pub last: *mut xmlNode,
    pub parent: *mut xmlDoc,
    pub next: *mut xmlNode,
    pub prev: *mut xmlNode,
    pub doc: *mut xmlDoc,
    pub notations: *mut c_void,
    pub elements: *mut c_void,
    pub attributes: *mut c_void,
    pub entities: *mut c_void,
    pub ExternalID: *const xmlChar,
    pub SystemID: *const xmlChar,
    pub pentities: *mut c_void,
}

#[repr(C)]
pub struct xmlEntity {
    pub _private: *mut c_void,
    pub type_: c_int,
    pub name: *const xmlChar,
    pub children: *mut xmlNode,
    pub last: *mut xmlNode,
    pub parent: *mut xmlDtd,
    pub next: *mut xmlNode,
    pub prev: *mut xmlNode,
    pub doc: *mut xmlDoc,
    pub orig: *mut xmlChar,
    pub content: *mut xmlChar,
    pub length: c_int,
    pub etype: c_int,
    pub ExternalID: *const xmlChar,
    pub SystemID: *const xmlChar,
    pub nexte: *mut xmlEntity,
    pub URI: *const xmlChar,
    pub owner: c_int,
    pub flags: c_int,
    pub expandedSize: std::ffi::c_ulong,
}

/// `xmlNotation` (valid.h).
#[repr(C)]
pub struct xmlNotation {
    pub name: *const xmlChar,
    pub PublicID: *const xmlChar,
    pub SystemID: *const xmlChar,
}

#[repr(C)]
pub struct xmlError {
    pub domain: c_int,
    pub code: c_int,
    pub message: *mut c_char,
    pub level: c_int,
    pub file: *mut c_char,
    pub line: c_int,
    pub str1: *mut c_char,
    pub str2: *mut c_char,
    pub str3: *mut c_char,
    pub int1: c_int,
    pub int2: c_int,
    pub ctxt: *mut c_void,
    pub node: *mut c_void,
}

/// `xmlURI` (uri.h).
#[repr(C)]
pub struct xmlURI {
    pub scheme: *mut c_char,
    pub opaque: *mut c_char,
    pub authority: *mut c_char,
    pub server: *mut c_char,
    pub user: *mut c_char,
    pub port: c_int,
    pub path: *mut c_char,
    pub query: *mut c_char,
    pub fragment: *mut c_char,
    pub cleanup: c_int,
    pub query_raw: *mut c_char,
}

/// Opaque structs.
#[repr(C)]
pub struct xmlParserCtxt {
    _opaque_data: [u8; 0],
}
#[repr(C)]
pub struct xmlParserInput {
    _opaque_data: [u8; 0],
}
#[repr(C)]
pub struct xmlParserInputBuffer {
    _opaque_data: [u8; 0],
}
#[repr(C)]
pub struct xmlOutputBuffer {
    _opaque_data: [u8; 0],
}
#[repr(C)]
pub struct xmlCharEncodingHandler {
    _opaque_data: [u8; 0],
}
#[repr(C)]
pub struct xmlBuffer {
    pub content: *mut xmlChar,
    pub use_: c_uint,
    pub size: c_uint,
    pub alloc: c_int,
    pub contentIO: *mut xmlChar,
}
#[repr(C)]
pub struct xmlSaveCtxt {
    _opaque_data: [u8; 0],
}
#[repr(C)]
pub struct xmlXPathContext {
    _opaque_data: [u8; 0],
}
#[repr(C)]
pub struct xmlXPathParserContext {
    _opaque_data: [u8; 0],
}
#[repr(C)]
pub struct xmlXPathObject {
    _opaque_data: [u8; 0],
}
#[repr(C)]
pub struct xmlNodeSet {
    _opaque_data: [u8; 0],
}
#[repr(C)]
pub struct xmlValidCtxt {
    _opaque_data: [u8; 0],
}
#[repr(C)]
pub struct xmlSchemaParserCtxt {
    _opaque_data: [u8; 0],
}
#[repr(C)]
pub struct xmlSchema {
    _opaque_data: [u8; 0],
}
#[repr(C)]
pub struct xmlSchemaValidCtxt {
    _opaque_data: [u8; 0],
}
#[repr(C)]
pub struct xmlRelaxNGParserCtxt {
    _opaque_data: [u8; 0],
}
#[repr(C)]
pub struct xmlRelaxNG {
    _opaque_data: [u8; 0],
}
#[repr(C)]
pub struct xmlRelaxNGValidCtxt {
    _opaque_data: [u8; 0],
}
#[repr(C)]
pub struct xmlTextWriter {
    _opaque_data: [u8; 0],
}
#[repr(C)]
pub struct xmlDict {
    _opaque_data: [u8; 0],
}
#[repr(C)]
pub struct xmlHashTable {
    _opaque_data: [u8; 0],
}

/// Where a message the shim formatted comes from
/// (`nphp_message_origin`).
#[repr(C)]
pub struct nphp_message_origin {
    /// php-src's `php_libxml_error_level`: 0 generic, 1 context error,
    /// 2 context warning.
    pub message_kind: c_int,
    pub has_input: c_int,
    pub input_filename: *const c_char,
    pub input_line: c_int,
    pub input_column: c_int,
}

pub type NphpMessageReceiver =
    unsafe extern "C" fn(origin: *const nphp_message_origin, text: *const c_char, length: usize);
pub type xmlStructuredErrorFunc =
    unsafe extern "C" fn(user_data: *mut c_void, error: *const xmlError);
pub type xmlInputMatchCallback = unsafe extern "C" fn(file_name: *const c_char) -> c_int;
pub type xmlInputReadCallback =
    unsafe extern "C" fn(context: *mut c_void, buffer: *mut c_char, length: c_int) -> c_int;
pub type xmlInputCloseCallback = unsafe extern "C" fn(context: *mut c_void) -> c_int;
pub type xmlOutputWriteCallback =
    unsafe extern "C" fn(context: *mut c_void, buffer: *const c_char, length: c_int) -> c_int;
pub type xmlOutputCloseCallback = unsafe extern "C" fn(context: *mut c_void) -> c_int;
pub type xmlParserInputBufferCreateFilenameFunc =
    unsafe extern "C" fn(uri: *const c_char, encoding: c_int) -> *mut xmlParserInputBuffer;
pub type xmlOutputBufferCreateFilenameFunc = unsafe extern "C" fn(
    uri: *const c_char,
    encoder: *mut xmlCharEncodingHandler,
    compression: c_int,
) -> *mut xmlOutputBuffer;
pub type xmlExternalEntityLoader = unsafe extern "C" fn(
    url: *const c_char,
    id: *const c_char,
    context: *mut xmlParserCtxt,
) -> *mut xmlParserInput;
pub type xmlXPathFunction = unsafe extern "C" fn(ctxt: *mut xmlXPathParserContext, nargs: c_int);
pub type xmlHashScanner =
    unsafe extern "C" fn(payload: *mut c_void, data: *mut c_void, name: *const xmlChar);

unsafe extern "C" {
    // ---- shim ----
    pub fn nphp_libxml_set_message_receiver(receiver: Option<NphpMessageReceiver>);
    pub fn nphp_libxml_report_text(message_kind: c_int, ctx: *mut c_void, text: *const c_char);
    pub fn nphp_libxml_install_generic_handler(is_installed: c_int);
    pub fn nphp_xml_free(pointer: *mut c_void);
    pub fn nphp_xml_malloc(byte_count: usize) -> *mut c_void;
    pub fn nphp_set_save_no_empty_tags(new_value: c_int) -> c_int;
    pub fn nphp_set_indent_tree_output(new_value: c_int) -> c_int;
    pub fn nphp_sanitize_parser_globals(saved_values: *mut c_int);
    pub fn nphp_restore_parser_globals(saved_values: *const c_int);
    pub fn nphp_parser_sanitize_options(ctxt: *mut xmlParserCtxt);
    pub fn nphp_parser_use_php_handlers(ctxt: *mut xmlParserCtxt);
    pub fn nphp_parser_use_php_html_handlers(ctxt: *mut xmlParserCtxt);
    pub fn nphp_parser_set_directory(ctxt: *mut xmlParserCtxt, directory_path: *const c_char);
    pub fn nphp_parser_get_directory(ctxt: *mut xmlParserCtxt) -> *const c_char;
    pub fn nphp_parser_is_well_formed(ctxt: *mut xmlParserCtxt) -> c_int;
    pub fn nphp_parser_is_valid(ctxt: *mut xmlParserCtxt) -> c_int;
    pub fn nphp_parser_take_document(ctxt: *mut xmlParserCtxt) -> *mut xmlDoc;
    pub fn nphp_parser_set_validity_handlers(ctxt: *mut xmlParserCtxt, is_enabled: c_int);
    pub fn nphp_parser_get_field(ctxt: *mut xmlParserCtxt, field_index: c_int) -> *const c_char;
    pub fn nphp_parser_stop(ctxt: *mut xmlParserCtxt);
    pub fn nphp_new_php_valid_ctxt() -> *mut xmlValidCtxt;
    pub fn nphp_schema_use_php_handlers(vptr: *mut xmlSchemaValidCtxt);
    pub fn nphp_schema_parser_use_php_handlers(parser: *mut xmlSchemaParserCtxt);
    pub fn nphp_relaxng_use_php_handlers(vptr: *mut xmlRelaxNGValidCtxt);
    pub fn nphp_relaxng_parser_use_php_handlers(parser: *mut xmlRelaxNGParserCtxt);
    pub fn nphp_xpath_get_document(ctx: *mut xmlXPathContext) -> *mut xmlDoc;
    pub fn nphp_xpath_set_node(ctx: *mut xmlXPathContext, node: *mut xmlNode);
    pub fn nphp_xpath_set_namespaces(
        ctx: *mut xmlXPathContext,
        ns_list: *mut *mut xmlNs,
        ns_count: c_int,
    );
    pub fn nphp_xpath_set_user_data(ctx: *mut xmlXPathContext, user_data: *mut c_void);
    pub fn nphp_xpath_get_user_data(ctx: *mut xmlXPathContext) -> *mut c_void;
    pub fn nphp_xpath_use_php_handlers(ctx: *mut xmlXPathContext);
    pub fn nphp_xpath_parser_get_user_data(ctxt: *mut xmlXPathParserContext) -> *mut c_void;
    pub fn nphp_xpath_parser_get_context(ctxt: *mut xmlXPathParserContext) -> *mut xmlXPathContext;
    pub fn nphp_xpath_pop_value(ctxt: *mut xmlXPathParserContext) -> *mut xmlXPathObject;
    pub fn nphp_xpath_push_value(
        ctxt: *mut xmlXPathParserContext,
        value: *mut xmlXPathObject,
    ) -> c_int;
    pub fn nphp_xpath_set_error(ctxt: *mut xmlXPathParserContext, error_code: c_int);
    pub fn nphp_xpath_get_error(ctxt: *mut xmlXPathParserContext) -> c_int;
    pub fn nphp_xpath_get_value_count(ctxt: *mut xmlXPathParserContext) -> c_int;
    pub fn nphp_xpath_object_type(obj: *mut xmlXPathObject) -> c_int;
    pub fn nphp_xpath_object_nodeset(obj: *mut xmlXPathObject) -> *mut xmlNodeSet;
    pub fn nphp_xpath_object_bool(obj: *mut xmlXPathObject) -> c_int;
    pub fn nphp_xpath_object_float(obj: *mut xmlXPathObject) -> c_double;
    pub fn nphp_xpath_object_string(obj: *mut xmlXPathObject) -> *const xmlChar;
    pub fn nphp_nodeset_count(set: *mut xmlNodeSet) -> c_int;
    pub fn nphp_nodeset_item(set: *mut xmlNodeSet, item_index: c_int) -> *mut xmlNode;
    pub fn nphp_html_create_memory_parser(buffer: *const c_char, size: c_int)
    -> *mut xmlParserCtxt;

    // ---- globals.h, parser.h ----
    pub fn xmlInitParser();
    pub fn xmlCheckVersion(version: c_int);
    pub fn xmlSetStructuredErrorFunc(ctx: *mut c_void, handler: Option<xmlStructuredErrorFunc>);
    pub fn xmlGetLastError() -> *const xmlError;
    pub fn xmlResetLastError();
    pub fn xmlCopyError(from: *const xmlError, to: *mut xmlError) -> c_int;
    pub fn xmlResetError(error: *mut xmlError);
    pub fn xmlParserInputBufferCreateFilenameDefault(
        func: Option<xmlParserInputBufferCreateFilenameFunc>,
    ) -> Option<xmlParserInputBufferCreateFilenameFunc>;
    pub fn xmlOutputBufferCreateFilenameDefault(
        func: Option<xmlOutputBufferCreateFilenameFunc>,
    ) -> Option<xmlOutputBufferCreateFilenameFunc>;
    pub fn xmlParserInputBufferCreateIO(
        ioread: Option<xmlInputReadCallback>,
        ioclose: Option<xmlInputCloseCallback>,
        ioctx: *mut c_void,
        enc: c_int,
    ) -> *mut xmlParserInputBuffer;
    pub fn xmlParserInputBufferCreateMem(
        mem: *const c_char,
        size: c_int,
        enc: c_int,
    ) -> *mut xmlParserInputBuffer;
    pub fn xmlFreeParserInputBuffer(input: *mut xmlParserInputBuffer);
    pub fn xmlOutputBufferCreateIO(
        iowrite: Option<xmlOutputWriteCallback>,
        ioclose: Option<xmlOutputCloseCallback>,
        ioctx: *mut c_void,
        encoder: *mut xmlCharEncodingHandler,
    ) -> *mut xmlOutputBuffer;
    pub fn xmlOutputBufferClose(out: *mut xmlOutputBuffer) -> c_int;
    pub fn xmlOutputBufferFlush(out: *mut xmlOutputBuffer) -> c_int;
    pub fn xmlCharEncCloseFunc(handler: *mut xmlCharEncodingHandler) -> c_int;
    pub fn xmlFindCharEncodingHandler(name: *const c_char) -> *mut xmlCharEncodingHandler;
    pub fn xmlParseCharEncoding(name: *const c_char) -> c_int;
    pub fn xmlGetExternalEntityLoader() -> Option<xmlExternalEntityLoader>;
    pub fn xmlSetExternalEntityLoader(loader: Option<xmlExternalEntityLoader>);
    pub fn xmlNewInputFromFile(
        ctxt: *mut xmlParserCtxt,
        filename: *const c_char,
    ) -> *mut xmlParserInput;
    pub fn xmlNewIOInputStream(
        ctxt: *mut xmlParserCtxt,
        input: *mut xmlParserInputBuffer,
        enc: c_int,
    ) -> *mut xmlParserInput;
    pub fn xmlAllocParserInputBuffer(enc: c_int) -> *mut xmlParserInputBuffer;
    pub fn xmlCreateFileParserCtxt(filename: *const c_char) -> *mut xmlParserCtxt;
    pub fn xmlCreateMemoryParserCtxt(buffer: *const c_char, size: c_int) -> *mut xmlParserCtxt;
    pub fn xmlCreatePushParserCtxt(
        sax: *mut c_void,
        user_data: *mut c_void,
        chunk: *const c_char,
        size: c_int,
        filename: *const c_char,
    ) -> *mut xmlParserCtxt;
    pub fn xmlSwitchToEncoding(
        ctxt: *mut xmlParserCtxt,
        handler: *mut xmlCharEncodingHandler,
    ) -> c_int;
    pub fn xmlCtxtUseOptions(ctxt: *mut xmlParserCtxt, options: c_int) -> c_int;
    pub fn xmlParseDocument(ctxt: *mut xmlParserCtxt) -> c_int;
    pub fn xmlParseChunk(
        ctxt: *mut xmlParserCtxt,
        chunk: *const c_char,
        size: c_int,
        terminate: c_int,
    ) -> c_int;
    pub fn xmlFreeParserCtxt(ctxt: *mut xmlParserCtxt);
    pub fn xmlReadMemory(
        buffer: *const c_char,
        size: c_int,
        url: *const c_char,
        encoding: *const c_char,
        options: c_int,
    ) -> *mut xmlDoc;
    pub fn xmlCanonicPath(path: *const xmlChar) -> *mut xmlChar;
    pub fn xmlParseBalancedChunkMemory(
        doc: *mut xmlDoc,
        sax: *mut c_void,
        user_data: *mut c_void,
        depth: c_int,
        string: *const xmlChar,
        lst: *mut *mut xmlNode,
    ) -> c_int;
    pub fn xmlParseInNodeContext(
        node: *mut xmlNode,
        data: *const c_char,
        datalen: c_int,
        options: c_int,
        lst: *mut *mut xmlNode,
    ) -> c_int;

    // ---- HTMLparser.h, HTMLtree.h ----
    pub fn htmlCreateFileParserCtxt(
        filename: *const c_char,
        encoding: *const c_char,
    ) -> *mut xmlParserCtxt;
    pub fn htmlCtxtUseOptions(ctxt: *mut xmlParserCtxt, options: c_int) -> c_int;
    pub fn htmlParseDocument(ctxt: *mut xmlParserCtxt) -> c_int;
    pub fn htmlFreeParserCtxt(ctxt: *mut xmlParserCtxt);
    pub fn htmlNewDocNoDtD(uri: *const xmlChar, external_id: *const xmlChar) -> *mut xmlDoc;
    pub fn htmlNewDoc(uri: *const xmlChar, external_id: *const xmlChar) -> *mut xmlDoc;
    pub fn htmlNodeDump(buf: *mut xmlBuffer, doc: *mut xmlDoc, cur: *mut xmlNode) -> c_int;
    pub fn htmlDocDumpMemoryFormat(
        cur: *mut xmlDoc,
        mem: *mut *mut xmlChar,
        size: *mut c_int,
        format: c_int,
    );
    pub fn htmlSaveFileFormat(
        filename: *const c_char,
        cur: *mut xmlDoc,
        encoding: *const c_char,
        format: c_int,
    ) -> c_int;
    pub fn htmlNodeDumpFormatOutput(
        buf: *mut xmlOutputBuffer,
        doc: *mut xmlDoc,
        cur: *mut xmlNode,
        encoding: *const c_char,
        format: c_int,
    );
    pub fn htmlSetMetaEncoding(doc: *mut xmlDoc, encoding: *const xmlChar) -> c_int;
    pub fn htmlGetMetaEncoding(doc: *mut xmlDoc) -> *const xmlChar;

    // ---- tree.h ----
    pub fn xmlNewDoc(version: *const xmlChar) -> *mut xmlDoc;
    pub fn xmlFreeDoc(doc: *mut xmlDoc);
    pub fn xmlNewNode(ns: *mut xmlNs, name: *const xmlChar) -> *mut xmlNode;
    pub fn xmlNewDocNode(
        doc: *mut xmlDoc,
        ns: *mut xmlNs,
        name: *const xmlChar,
        content: *const xmlChar,
    ) -> *mut xmlNode;
    pub fn xmlNewDocText(doc: *const xmlDoc, content: *const xmlChar) -> *mut xmlNode;
    pub fn xmlNewText(content: *const xmlChar) -> *mut xmlNode;
    pub fn xmlNewDocTextLen(doc: *mut xmlDoc, content: *const xmlChar, len: c_int) -> *mut xmlNode;
    pub fn xmlNewCDataBlock(doc: *mut xmlDoc, content: *const xmlChar, len: c_int) -> *mut xmlNode;
    pub fn xmlNewDocComment(doc: *mut xmlDoc, content: *const xmlChar) -> *mut xmlNode;
    pub fn xmlNewComment(content: *const xmlChar) -> *mut xmlNode;
    pub fn xmlNewDocPI(
        doc: *mut xmlDoc,
        name: *const xmlChar,
        content: *const xmlChar,
    ) -> *mut xmlNode;
    pub fn xmlNewPI(name: *const xmlChar, content: *const xmlChar) -> *mut xmlNode;
    pub fn xmlNewDocFragment(doc: *mut xmlDoc) -> *mut xmlNode;
    pub fn xmlNewReference(doc: *const xmlDoc, name: *const xmlChar) -> *mut xmlNode;
    pub fn xmlNewCharRef(doc: *mut xmlDoc, name: *const xmlChar) -> *mut xmlNode;
    pub fn xmlNewDocProp(
        doc: *mut xmlDoc,
        name: *const xmlChar,
        value: *const xmlChar,
    ) -> *mut xmlAttr;
    pub fn xmlNewProp(
        node: *mut xmlNode,
        name: *const xmlChar,
        value: *const xmlChar,
    ) -> *mut xmlAttr;
    pub fn xmlNewNsProp(
        node: *mut xmlNode,
        ns: *mut xmlNs,
        name: *const xmlChar,
        value: *const xmlChar,
    ) -> *mut xmlAttr;
    pub fn xmlSetProp(
        node: *mut xmlNode,
        name: *const xmlChar,
        value: *const xmlChar,
    ) -> *mut xmlAttr;
    pub fn xmlSetNsProp(
        node: *mut xmlNode,
        ns: *mut xmlNs,
        name: *const xmlChar,
        value: *const xmlChar,
    ) -> *mut xmlAttr;
    pub fn xmlUnsetProp(node: *mut xmlNode, name: *const xmlChar) -> c_int;
    pub fn xmlUnsetNsProp(node: *mut xmlNode, ns: *mut xmlNs, name: *const xmlChar) -> c_int;
    pub fn xmlHasProp(node: *const xmlNode, name: *const xmlChar) -> *mut xmlAttr;
    pub fn xmlHasNsProp(
        node: *const xmlNode,
        name: *const xmlChar,
        namespace: *const xmlChar,
    ) -> *mut xmlAttr;
    pub fn xmlGetProp(node: *const xmlNode, name: *const xmlChar) -> *mut xmlChar;
    pub fn xmlGetNsProp(
        node: *const xmlNode,
        name: *const xmlChar,
        namespace: *const xmlChar,
    ) -> *mut xmlChar;
    pub fn xmlGetNoNsProp(node: *const xmlNode, name: *const xmlChar) -> *mut xmlChar;
    pub fn xmlFreeProp(attr: *mut xmlAttr);
    pub fn xmlRemoveProp(attr: *mut xmlAttr) -> c_int;
    pub fn xmlNewNs(node: *mut xmlNode, href: *const xmlChar, prefix: *const xmlChar)
    -> *mut xmlNs;
    pub fn xmlFreeNs(ns: *mut xmlNs);
    pub fn xmlFreeNsList(ns: *mut xmlNs);
    pub fn xmlSearchNs(doc: *mut xmlDoc, node: *mut xmlNode, prefix: *const xmlChar) -> *mut xmlNs;
    pub fn xmlSearchNsByHref(
        doc: *mut xmlDoc,
        node: *mut xmlNode,
        href: *const xmlChar,
    ) -> *mut xmlNs;
    pub fn xmlSetNs(node: *mut xmlNode, ns: *mut xmlNs);
    pub fn xmlCopyNamespace(ns: *mut xmlNs) -> *mut xmlNs;
    pub fn xmlReconciliateNs(doc: *mut xmlDoc, tree: *mut xmlNode) -> c_int;
    pub fn xmlGetNsList(doc: *const xmlDoc, node: *const xmlNode) -> *mut *mut xmlNs;
    pub fn xmlFreeNode(node: *mut xmlNode);
    pub fn xmlFreeNodeList(node: *mut xmlNode);
    pub fn xmlUnlinkNode(node: *mut xmlNode);
    pub fn xmlAddChild(parent: *mut xmlNode, cur: *mut xmlNode) -> *mut xmlNode;
    pub fn xmlAddChildList(parent: *mut xmlNode, cur: *mut xmlNode) -> *mut xmlNode;
    pub fn xmlAddNextSibling(cur: *mut xmlNode, elem: *mut xmlNode) -> *mut xmlNode;
    pub fn xmlAddPrevSibling(cur: *mut xmlNode, elem: *mut xmlNode) -> *mut xmlNode;
    pub fn xmlAddSibling(cur: *mut xmlNode, elem: *mut xmlNode) -> *mut xmlNode;
    pub fn xmlReplaceNode(old: *mut xmlNode, cur: *mut xmlNode) -> *mut xmlNode;
    pub fn xmlDocGetRootElement(doc: *const xmlDoc) -> *mut xmlNode;
    pub fn xmlDocSetRootElement(doc: *mut xmlDoc, root: *mut xmlNode) -> *mut xmlNode;
    pub fn xmlDocCopyNode(node: *mut xmlNode, doc: *mut xmlDoc, extended: c_int) -> *mut xmlNode;
    pub fn xmlCopyNode(node: *mut xmlNode, extended: c_int) -> *mut xmlNode;
    pub fn xmlCopyProp(target: *mut xmlNode, cur: *mut xmlAttr) -> *mut xmlAttr;
    pub fn xmlCopyDoc(doc: *mut xmlDoc, recursive: c_int) -> *mut xmlDoc;
    pub fn xmlCopyDtd(dtd: *mut xmlDtd) -> *mut xmlDtd;
    pub fn xmlNodeGetContent(node: *const xmlNode) -> *mut xmlChar;
    pub fn xmlNodeSetContent(node: *mut xmlNode, content: *const xmlChar) -> c_int;
    pub fn xmlNodeSetContentLen(node: *mut xmlNode, content: *const xmlChar, len: c_int) -> c_int;
    pub fn xmlNodeAddContent(node: *mut xmlNode, content: *const xmlChar) -> c_int;
    pub fn xmlNodeAddContentLen(node: *mut xmlNode, content: *const xmlChar, len: c_int) -> c_int;
    pub fn xmlNodeSetName(node: *mut xmlNode, name: *const xmlChar);
    pub fn xmlNodeGetBase(doc: *const xmlDoc, node: *const xmlNode) -> *mut xmlChar;
    pub fn xmlNodeSetBase(node: *mut xmlNode, uri: *const xmlChar) -> c_int;
    pub fn xmlNodeGetLang(node: *const xmlNode) -> *mut xmlChar;
    pub fn xmlGetNodePath(node: *const xmlNode) -> *mut xmlChar;
    pub fn xmlGetLineNo(node: *const xmlNode) -> c_long;
    pub fn xmlNodeListGetString(
        doc: *mut xmlDoc,
        list: *const xmlNode,
        in_line: c_int,
    ) -> *mut xmlChar;
    pub fn xmlTextConcat(node: *mut xmlNode, content: *const xmlChar, len: c_int) -> c_int;
    pub fn xmlTextMerge(first: *mut xmlNode, second: *mut xmlNode) -> *mut xmlNode;
    pub fn xmlIsBlankNode(node: *const xmlNode) -> c_int;
    pub fn xmlNodeIsText(node: *const xmlNode) -> c_int;
    pub fn xmlSplitQName2(name: *const xmlChar, prefix: *mut *mut xmlChar) -> *mut xmlChar;
    pub fn xmlSplitQName3(name: *const xmlChar, len: *mut c_int) -> *const xmlChar;
    pub fn xmlBuildQName(
        ncname: *const xmlChar,
        prefix: *const xmlChar,
        memory: *mut xmlChar,
        len: c_int,
    ) -> *mut xmlChar;
    pub fn xmlValidateNCName(value: *const xmlChar, space: c_int) -> c_int;
    pub fn xmlValidateQName(value: *const xmlChar, space: c_int) -> c_int;
    pub fn xmlValidateName(value: *const xmlChar, space: c_int) -> c_int;
    pub fn xmlCreateIntSubset(
        doc: *mut xmlDoc,
        name: *const xmlChar,
        external_id: *const xmlChar,
        system_id: *const xmlChar,
    ) -> *mut xmlDtd;
    pub fn xmlNewDtd(
        doc: *mut xmlDoc,
        name: *const xmlChar,
        external_id: *const xmlChar,
        system_id: *const xmlChar,
    ) -> *mut xmlDtd;
    pub fn xmlGetIntSubset(doc: *const xmlDoc) -> *mut xmlDtd;
    pub fn xmlFreeDtd(dtd: *mut xmlDtd);
    pub fn xmlBufferCreate() -> *mut xmlBuffer;
    pub fn xmlBufferFree(buf: *mut xmlBuffer);
    pub fn xmlBufferContent(buf: *const xmlBuffer) -> *const xmlChar;
    pub fn xmlBufferLength(buf: *const xmlBuffer) -> c_int;
    pub fn xmlNodeDump(
        buf: *mut xmlBuffer,
        doc: *mut xmlDoc,
        cur: *mut xmlNode,
        level: c_int,
        format: c_int,
    ) -> c_int;
    pub fn xmlNodeDumpOutput(
        buf: *mut xmlOutputBuffer,
        doc: *mut xmlDoc,
        cur: *mut xmlNode,
        level: c_int,
        format: c_int,
        encoding: *const c_char,
    );
    pub fn xmlDocDumpFormatMemoryEnc(
        doc: *mut xmlDoc,
        mem: *mut *mut xmlChar,
        size: *mut c_int,
        encoding: *const c_char,
        format: c_int,
    );
    pub fn xmlSaveFormatFileEnc(
        filename: *const c_char,
        cur: *mut xmlDoc,
        encoding: *const c_char,
        format: c_int,
    ) -> c_int;
    pub fn xmlDOMWrapAdoptNode(
        ctxt: *mut c_void,
        source_doc: *mut xmlDoc,
        node: *mut xmlNode,
        dest_doc: *mut xmlDoc,
        dest_parent: *mut xmlNode,
        options: c_int,
    ) -> c_int;
    pub fn xmlDOMWrapReconcileNamespaces(
        ctxt: *mut c_void,
        elem: *mut xmlNode,
        options: c_int,
    ) -> c_int;
    pub fn xmlSetTreeDoc(tree: *mut xmlNode, doc: *mut xmlDoc) -> c_int;
    pub fn xmlSetListDoc(list: *mut xmlNode, doc: *mut xmlDoc) -> c_int;
    pub fn xmlStringGetNodeList(doc: *const xmlDoc, value: *const xmlChar) -> *mut xmlNode;
    pub fn xmlStringLenGetNodeList(
        doc: *const xmlDoc,
        value: *const xmlChar,
        len: c_int,
    ) -> *mut xmlNode;
    pub fn xmlEncodeEntitiesReentrant(doc: *mut xmlDoc, input: *const xmlChar) -> *mut xmlChar;
    pub fn xmlEncodeSpecialChars(doc: *const xmlDoc, input: *const xmlChar) -> *mut xmlChar;

    // ---- xmlsave.h ----
    pub fn xmlSaveToBuffer(
        buffer: *mut xmlBuffer,
        encoding: *const c_char,
        options: c_int,
    ) -> *mut xmlSaveCtxt;
    pub fn xmlSaveToIO(
        iowrite: Option<xmlOutputWriteCallback>,
        ioclose: Option<xmlOutputCloseCallback>,
        ioctx: *mut c_void,
        encoding: *const c_char,
        options: c_int,
    ) -> *mut xmlSaveCtxt;
    pub fn xmlSaveDoc(ctxt: *mut xmlSaveCtxt, doc: *mut xmlDoc) -> c_long;
    pub fn xmlSaveTree(ctxt: *mut xmlSaveCtxt, node: *mut xmlNode) -> c_long;
    pub fn xmlSaveFlush(ctxt: *mut xmlSaveCtxt) -> c_int;
    pub fn xmlSaveClose(ctxt: *mut xmlSaveCtxt) -> c_int;
    pub fn xmlSaveFinish(ctxt: *mut xmlSaveCtxt) -> c_int;

    // ---- entities.h, valid.h ----
    pub fn xmlGetDocEntity(doc: *const xmlDoc, name: *const xmlChar) -> *mut xmlEntity;
    pub fn xmlAddDocEntity(
        doc: *mut xmlDoc,
        name: *const xmlChar,
        type_: c_int,
        external_id: *const xmlChar,
        system_id: *const xmlChar,
        content: *const xmlChar,
    ) -> *mut xmlEntity;
    pub fn xmlFreeEntity(entity: *mut xmlEntity);
    pub fn xmlGetID(doc: *mut xmlDoc, id: *const xmlChar) -> *mut xmlAttr;
    pub fn xmlAddID(
        ctxt: *mut xmlValidCtxt,
        doc: *mut xmlDoc,
        value: *const xmlChar,
        attr: *mut xmlAttr,
    ) -> *mut c_void;
    pub fn xmlRemoveID(doc: *mut xmlDoc, attr: *mut xmlAttr) -> c_int;
    pub fn xmlIsID(doc: *mut xmlDoc, elem: *mut xmlNode, attr: *mut xmlAttr) -> c_int;
    pub fn xmlValidateDocument(ctxt: *mut xmlValidCtxt, doc: *mut xmlDoc) -> c_int;
    pub fn xmlFreeValidCtxt(ctxt: *mut xmlValidCtxt);
    pub fn xmlGetDtdNotationDesc(dtd: *mut xmlDtd, name: *const xmlChar) -> *mut xmlNotation;

    // ---- hash.h, dict.h ----
    pub fn xmlHashSize(table: *mut c_void) -> c_int;
    pub fn xmlHashLookup(table: *mut c_void, name: *const xmlChar) -> *mut c_void;
    pub fn xmlHashScan(table: *mut c_void, scanner: Option<xmlHashScanner>, data: *mut c_void);
    pub fn xmlHashRemoveEntry(
        table: *mut c_void,
        name: *const xmlChar,
        dealloc: Option<unsafe extern "C" fn(*mut c_void, *const xmlChar)>,
    ) -> c_int;
    pub fn xmlDictOwns(dict: *mut c_void, str_: *const xmlChar) -> c_int;
    pub fn xmlDictLookup(dict: *mut c_void, name: *const xmlChar, len: c_int) -> *const xmlChar;

    // ---- xmlstring.h ----
    pub fn xmlStrdup(cur: *const xmlChar) -> *mut xmlChar;
    pub fn xmlStrndup(cur: *const xmlChar, len: c_int) -> *mut xmlChar;
    pub fn xmlStrlen(str_: *const xmlChar) -> c_int;
    pub fn xmlStrEqual(str1: *const xmlChar, str2: *const xmlChar) -> c_int;
    pub fn xmlCheckUTF8(utf: *const u8) -> c_int;

    // ---- uri.h ----
    pub fn xmlParseURI(str_: *const c_char) -> *mut xmlURI;
    pub fn xmlCreateURI() -> *mut xmlURI;
    pub fn xmlParseURIReference(uri: *mut xmlURI, str_: *const c_char) -> c_int;
    pub fn xmlFreeURI(uri: *mut xmlURI);
    pub fn xmlURIUnescapeString(
        str_: *const c_char,
        len: c_int,
        target: *mut c_char,
    ) -> *mut c_char;
    pub fn xmlURIEscapeStr(str_: *const xmlChar, list: *const xmlChar) -> *mut xmlChar;
    pub fn xmlBuildURI(uri: *const xmlChar, base: *const xmlChar) -> *mut xmlChar;

    // ---- xpath.h, xpathInternals.h ----
    pub fn xmlXPathNewContext(doc: *mut xmlDoc) -> *mut xmlXPathContext;
    pub fn xmlXPathFreeContext(ctxt: *mut xmlXPathContext);
    pub fn xmlXPathRegisterNs(
        ctxt: *mut xmlXPathContext,
        prefix: *const xmlChar,
        ns_uri: *const xmlChar,
    ) -> c_int;
    pub fn xmlXPathRegisterFuncNS(
        ctxt: *mut xmlXPathContext,
        name: *const xmlChar,
        ns_uri: *const xmlChar,
        f: Option<xmlXPathFunction>,
    ) -> c_int;
    pub fn xmlXPathRegisterFuncLookup(
        ctxt: *mut xmlXPathContext,
        f: Option<
            unsafe extern "C" fn(
                *mut c_void,
                *const xmlChar,
                *const xmlChar,
            ) -> Option<xmlXPathFunction>,
        >,
        func_ctxt: *mut c_void,
    );
    pub fn xmlXPathEval(str_: *const xmlChar, ctx: *mut xmlXPathContext) -> *mut xmlXPathObject;
    pub fn xmlXPathEvalExpression(
        str_: *const xmlChar,
        ctx: *mut xmlXPathContext,
    ) -> *mut xmlXPathObject;
    pub fn xmlXPathFreeObject(obj: *mut xmlXPathObject);
    pub fn xmlXPathNewString(val: *const xmlChar) -> *mut xmlXPathObject;
    pub fn xmlXPathNewFloat(val: c_double) -> *mut xmlXPathObject;
    pub fn xmlXPathNewBoolean(val: c_int) -> *mut xmlXPathObject;
    pub fn xmlXPathNewNodeSet(val: *mut xmlNode) -> *mut xmlXPathObject;
    pub fn xmlXPathNodeSetAdd(cur: *mut xmlNodeSet, val: *mut xmlNode) -> c_int;
    pub fn xmlXPathCastToString(val: *mut xmlXPathObject) -> *mut xmlChar;
    pub fn xmlXPathCastToNumber(val: *mut xmlXPathObject) -> c_double;
    pub fn xmlXPathCastToBoolean(val: *mut xmlXPathObject) -> c_int;
    pub fn xmlXPathCastNodeToString(node: *mut xmlNode) -> *mut xmlChar;
    pub fn xmlXPathOrderDocElems(doc: *mut xmlDoc) -> c_long;

    // ---- xinclude.h, c14n.h ----
    pub fn xmlXIncludeProcessFlags(doc: *mut xmlDoc, flags: c_int) -> c_int;
    pub fn xmlC14NDocSaveTo(
        doc: *mut xmlDoc,
        nodes: *mut xmlNodeSet,
        mode: c_int,
        inclusive_ns_prefixes: *mut *mut xmlChar,
        with_comments: c_int,
        buf: *mut xmlOutputBuffer,
    ) -> c_int;
    pub fn xmlC14NExecute(
        doc: *mut xmlDoc,
        is_visible_callback: Option<
            unsafe extern "C" fn(*mut c_void, *mut xmlNode, *mut xmlNode) -> c_int,
        >,
        user_data: *mut c_void,
        mode: c_int,
        inclusive_ns_prefixes: *mut *mut xmlChar,
        with_comments: c_int,
        buf: *mut xmlOutputBuffer,
    ) -> c_int;

    // ---- xmlschemas.h, relaxng.h ----
    pub fn xmlSchemaNewParserCtxt(url: *const c_char) -> *mut xmlSchemaParserCtxt;
    pub fn xmlSchemaNewMemParserCtxt(
        buffer: *const c_char,
        size: c_int,
    ) -> *mut xmlSchemaParserCtxt;
    pub fn xmlSchemaParse(ctxt: *mut xmlSchemaParserCtxt) -> *mut xmlSchema;
    pub fn xmlSchemaFreeParserCtxt(ctxt: *mut xmlSchemaParserCtxt);
    pub fn xmlSchemaFree(schema: *mut xmlSchema);
    pub fn xmlSchemaNewValidCtxt(schema: *mut xmlSchema) -> *mut xmlSchemaValidCtxt;
    pub fn xmlSchemaFreeValidCtxt(ctxt: *mut xmlSchemaValidCtxt);
    pub fn xmlSchemaSetValidOptions(ctxt: *mut xmlSchemaValidCtxt, options: c_int) -> c_int;
    pub fn xmlSchemaValidateDoc(ctxt: *mut xmlSchemaValidCtxt, doc: *mut xmlDoc) -> c_int;
    pub fn xmlRelaxNGNewParserCtxt(url: *const c_char) -> *mut xmlRelaxNGParserCtxt;
    pub fn xmlRelaxNGNewMemParserCtxt(
        buffer: *const c_char,
        size: c_int,
    ) -> *mut xmlRelaxNGParserCtxt;
    pub fn xmlRelaxNGParse(ctxt: *mut xmlRelaxNGParserCtxt) -> *mut xmlRelaxNG;
    pub fn xmlRelaxNGFreeParserCtxt(ctxt: *mut xmlRelaxNGParserCtxt);
    pub fn xmlRelaxNGFree(schema: *mut xmlRelaxNG);
    pub fn xmlRelaxNGNewValidCtxt(schema: *mut xmlRelaxNG) -> *mut xmlRelaxNGValidCtxt;
    pub fn xmlRelaxNGFreeValidCtxt(ctxt: *mut xmlRelaxNGValidCtxt);
    pub fn xmlRelaxNGValidateDoc(ctxt: *mut xmlRelaxNGValidCtxt, doc: *mut xmlDoc) -> c_int;
}

// ---- the xml extension's expat API (shim/nphp_xml_compat.c) ----

/// php-src's `XML_Parser` of its expat compatibility layer
/// (`shim/nphp_xml_compat.c`).
#[repr(C)]
pub struct nphp_xml_parser {
    _opaque_data: [u8; 0],
}

pub type XmlStartElementHandler = unsafe extern "C" fn(
    user_data: *mut c_void,
    name: *const xmlChar,
    attributes: *const *const xmlChar,
);
pub type XmlEndElementHandler = unsafe extern "C" fn(user_data: *mut c_void, name: *const xmlChar);
pub type XmlCharacterDataHandler =
    unsafe extern "C" fn(user_data: *mut c_void, text: *const xmlChar, length: c_int);
pub type XmlProcessingInstructionHandler =
    unsafe extern "C" fn(user_data: *mut c_void, target: *const xmlChar, data: *const xmlChar);
pub type XmlUnparsedEntityDeclHandler = unsafe extern "C" fn(
    user_data: *mut c_void,
    entity_name: *const xmlChar,
    base: *const xmlChar,
    system_id: *const xmlChar,
    public_id: *const xmlChar,
    notation_name: *const xmlChar,
);
pub type XmlNotationDeclHandler = unsafe extern "C" fn(
    user_data: *mut c_void,
    notation_name: *const xmlChar,
    base: *const xmlChar,
    system_id: *const xmlChar,
    public_id: *const xmlChar,
);
pub type XmlExternalEntityRefHandler = unsafe extern "C" fn(
    parser: *mut nphp_xml_parser,
    open_entity_names: *const xmlChar,
    base: *const xmlChar,
    system_id: *const xmlChar,
    public_id: *const xmlChar,
) -> c_int;
pub type XmlStartNamespaceDeclHandler =
    unsafe extern "C" fn(user_data: *mut c_void, prefix: *const xmlChar, uri: *const xmlChar);
pub type XmlEndNamespaceDeclHandler =
    unsafe extern "C" fn(user_data: *mut c_void, prefix: *const xmlChar);

unsafe extern "C" {
    pub fn nphp_xml_parser_create(separator: *const xmlChar) -> *mut nphp_xml_parser;
    pub fn nphp_xml_set_user_data(parser: *mut nphp_xml_parser, user_data: *mut c_void);
    pub fn nphp_xml_get_user_data(parser: *mut nphp_xml_parser) -> *mut c_void;
    pub fn nphp_xml_set_element_handler(
        parser: *mut nphp_xml_parser,
        start: Option<XmlStartElementHandler>,
        end: Option<XmlEndElementHandler>,
    );
    pub fn nphp_xml_set_character_data_handler(
        parser: *mut nphp_xml_parser,
        handler: Option<XmlCharacterDataHandler>,
    );
    pub fn nphp_xml_set_processing_instruction_handler(
        parser: *mut nphp_xml_parser,
        handler: Option<XmlProcessingInstructionHandler>,
    );
    pub fn nphp_xml_set_default_handler(
        parser: *mut nphp_xml_parser,
        handler: Option<XmlCharacterDataHandler>,
    );
    pub fn nphp_xml_set_unparsed_entity_decl_handler(
        parser: *mut nphp_xml_parser,
        handler: Option<XmlUnparsedEntityDeclHandler>,
    );
    pub fn nphp_xml_set_notation_decl_handler(
        parser: *mut nphp_xml_parser,
        handler: Option<XmlNotationDeclHandler>,
    );
    pub fn nphp_xml_set_external_entity_ref_handler(
        parser: *mut nphp_xml_parser,
        handler: Option<XmlExternalEntityRefHandler>,
    );
    pub fn nphp_xml_set_start_namespace_decl_handler(
        parser: *mut nphp_xml_parser,
        handler: Option<XmlStartNamespaceDeclHandler>,
    );
    pub fn nphp_xml_set_end_namespace_decl_handler(
        parser: *mut nphp_xml_parser,
        handler: Option<XmlEndNamespaceDeclHandler>,
    );
    pub fn nphp_xml_parse(
        parser: *mut nphp_xml_parser,
        data: *const xmlChar,
        data_length: c_int,
        is_final: c_int,
        parse_huge: c_int,
    ) -> c_int;
    pub fn nphp_xml_get_error_code(parser: *mut nphp_xml_parser) -> c_int;
    pub fn nphp_xml_error_string(error_code: c_int) -> *const xmlChar;
    pub fn nphp_xml_get_current_line_number(parser: *mut nphp_xml_parser) -> c_int;
    pub fn nphp_xml_get_current_column_number(parser: *mut nphp_xml_parser) -> c_int;
    pub fn nphp_xml_get_current_byte_index(parser: *mut nphp_xml_parser) -> c_long;
    pub fn nphp_xml_parser_free(parser: *mut nphp_xml_parser);
}

/// The bytes of a NUL-terminated libxml2 string; empty for NULL.
///
/// # Safety
/// `text_pointer` is NULL or a valid NUL-terminated string that outlives
/// the returned slice.
pub unsafe fn read_xml_bytes<'text>(text_pointer: *const xmlChar) -> &'text [u8] {
    if text_pointer.is_null() {
        return &[];
    }
    // SAFETY: the caller promises a NUL-terminated string.
    unsafe { std::ffi::CStr::from_ptr(text_pointer.cast()).to_bytes() }
}

/// Copies a string libxml2 allocated and frees it; `None` for NULL.
///
/// # Safety
/// `text_pointer` is NULL or a NUL-terminated string allocated by
/// libxml2's allocator that nobody else frees.
pub unsafe fn take_xml_string(text_pointer: *mut xmlChar) -> Option<Vec<u8>> {
    if text_pointer.is_null() {
        return None;
    }
    // SAFETY: as promised by the caller.
    unsafe {
        let text_bytes = read_xml_bytes(text_pointer).to_vec();
        nphp_xml_free(text_pointer.cast());
        Some(text_bytes)
    }
}

// ---- xmlwriter.h ----
unsafe extern "C" {
    pub fn xmlNewTextWriter(out: *mut xmlOutputBuffer) -> *mut xmlTextWriter;
    pub fn xmlNewTextWriterFilename(uri: *const c_char, compression: c_int) -> *mut xmlTextWriter;
    pub fn xmlFreeTextWriter(writer: *mut xmlTextWriter);
    pub fn xmlTextWriterStartDocument(
        writer: *mut xmlTextWriter,
        version: *const c_char,
        encoding: *const c_char,
        standalone: *const c_char,
    ) -> c_int;
    pub fn xmlTextWriterEndDocument(writer: *mut xmlTextWriter) -> c_int;
    pub fn xmlTextWriterStartComment(writer: *mut xmlTextWriter) -> c_int;
    pub fn xmlTextWriterEndComment(writer: *mut xmlTextWriter) -> c_int;
    pub fn xmlTextWriterWriteComment(writer: *mut xmlTextWriter, content: *const xmlChar) -> c_int;
    pub fn xmlTextWriterStartElement(writer: *mut xmlTextWriter, name: *const xmlChar) -> c_int;
    pub fn xmlTextWriterStartElementNS(
        writer: *mut xmlTextWriter,
        prefix: *const xmlChar,
        name: *const xmlChar,
        namespace_uri: *const xmlChar,
    ) -> c_int;
    pub fn xmlTextWriterEndElement(writer: *mut xmlTextWriter) -> c_int;
    pub fn xmlTextWriterFullEndElement(writer: *mut xmlTextWriter) -> c_int;
    pub fn xmlTextWriterWriteElement(
        writer: *mut xmlTextWriter,
        name: *const xmlChar,
        content: *const xmlChar,
    ) -> c_int;
    pub fn xmlTextWriterWriteElementNS(
        writer: *mut xmlTextWriter,
        prefix: *const xmlChar,
        name: *const xmlChar,
        namespace_uri: *const xmlChar,
        content: *const xmlChar,
    ) -> c_int;
    pub fn xmlTextWriterWriteRaw(writer: *mut xmlTextWriter, content: *const xmlChar) -> c_int;
    pub fn xmlTextWriterWriteString(writer: *mut xmlTextWriter, content: *const xmlChar) -> c_int;
    pub fn xmlTextWriterStartAttribute(writer: *mut xmlTextWriter, name: *const xmlChar) -> c_int;
    pub fn xmlTextWriterStartAttributeNS(
        writer: *mut xmlTextWriter,
        prefix: *const xmlChar,
        name: *const xmlChar,
        namespace_uri: *const xmlChar,
    ) -> c_int;
    pub fn xmlTextWriterEndAttribute(writer: *mut xmlTextWriter) -> c_int;
    pub fn xmlTextWriterWriteAttribute(
        writer: *mut xmlTextWriter,
        name: *const xmlChar,
        content: *const xmlChar,
    ) -> c_int;
    pub fn xmlTextWriterWriteAttributeNS(
        writer: *mut xmlTextWriter,
        prefix: *const xmlChar,
        name: *const xmlChar,
        namespace_uri: *const xmlChar,
        content: *const xmlChar,
    ) -> c_int;
    pub fn xmlTextWriterStartPI(writer: *mut xmlTextWriter, target: *const xmlChar) -> c_int;
    pub fn xmlTextWriterEndPI(writer: *mut xmlTextWriter) -> c_int;
    pub fn xmlTextWriterWritePI(
        writer: *mut xmlTextWriter,
        target: *const xmlChar,
        content: *const xmlChar,
    ) -> c_int;
    pub fn xmlTextWriterStartCDATA(writer: *mut xmlTextWriter) -> c_int;
    pub fn xmlTextWriterEndCDATA(writer: *mut xmlTextWriter) -> c_int;
    pub fn xmlTextWriterWriteCDATA(writer: *mut xmlTextWriter, content: *const xmlChar) -> c_int;
    pub fn xmlTextWriterStartDTD(
        writer: *mut xmlTextWriter,
        name: *const xmlChar,
        public_id: *const xmlChar,
        system_id: *const xmlChar,
    ) -> c_int;
    pub fn xmlTextWriterEndDTD(writer: *mut xmlTextWriter) -> c_int;
    pub fn xmlTextWriterWriteDTD(
        writer: *mut xmlTextWriter,
        name: *const xmlChar,
        public_id: *const xmlChar,
        system_id: *const xmlChar,
        subset: *const xmlChar,
    ) -> c_int;
    pub fn xmlTextWriterStartDTDElement(writer: *mut xmlTextWriter, name: *const xmlChar) -> c_int;
    pub fn xmlTextWriterEndDTDElement(writer: *mut xmlTextWriter) -> c_int;
    pub fn xmlTextWriterWriteDTDElement(
        writer: *mut xmlTextWriter,
        name: *const xmlChar,
        content: *const xmlChar,
    ) -> c_int;
    pub fn xmlTextWriterStartDTDAttlist(writer: *mut xmlTextWriter, name: *const xmlChar) -> c_int;
    pub fn xmlTextWriterEndDTDAttlist(writer: *mut xmlTextWriter) -> c_int;
    pub fn xmlTextWriterWriteDTDAttlist(
        writer: *mut xmlTextWriter,
        name: *const xmlChar,
        content: *const xmlChar,
    ) -> c_int;
    pub fn xmlTextWriterStartDTDEntity(
        writer: *mut xmlTextWriter,
        is_parameter: c_int,
        name: *const xmlChar,
    ) -> c_int;
    pub fn xmlTextWriterEndDTDEntity(writer: *mut xmlTextWriter) -> c_int;
    pub fn xmlTextWriterWriteDTDEntity(
        writer: *mut xmlTextWriter,
        is_parameter: c_int,
        name: *const xmlChar,
        public_id: *const xmlChar,
        system_id: *const xmlChar,
        notation_name: *const xmlChar,
        content: *const xmlChar,
    ) -> c_int;
    pub fn xmlTextWriterSetIndent(writer: *mut xmlTextWriter, indent: c_int) -> c_int;
    pub fn xmlTextWriterSetIndentString(
        writer: *mut xmlTextWriter,
        indent_text: *const xmlChar,
    ) -> c_int;
    pub fn xmlTextWriterFlush(writer: *mut xmlTextWriter) -> c_int;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_serializes_a_document() {
        let source_text = b"<root a=\"1\"><child>text</child></root>";
        // SAFETY: plain libxml2 calls on a document this test owns.
        unsafe {
            xmlInitParser();
            let parsed_document = xmlReadMemory(
                source_text.as_ptr().cast(),
                source_text.len() as c_int,
                std::ptr::null(),
                std::ptr::null(),
                0,
            );
            assert!(!parsed_document.is_null());
            let root_node = xmlDocGetRootElement(parsed_document);
            assert_eq!(read_xml_bytes((*root_node).name), b"root");
            let mut output_pointer: *mut xmlChar = std::ptr::null_mut();
            let mut output_size: c_int = 0;
            xmlDocDumpFormatMemoryEnc(
                parsed_document,
                &mut output_pointer,
                &mut output_size,
                std::ptr::null(),
                0,
            );
            let output_bytes = take_xml_string(output_pointer).unwrap_or_default();
            assert_eq!(
                output_bytes,
                b"<?xml version=\"1.0\"?>\n<root a=\"1\"><child>text</child></root>\n"
            );
            xmlFreeDoc(parsed_document);
        }
    }
}

// ---- dom xpath ----
unsafe extern "C" {
    pub fn nphp_xpath_get_node(ctx: *mut xmlXPathContext) -> *mut xmlNode;
    pub fn nphp_xpath_get_namespaces(
        ctx: *mut xmlXPathContext,
        ns_count: *mut c_int,
    ) -> *mut *mut xmlNs;
    pub fn nphp_xpath_parser_get_function_name(ctxt: *mut xmlXPathParserContext) -> *const xmlChar;
    pub fn nphp_xpath_parser_get_function_uri(ctxt: *mut xmlXPathParserContext) -> *const xmlChar;
}

// ---- simplexml ----

unsafe extern "C" {
    pub fn xmlReadFile(url: *const c_char, encoding: *const c_char, options: c_int) -> *mut xmlDoc;
    pub fn xmlNewChild(
        parent: *mut xmlNode,
        ns: *mut xmlNs,
        name: *const xmlChar,
        content: *const xmlChar,
    ) -> *mut xmlNode;
    pub fn xmlNewTextChild(
        parent: *mut xmlNode,
        ns: *mut xmlNs,
        name: *const xmlChar,
        content: *const xmlChar,
    ) -> *mut xmlNode;
}

// ---- dom node ----

unsafe extern "C" {
    pub fn xmlOutputBufferCreateFilename(
        uri: *const c_char,
        encoder: *mut xmlCharEncodingHandler,
        compression: c_int,
    ) -> *mut xmlOutputBuffer;
}

// ---- the reader (getimagesize()'s SVG handler) ----

/// libxml2's `xmlTextReader`, opaque.
#[repr(C)]
pub struct xmlTextReader {
    _opaque_data: [u8; 0],
}

unsafe extern "C" {
    pub fn xmlReaderForMemory(
        buffer: *const c_char,
        size: c_int,
        url: *const c_char,
        encoding: *const c_char,
        options: c_int,
    ) -> *mut xmlTextReader;
    pub fn xmlTextReaderRead(reader: *mut xmlTextReader) -> c_int;
    pub fn xmlTextReaderNodeType(reader: *mut xmlTextReader) -> c_int;
    pub fn xmlTextReaderConstLocalName(reader: *mut xmlTextReader) -> *const xmlChar;
    pub fn xmlTextReaderGetAttribute(
        reader: *mut xmlTextReader,
        name: *const xmlChar,
    ) -> *mut xmlChar;
    pub fn xmlFreeTextReader(reader: *mut xmlTextReader);
}
