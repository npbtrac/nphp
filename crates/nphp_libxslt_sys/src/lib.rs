//! Bindings to the vendored libxslt 1.1.45 and libexslt 0.8.25
//! (`libxslt-1.1.45/`), built statically by `build.rs` against
//! `nphp_libxml2_sys`.

#![allow(non_camel_case_types, non_snake_case, non_upper_case_globals)]
#![allow(clippy::missing_safety_doc)]

use std::ffi::{c_char, c_int, c_long, c_void};

use nphp_libxml2_sys::{xmlChar, xmlDoc, xmlXPathFunction, xmlXPathParserContext};

// Linking libxml2 is this crate's job too: libxslt calls into it.
pub use nphp_libxml2_sys as libxml2_binding;

/// The version libxslt reports (`LIBXSLT_VERSION`).
pub const LIBXSLT_VERSION_NUMBER: i64 = 10145;
/// `LIBXSLT_DOTTED_VERSION`.
pub const LIBXSLT_DOTTED_VERSION_TEXT: &str = "1.1.45";
/// The version libexslt reports (`LIBEXSLT_VERSION`).
pub const LIBEXSLT_VERSION_NUMBER: i64 = 825;
/// `LIBEXSLT_DOTTED_VERSION`.
pub const LIBEXSLT_DOTTED_VERSION_TEXT: &str = "0.8.25";

/// A compiled stylesheet (`xsltStylesheet`); its fields are reached
/// through the shim.
pub enum xsltStylesheet {}

/// A transformation's state (`xsltTransformContext`).
pub enum xsltTransformContext {}

/// Security preferences (`xsltSecurityPrefs`).
pub enum xsltSecurityPrefs {}

/// `xsltSecurityCheck`.
pub type xsltSecurityCheck = unsafe extern "C" fn(
    sec: *mut xsltSecurityPrefs,
    ctxt: *mut xsltTransformContext,
    value: *const c_char,
) -> c_int;

// `xsltSecurityOption`.
pub const XSLT_SECPREF_READ_FILE: c_int = 1;
pub const XSLT_SECPREF_WRITE_FILE: c_int = 2;
pub const XSLT_SECPREF_CREATE_DIRECTORY: c_int = 3;
pub const XSLT_SECPREF_READ_NETWORK: c_int = 4;
pub const XSLT_SECPREF_WRITE_NETWORK: c_int = 5;

unsafe extern "C" {
    pub static xsltMaxDepth: c_int;
    pub static xsltMaxVars: c_int;

    pub fn xsltFreeStylesheet(style: *mut xsltStylesheet);
    pub fn xsltNewTransformContext(
        style: *mut xsltStylesheet,
        doc: *mut xmlDoc,
    ) -> *mut xsltTransformContext;
    pub fn xsltFreeTransformContext(ctxt: *mut xsltTransformContext);
    pub fn xsltQuoteOneUserParam(
        ctxt: *mut xsltTransformContext,
        name: *const xmlChar,
        value: *const xmlChar,
    ) -> c_int;
    pub fn xsltRegisterExtFunction(
        ctxt: *mut xsltTransformContext,
        name: *const xmlChar,
        uri: *const xmlChar,
        function: Option<xmlXPathFunction>,
    ) -> c_int;
    pub fn xsltSaveResultToString(
        doc_txt_ptr: *mut *mut xmlChar,
        doc_txt_len: *mut c_int,
        result: *mut xmlDoc,
        style: *mut xsltStylesheet,
    ) -> c_int;
    pub fn xsltSaveResultToFilename(
        uri: *const c_char,
        result: *mut xmlDoc,
        style: *mut xsltStylesheet,
        compression: c_int,
    ) -> c_int;
    pub fn xsltNewSecurityPrefs() -> *mut xsltSecurityPrefs;
    pub fn xsltFreeSecurityPrefs(sec: *mut xsltSecurityPrefs);
    pub fn xsltSetSecurityPrefs(
        sec: *mut xsltSecurityPrefs,
        option: c_int,
        func: Option<xsltSecurityCheck>,
    ) -> c_int;
    pub fn xsltSetCtxtSecurityPrefs(
        sec: *mut xsltSecurityPrefs,
        ctxt: *mut xsltTransformContext,
    ) -> c_int;
    pub fn xsltSecurityForbid(
        sec: *mut xsltSecurityPrefs,
        ctxt: *mut xsltTransformContext,
        value: *const c_char,
    ) -> c_int;

    // shim/nphp_libxslt_shim.c
    pub fn nphp_xslt_initialize(
        string_function: Option<xmlXPathFunction>,
        object_function: Option<xmlXPathFunction>,
    );
    pub fn nphp_xslt_parse_stylesheet(doc: *mut xmlDoc) -> *mut xsltStylesheet;
    pub fn nphp_xslt_stylesheet_get_document(style: *mut xsltStylesheet) -> *mut xmlDoc;
    pub fn nphp_xslt_context_set_private(
        ctxt: *mut xsltTransformContext,
        private_data: *mut c_void,
    );
    pub fn nphp_xslt_context_set_options(
        ctxt: *mut xsltTransformContext,
        is_xinclude: c_int,
        max_template_depth: c_long,
        max_template_vars: c_long,
    );
    pub fn nphp_xslt_parser_get_private(ctxt: *mut xmlXPathParserContext) -> *mut c_void;
    pub fn nphp_xslt_parser_get_main_document(ctxt: *mut xmlXPathParserContext) -> *mut xmlDoc;
    pub fn nphp_xslt_parser_get_context_document(ctxt: *mut xmlXPathParserContext) -> *mut xmlDoc;
    pub fn nphp_xslt_apply_stylesheet(
        style: *mut xsltStylesheet,
        doc: *mut xmlDoc,
        ctxt: *mut xsltTransformContext,
        profile_path: *const c_char,
    ) -> *mut xmlDoc;
}
