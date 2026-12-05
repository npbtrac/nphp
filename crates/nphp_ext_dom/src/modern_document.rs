//! `Dom\\XMLDocument`, `Dom\\HTMLDocument` and `Dom\\Implementation`:
//! making, loading and saving modern documents, and the document
//! methods that differ from the classic DOM's, ported from php-src's
//! `xml_document.c`, `html_document.c`, `domimplementation.c` and
//! `document.c`.

use std::ffi::{c_char, c_int};

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpString, PhpValue,
};
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlDoc, xmlNode, xmlNs};

use crate::document::{LoadMode, ParsedDocument, parse_document, read_this_document};
use crate::dom_object::{
    DocumentHolder, DocumentProps, DomObject, INVALID_CHARACTER_ERR, INVALID_STATE_ERR,
    NAMESPACE_ERR, SYNTAX_ERR, WRONG_DOCUMENT_ERR, XML_NAMESPACE_URI, XMLNS_NAMESPACE_URI,
    create_dom_exception, create_node_value, describe_error_code, finish_libxml_call, make_c_text,
    read_node_argument, read_text, read_this_node, run_libxml,
};
use crate::namespace_map::{find_html_namespace, find_mapped_namespace, mark_modern_document};
use crate::xml_serializer::{SerializeFailure, serialize_xml_node};

/// php-src's `LIBXML_HTML_NOIMPLIED`.
const HTML_PARSE_NOIMPLIED: i64 = 1 << 13;
/// php-src's `LIBXML_COMPACT`.
const XML_PARSE_COMPACT: i64 = 1 << 16;
/// php-src's `LIBXML_NOERROR`.
const XML_PARSE_NOERROR: i64 = 1 << 5;
/// `Dom\\HTML_NO_DEFAULT_NS`.
const HTML_NO_DEFAULT_NS: i64 = 1 << 31;
/// php-src's `LIBXML_SAVE_NOEMPTYTAG`.
const SAVE_NO_EMPTY_TAG: i64 = 1 << 2;
/// libxml2's `XML_SAVE_NO_DECL`.
const XML_SAVE_NO_DECL: i64 = 1 << 1;
/// libxml2's `XML_PARSE_IGNORE_ENC`.
pub(crate) const XML_PARSE_IGNORE_ENC: c_int = 1 << 21;
/// libxml2's `XML_SAVE_FORMAT`.
const XML_SAVE_FORMAT: c_int = 1;

unsafe extern "C" {
    fn xmlOutputBufferWrite(
        output_buffer: *mut libxml2_sys::xmlOutputBuffer,
        written_length: c_int,
        written_bytes: *const c_char,
    ) -> c_int;
}

fn create_strict_error(native_context: &mut dyn NativeContext, error_code: i64) -> NativeError {
    create_dom_exception(native_context, error_code, describe_error_code(error_code))
}

/// php-src's `php_dom_instantiate_object_helper()` for a new modern
/// document.
fn create_document_object(
    native_context: &mut dyn NativeContext,
    class_name: &str,
    document_pointer: *mut xmlDoc,
) -> NativeResult {
    mark_modern_document(document_pointer);
    let document_object = match native_context.create_bare_object(class_name) {
        Ok(document_object) => document_object,
        Err(native_error) => {
            // SAFETY: nobody else holds the new document.
            unsafe { libxml2_sys::xmlFreeDoc(document_pointer) };
            return Err(native_error);
        }
    };
    let document_holder = DocumentHolder::create_holder(document_pointer);
    *document_holder.document_props.borrow_mut() = DocumentProps::default();
    if let Some(document_dom) = DomObject::find_dom_object(&document_object) {
        document_dom.attach_node(document_pointer.cast(), Some(document_holder));
    }
    Ok(PhpValue::Object(document_object))
}

fn set_document_encoding(document_pointer: *mut xmlDoc, encoding_bytes: &[u8]) {
    let encoding_c = make_c_text(encoding_bytes);
    // SAFETY: a live document; the old string is freed.
    unsafe {
        if !(*document_pointer).encoding.is_null() {
            libxml2_sys::nphp_xml_free((*document_pointer).encoding.cast_mut().cast());
        }
        (*document_pointer).encoding = libxml2_sys::xmlStrdup(encoding_c.as_ptr().cast());
    }
}

// ---- Dom\XMLDocument ----

/// `Dom\\XMLDocument::createEmpty()`.
pub(crate) fn run_xml_document_create_empty(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let version_text = native_context
        .read_optional_string_argument(0)
        .unwrap_or_else(|| PhpString::from("1.0"));
    let encoding_text = native_context
        .read_optional_string_argument(1)
        .unwrap_or_else(|| PhpString::from("UTF-8"));
    if encoding_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "encoding",
            "must not contain any null bytes",
        ));
    }
    let encoding_c = make_c_text(encoding_text.get_byte_slice());
    // SAFETY: plain libxml2 calls.
    unsafe {
        let encoding_handler = libxml2_sys::xmlFindCharEncodingHandler(encoding_c.as_ptr());
        if encoding_handler.is_null() {
            return Err(native_context.create_argument_error(
                "ValueError",
                2,
                "encoding",
                "is not a valid document encoding",
            ));
        }
        libxml2_sys::xmlCharEncCloseFunc(encoding_handler);
        let version_c = make_c_text(version_text.get_byte_slice());
        let document_pointer = libxml2_sys::xmlNewDoc(version_c.as_ptr().cast());
        if document_pointer.is_null() {
            return Err(create_strict_error(native_context, INVALID_STATE_ERR));
        }
        set_document_encoding(document_pointer, encoding_text.get_byte_slice());
        create_document_object(native_context, "Dom\\XMLDocument", document_pointer)
    }
}

/// php-src's `check_options_validity()` of `xml_document.c`.
fn check_xml_options(
    native_context: &mut dyn NativeContext,
    parse_options: i64,
) -> Result<(), NativeError> {
    let valid_options = libxml2_sys::XML_PARSE_RECOVER
        | libxml2_sys::XML_PARSE_NOENT
        | (1 << 23)
        | libxml2_sys::XML_PARSE_DTDLOAD
        | libxml2_sys::XML_PARSE_DTDATTR
        | libxml2_sys::XML_PARSE_DTDVALID
        | libxml2_sys::XML_PARSE_NOERROR
        | libxml2_sys::XML_PARSE_NOWARNING
        | libxml2_sys::XML_PARSE_NOBLANKS
        | libxml2_sys::XML_PARSE_XINCLUDE
        | libxml2_sys::XML_PARSE_NSCLEAN
        | libxml2_sys::XML_PARSE_NOCDATA
        | libxml2_sys::XML_PARSE_NONET
        | libxml2_sys::XML_PARSE_PEDANTIC
        | (1 << 16)
        | (1 << 19)
        | (1 << 22);
    if (parse_options & !(valid_options as i64)) != 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "options",
            "contains invalid flags (allowed flags: LIBXML_RECOVER, LIBXML_NOENT, LIBXML_NO_XXE, \
             LIBXML_DTDLOAD, LIBXML_DTDATTR, LIBXML_DTDVALID, LIBXML_NOERROR, LIBXML_NOWARNING, \
             LIBXML_NOBLANKS, LIBXML_XINCLUDE, LIBXML_NSCLEAN, LIBXML_NOCDATA, LIBXML_NONET, \
             LIBXML_PEDANTIC, LIBXML_COMPACT, LIBXML_PARSEHUGE, LIBXML_BIGLINES)",
        ));
    }
    Ok(())
}

/// php-src's `load_from_helper()` of `xml_document.c`.
fn load_xml_document(native_context: &mut dyn NativeContext, load_mode: LoadMode) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let parse_options = native_context.read_optional_int_argument(1).unwrap_or(0);
    let override_encoding = match native_context.read_argument(2).resolve_reference() {
        PhpValue::String(encoding_text) => Some(encoding_text),
        _ => None,
    };
    let parameter_name = if load_mode == LoadMode::FromFile {
        "path"
    } else {
        "source"
    };
    if load_mode == LoadMode::FromFile && source_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            parameter_name,
            "must not contain any null bytes",
        ));
    }
    if source_text.get_length() == 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            parameter_name,
            "must not be empty",
        ));
    }
    if source_text.get_length() > i32::MAX as usize {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            parameter_name,
            "is too long",
        ));
    }
    let source_bytes = source_text.get_byte_slice();
    if load_mode == LoadMode::FromFile
        && source_bytes
            .windows(3)
            .any(|window_bytes| window_bytes == b"%00")
    {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            parameter_name,
            "must not contain percent-encoded NUL bytes",
        ));
    }
    check_xml_options(native_context, parse_options)?;
    let mut parse_options = parse_options as c_int;
    let mut encoding_handler = std::ptr::null_mut();
    if let Some(override_encoding) = &override_encoding {
        if override_encoding.get_byte_slice().contains(&0) {
            return Err(native_context.create_argument_error(
                "ValueError",
                3,
                "overrideEncoding",
                "must not contain any null bytes",
            ));
        }
        let encoding_c = make_c_text(override_encoding.get_byte_slice());
        // SAFETY: a plain libxml2 lookup.
        encoding_handler = unsafe { libxml2_sys::xmlFindCharEncodingHandler(encoding_c.as_ptr()) };
        if encoding_handler.is_null() {
            return Err(native_context.create_argument_error(
                "ValueError",
                3,
                "overrideEncoding",
                "must be a valid document encoding",
            ));
        }
        parse_options |= XML_PARSE_IGNORE_ENC;
    }
    let parsed_document = parse_document(
        native_context,
        &DocumentProps::default(),
        load_mode,
        source_bytes,
        parse_options,
        encoding_handler,
    );
    if let Some(native_error) = nphp_ext_libxml::take_callback_error(native_context) {
        if let ParsedDocument::Parsed(document_pointer) = parsed_document {
            // SAFETY: nobody holds the new document.
            unsafe { libxml2_sys::xmlFreeDoc(document_pointer) };
        }
        return Err(native_error);
    }
    let document_pointer = match parsed_document {
        ParsedDocument::Parsed(document_pointer) => document_pointer,
        ParsedDocument::Malformed => {
            return Err(create_dom_exception(
                native_context,
                SYNTAX_ERR,
                "XML fragment is not well-formed",
            ));
        }
        ParsedDocument::NotParsed => {
            if load_mode == LoadMode::FromFile {
                return Err(NativeError::create_throw(
                    "Exception",
                    format!(
                        "Cannot open file '{}'",
                        String::from_utf8_lossy(source_bytes)
                    ),
                ));
            }
            return Err(create_strict_error(native_context, INVALID_STATE_ERR));
        }
    };
    // SAFETY: the new document.
    unsafe {
        if (*document_pointer).encoding.is_null() {
            let encoding_bytes = match &override_encoding {
                Some(override_encoding) => override_encoding.get_byte_slice().to_vec(),
                None => b"UTF-8".to_vec(),
            };
            set_document_encoding(document_pointer, &encoding_bytes);
        }
        if load_mode == LoadMode::FromFile && !(*document_pointer).URL.is_null() {
            let url_bytes = read_text((*document_pointer).URL).to_vec();
            if !is_stream_path(&url_bytes) && !url_bytes.starts_with(b"file:/") {
                let mut new_url = b"file://".to_vec();
                new_url.extend_from_slice(&url_bytes);
                let url_c = make_c_text(&new_url);
                libxml2_sys::nphp_xml_free((*document_pointer).URL.cast_mut().cast());
                (*document_pointer).URL = libxml2_sys::xmlStrdup(url_c.as_ptr().cast());
            }
        }
    }
    mark_modern_document(document_pointer);
    crate::namespace_map::mark_subtree_namespaces(document_pointer, document_pointer.cast());
    create_document_object(native_context, "Dom\\XMLDocument", document_pointer)
}

/// php-src's `php_is_stream_path()`: a `scheme://` path.
fn is_stream_path(path_bytes: &[u8]) -> bool {
    let scheme_length = path_bytes
        .iter()
        .take_while(|path_byte| {
            path_byte.is_ascii_alphanumeric() || matches!(path_byte, b'+' | b'-' | b'.')
        })
        .count();
    scheme_length > 0 && path_bytes[scheme_length..].starts_with(b"://")
}

pub(crate) fn run_xml_document_create_from_string(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    load_xml_document(native_context, LoadMode::FromString)
}

pub(crate) fn run_xml_document_create_from_file(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    load_xml_document(native_context, LoadMode::FromFile)
}

/// Runs the XML serializer with libxml2's `xmlSaveNoEmptyTags` set as
/// asked.
fn serialize_with_options(
    native_context: &mut dyn NativeContext,
    node_pointer: *mut xmlNode,
    save_options: c_int,
    is_formatted: bool,
    no_empty_tags: bool,
) -> Result<Option<Vec<u8>>, NativeError> {
    // SAFETY: a live node of a live document.
    let encoding_pointer = unsafe {
        let document_pointer = (*node_pointer).doc;
        if document_pointer.is_null() {
            std::ptr::null()
        } else {
            (*document_pointer).encoding
        }
    };
    let serialize_result = run_libxml(native_context, || {
        // SAFETY: the setting is restored.
        unsafe {
            let old_setting = libxml2_sys::nphp_set_save_no_empty_tags(c_int::from(no_empty_tags));
            let serialize_result = serialize_xml_node(
                node_pointer,
                save_options,
                is_formatted,
                false,
                encoding_pointer,
            );
            libxml2_sys::nphp_set_save_no_empty_tags(old_setting);
            serialize_result
        }
    });
    match serialize_result {
        Ok(output_bytes) => Ok(Some(output_bytes)),
        Err(SerializeFailure::TooDeep) => Err(NativeError::create_throw(
            "Error",
            "Maximum call stack size reached. Infinite recursion?",
        )),
        Err(SerializeFailure::Failed) => Ok(None),
    }
}

/// `saveXml()` of the modern documents (php-src's
/// `dom_document_save_xml()` with the modern handlers).
pub(crate) fn run_modern_save_xml(native_context: &mut dyn NativeContext) -> NativeResult {
    let save_options = native_context.read_optional_int_argument(1).unwrap_or(0);
    let (this_object, document_pointer) = read_this_document(native_context)?;
    let is_formatted = this_object.read_payload().read_props().format_output;
    let no_empty_tags = (save_options & SAVE_NO_EMPTY_TAG) != 0;
    let saved_node = match native_context.read_argument(0).resolve_reference() {
        PhpValue::Object(_) => Some(read_node_argument(native_context, 0)?.1),
        _ => None,
    };
    let serialize_result = match saved_node {
        Some(node_pointer) => {
            // SAFETY: a live node.
            if unsafe { (*node_pointer).doc } != document_pointer {
                return Err(create_strict_error(native_context, WRONG_DOCUMENT_ERR));
            }
            serialize_with_options(native_context, node_pointer, 0, is_formatted, no_empty_tags)?
        }
        None => {
            let mut converted_options = 0;
            if (save_options & XML_SAVE_NO_DECL) != 0 {
                converted_options |= XML_SAVE_NO_DECL as c_int;
            }
            if is_formatted {
                converted_options |= XML_SAVE_FORMAT;
            }
            serialize_with_options(
                native_context,
                document_pointer.cast(),
                converted_options,
                is_formatted,
                no_empty_tags,
            )?
        }
    };
    let call_result = match serialize_result {
        Some(output_bytes) => Ok(PhpValue::String(PhpString::from(output_bytes))),
        None => {
            native_context.report_warning("Could not save document");
            Ok(PhpValue::Bool(false))
        }
    };
    finish_libxml_call(native_context, call_result)
}

/// Writes bytes to a file through libxml2's output (PHP's streams):
/// the count, or -1.
fn write_output_file(
    native_context: &mut dyn NativeContext,
    file_bytes: &[u8],
    output_bytes: &[u8],
) -> i64 {
    let file_c = make_c_text(file_bytes);
    run_libxml(native_context, || {
        // SAFETY: plain libxml2 output calls; the buffer is closed here.
        unsafe {
            let output_buffer = libxml2_sys::xmlOutputBufferCreateFilename(
                file_c.as_ptr(),
                std::ptr::null_mut(),
                0,
            );
            if output_buffer.is_null() {
                return -1;
            }
            for chunk_bytes in output_bytes.chunks(i32::MAX as usize) {
                if xmlOutputBufferWrite(
                    output_buffer,
                    chunk_bytes.len() as c_int,
                    chunk_bytes.as_ptr().cast(),
                ) < 0
                {
                    libxml2_sys::xmlOutputBufferClose(output_buffer);
                    return -1;
                }
            }
            let close_result = libxml2_sys::xmlOutputBufferClose(output_buffer);
            if close_result < 0 {
                -1
            } else {
                output_bytes.len() as i64
            }
        }
    })
}

fn read_file_argument(native_context: &mut dyn NativeContext) -> Result<PhpString, NativeError> {
    let file_name = native_context.read_string_argument(0);
    if file_name.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "filename",
            "must not contain any null bytes",
        ));
    }
    if file_name.get_length() == 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "filename",
            "must not be empty",
        ));
    }
    Ok(file_name)
}

/// `saveXmlFile()` (php-src's `DOMDocument::save()` with the modern
/// handlers).
pub(crate) fn run_modern_save_xml_file(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_name = read_file_argument(native_context)?;
    let save_options = native_context.read_optional_int_argument(1).unwrap_or(0);
    let (this_object, document_pointer) = read_this_document(native_context)?;
    let is_formatted = this_object.read_payload().read_props().format_output;
    let no_empty_tags = (save_options & SAVE_NO_EMPTY_TAG) != 0;
    let Some(output_bytes) = serialize_with_options(
        native_context,
        document_pointer.cast(),
        0,
        is_formatted,
        no_empty_tags,
    )?
    else {
        return finish_libxml_call(native_context, Ok(PhpValue::Bool(false)));
    };
    let written_count =
        write_output_file(native_context, file_name.get_byte_slice(), &output_bytes);
    let call_result = if written_count < 0 {
        Ok(PhpValue::Bool(false))
    } else {
        Ok(PhpValue::Int(written_count))
    };
    finish_libxml_call(native_context, call_result)
}

// ---- Dom\HTMLDocument ----

/// `Dom\\HTMLDocument::createEmpty()`.
pub(crate) fn run_html_document_create_empty(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let encoding_text = native_context
        .read_optional_string_argument(0)
        .unwrap_or_else(|| PhpString::from("UTF-8"));
    if encoding_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "encoding",
            "must not contain any null bytes",
        ));
    }
    if find_lexbor_encoding(encoding_text.get_byte_slice()).is_none() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "encoding",
            "must be a valid document encoding",
        ));
    }
    let document_pointer = crate::html_parser::create_html_document();
    if document_pointer.is_null() {
        return Err(create_strict_error(native_context, INVALID_STATE_ERR));
    }
    set_document_encoding(document_pointer, encoding_text.get_byte_slice());
    create_document_object(native_context, "Dom\\HTMLDocument", document_pointer)
}

/// lexbor's canonical name of an encoding, if it knows it.
fn find_lexbor_encoding(encoding_bytes: &[u8]) -> Option<Vec<u8>> {
    // SAFETY: the bytes outlive the call; lexbor returns a static name.
    unsafe {
        let name_pointer = nphp_lexbor_sys::nphp_html_find_encoding(
            crate::dom_object::read_byte_pointer(encoding_bytes),
            encoding_bytes.len(),
        );
        if name_pointer.is_null() {
            None
        } else {
            Some(nphp_ext_libxml::read_c_bytes(name_pointer).to_vec())
        }
    }
}

/// php-src's `check_options_validity()` of `html_document.c`.
fn check_html_options(
    native_context: &mut dyn NativeContext,
    parse_options: i64,
) -> Result<(), NativeError> {
    let valid_options =
        XML_PARSE_NOERROR | XML_PARSE_COMPACT | HTML_PARSE_NOIMPLIED | HTML_NO_DEFAULT_NS;
    if (parse_options & !valid_options) != 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "options",
            "contains invalid flags (allowed flags: LIBXML_NOERROR, LIBXML_COMPACT, \
             LIBXML_HTML_NOIMPLIED, Dom\\HTML_NO_DEFAULT_NS)",
        ));
    }
    Ok(())
}

/// The first child element of `parent_node` named `child_name`
/// (php-src's `dom_search_child()`).
fn find_named_child(parent_node: *mut xmlNode, child_name: &[u8]) -> *mut xmlNode {
    if parent_node.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: walking live children.
    unsafe {
        let mut child_node = (*parent_node).children;
        while !child_node.is_null() {
            if (*child_node).type_ == libxml2_sys::XML_ELEMENT_NODE
                && read_text((*child_node).name) == child_name
            {
                return child_node;
            }
            child_node = (*child_node).next;
        }
    }
    std::ptr::null_mut()
}

/// php-src's `dom_place_remove_element_and_hoist_children()`.
fn hoist_named_child(parent_node: *mut xmlNode, child_name: &[u8]) {
    let found_node = find_named_child(parent_node, child_name);
    if found_node.is_null() {
        return;
    }
    // SAFETY: moving live children of a node that is then freed.
    unsafe {
        libxml2_sys::xmlUnlinkNode(found_node);
        let mut child_node = (*found_node).children;
        while !child_node.is_null() {
            libxml2_sys::xmlUnlinkNode(child_node);
            libxml2_sys::xmlAddChild(parent_node, child_node);
            child_node = (*found_node).children;
        }
        libxml2_sys::xmlFreeNode(found_node);
    }
}

/// Parses and wraps an HTML document (the shared part of
/// `createFromString()` and `createFromFile()`).
fn finish_html_document(
    native_context: &mut dyn NativeContext,
    source_bytes: &[u8],
    parse_options: i64,
    override_encoding: Option<&[u8]>,
    input_name: &[u8],
    document_url: Option<Vec<u8>>,
) -> NativeResult {
    let html_no_implied = (parse_options & HTML_PARSE_NOIMPLIED) != 0;
    // php-src's `dom_should_register_error_handlers()` also skips the
    // reporting when warnings are neither shown nor handled, which
    // changes nothing visible.
    let reports_errors = (parse_options & XML_PARSE_NOERROR) == 0;
    let Some(parsed_html) = crate::html_parser::parse_html_document(
        native_context,
        source_bytes,
        override_encoding,
        input_name,
        html_no_implied,
        reports_errors,
        (parse_options & HTML_NO_DEFAULT_NS) == 0,
    ) else {
        return Err(create_strict_error(native_context, INVALID_STATE_ERR));
    };
    let document_pointer = parsed_html.document_pointer;
    if html_no_implied {
        let html_node = find_named_child(document_pointer.cast(), b"html");
        if !parsed_html.has_explicit_head_tag {
            hoist_named_child(html_node, b"head");
        }
        if !parsed_html.has_explicit_body_tag {
            hoist_named_child(html_node, b"body");
        }
        if !parsed_html.has_explicit_html_tag {
            hoist_named_child(document_pointer.cast(), b"html");
        }
    }
    set_document_encoding(document_pointer, &parsed_html.encoding_name);
    if let Some(document_url) = document_url {
        let url_c = make_c_text(&document_url);
        // SAFETY: the new document.
        unsafe {
            (*document_pointer).URL = libxml2_sys::xmlStrdup(url_c.as_ptr().cast());
        }
    }
    crate::namespace_map::write_quirks_mode(document_pointer, parsed_html.quirks_mode);
    create_document_object(native_context, "Dom\\HTMLDocument", document_pointer)
}

/// The override encoding argument (argument 2), checked.
fn read_override_encoding(
    native_context: &mut dyn NativeContext,
) -> Result<Option<Vec<u8>>, NativeError> {
    let PhpValue::String(encoding_text) = native_context.read_argument(2).resolve_reference()
    else {
        return Ok(None);
    };
    if encoding_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "overrideEncoding",
            "must not contain any null bytes",
        ));
    }
    if find_lexbor_encoding(encoding_text.get_byte_slice()).is_none() {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "overrideEncoding",
            "must be a valid document encoding",
        ));
    }
    Ok(Some(encoding_text.get_byte_slice().to_vec()))
}

pub(crate) fn run_html_document_create_from_string(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let parse_options = native_context.read_optional_int_argument(1).unwrap_or(0);
    check_html_options(native_context, parse_options)?;
    let override_encoding = read_override_encoding(native_context)?;
    finish_html_document(
        native_context,
        source_text.get_byte_slice(),
        parse_options,
        override_encoding.as_deref(),
        b"Entity",
        None,
    )
}

pub(crate) fn run_html_document_create_from_file(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let path_text = native_context.read_string_argument(0);
    let parse_options = native_context.read_optional_int_argument(1).unwrap_or(0);
    let path_bytes = path_text.get_byte_slice();
    if path_bytes.contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "path",
            "must not contain any null bytes",
        ));
    }
    if path_bytes
        .windows(3)
        .any(|window_bytes| window_bytes == b"%00")
    {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "path",
            "must not contain percent-encoded NUL bytes",
        ));
    }
    check_html_options(native_context, parse_options)?;
    let override_encoding = read_override_encoding(native_context)?;
    let open_flag = nphp_ext_api::php_stream::StreamOpenFlag {
        use_include_path: false,
        report_errors: true,
        is_for_include: false,
        is_header_only: false,
    };
    let stream_resource =
        nphp_ext_api::php_stream::open_stream(native_context, path_bytes, b"rb", open_flag, None)?;
    let Some(stream_resource) = stream_resource else {
        return Err(NativeError::create_throw(
            "Exception",
            format!("Cannot open file '{}'", String::from_utf8_lossy(path_bytes)),
        ));
    };
    let source_bytes =
        match nphp_ext_api::php_stream::PhpStream::find_resource_stream(&stream_resource) {
            Some(php_stream) => php_stream.read_remaining(native_context, None),
            None => Vec::new(),
        };
    nphp_ext_api::php_stream::close_stream_resource(native_context, &stream_resource);
    let document_url = if is_stream_path(path_bytes) && !path_bytes.starts_with(b"file://") {
        path_bytes.to_vec()
    } else {
        match crate::document::resolve_file_path(native_context, path_bytes) {
            Some(resolved_path) if !resolved_path.starts_with(b"file:/") => {
                let mut url_bytes = b"file://".to_vec();
                url_bytes.extend_from_slice(&resolved_path);
                url_bytes
            }
            Some(resolved_path) => resolved_path,
            None => path_bytes.to_vec(),
        }
    };
    finish_html_document(
        native_context,
        &source_bytes,
        parse_options,
        override_encoding.as_deref(),
        path_bytes,
        Some(document_url),
    )
}

/// php-src's `dom_common_save()`: the HTML serialization of a node in
/// the document's encoding.
fn save_html_bytes(document_pointer: *mut xmlDoc, node_pointer: *mut xmlNode) -> Vec<u8> {
    let markup_bytes = crate::html_serializer::serialize_html_outer(node_pointer);
    // SAFETY: a live document.
    let encoding_bytes = unsafe { read_text((*document_pointer).encoding) }.to_vec();
    let mut output_bytes: Vec<u8> = Vec::with_capacity(markup_bytes.len());
    // SAFETY: the callback appends to `output_bytes`, which outlives the
    // call.
    let is_encoded = unsafe {
        nphp_lexbor_sys::nphp_html_encode_output(
            crate::dom_object::read_byte_pointer(&encoding_bytes),
            encoding_bytes.len(),
            crate::dom_object::read_byte_pointer(&markup_bytes),
            markup_bytes.len(),
            append_output_bytes,
            (&mut output_bytes as *mut Vec<u8>).cast(),
        )
    } != 0;
    if is_encoded {
        output_bytes
    } else {
        markup_bytes
    }
}

unsafe extern "C" fn append_output_bytes(
    append_context: *mut std::ffi::c_void,
    byte_data: *const u8,
    byte_length: usize,
) {
    if byte_length == 0 || byte_data.is_null() {
        return;
    }
    // SAFETY: the context is the output of `save_html_bytes()` and the
    // data `byte_length` live bytes.
    unsafe {
        (*append_context.cast::<Vec<u8>>())
            .extend_from_slice(std::slice::from_raw_parts(byte_data, byte_length));
    }
}

/// `Dom\\HTMLDocument::saveHtml()`.
pub(crate) fn run_html_document_save_html(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, document_pointer) = read_this_document(native_context)?;
    let saved_node = match native_context.read_argument(0).resolve_reference() {
        PhpValue::Object(_) => {
            let (_, node_pointer) = read_node_argument(native_context, 0)?;
            // SAFETY: a live node.
            if unsafe { (*node_pointer).doc } != document_pointer {
                return Err(create_strict_error(native_context, WRONG_DOCUMENT_ERR));
            }
            node_pointer
        }
        _ => document_pointer.cast(),
    };
    Ok(PhpValue::String(PhpString::from(save_html_bytes(
        document_pointer,
        saved_node,
    ))))
}

/// `Dom\\HTMLDocument::saveHtmlFile()`.
pub(crate) fn run_html_document_save_html_file(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let file_name = read_file_argument(native_context)?;
    let (_, document_pointer) = read_this_document(native_context)?;
    let output_bytes = save_html_bytes(document_pointer, document_pointer.cast());
    let written_count =
        write_output_file(native_context, file_name.get_byte_slice(), &output_bytes);
    let call_result = if written_count < 0 {
        Ok(PhpValue::Bool(false))
    } else {
        Ok(PhpValue::Int(written_count))
    };
    finish_libxml_call(native_context, call_result)
}

// ---- Dom\Implementation ----

/// `Dom\\Implementation::createDocumentType()`.
pub(crate) fn run_implementation_create_document_type(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let mut argument_items = Vec::new();
    for (argument_index, parameter_name) in ["qualifiedName", "publicId", "systemId"]
        .into_iter()
        .enumerate()
    {
        let argument_text = native_context.read_string_argument(argument_index);
        if argument_text.get_byte_slice().contains(&0) {
            return Err(native_context.create_argument_error(
                "ValueError",
                argument_index + 1,
                parameter_name,
                "must not contain any null bytes",
            ));
        }
        argument_items.push(argument_text.get_byte_slice().to_vec());
    }
    let name_c = make_c_text(&argument_items[0]);
    let public_c = make_c_text(&argument_items[1]);
    let system_c = make_c_text(&argument_items[2]);
    // SAFETY: plain libxml2 calls.
    let doctype_node = unsafe {
        if libxml2_sys::xmlValidateQName(name_c.as_ptr().cast(), 0) != 0 {
            return Err(create_strict_error(native_context, NAMESPACE_ERR));
        }
        libxml2_sys::xmlCreateIntSubset(
            std::ptr::null_mut(),
            name_c.as_ptr().cast(),
            if argument_items[1].is_empty() {
                std::ptr::null()
            } else {
                public_c.as_ptr().cast()
            },
            if argument_items[2].is_empty() {
                std::ptr::null()
            } else {
                system_c.as_ptr().cast()
            },
        )
    };
    if doctype_node.is_null() {
        return Err(create_strict_error(native_context, INVALID_STATE_ERR));
    }
    let doctype_object = native_context.create_bare_object("Dom\\DocumentType")?;
    if let Some(doctype_dom) = DomObject::find_dom_object(&doctype_object) {
        doctype_dom.attach_node(doctype_node.cast(), None);
    }
    Ok(PhpValue::Object(doctype_object))
}

/// php-src's `dom_validate_and_extract()`: the local name and prefix of
/// a qualified name in a namespace, or the DOM error code.
pub(crate) fn validate_and_extract(
    namespace_bytes: &[u8],
    qualified_name: &[u8],
) -> Result<(Vec<u8>, Option<Vec<u8>>), i64> {
    let name_c = make_c_text(qualified_name);
    // SAFETY: plain libxml2 calls on a NUL-terminated string.
    let (local_name, prefix_bytes) = unsafe {
        if qualified_name.contains(&0)
            || libxml2_sys::xmlValidateQName(name_c.as_ptr().cast(), 0) != 0
        {
            return Err(INVALID_CHARACTER_ERR);
        }
        let mut prefix_pointer: *mut u8 = std::ptr::null_mut();
        let local_pointer =
            libxml2_sys::xmlSplitQName2(name_c.as_ptr().cast(), &mut prefix_pointer);
        (
            crate::dom_object::take_text(local_pointer),
            crate::dom_object::take_text(prefix_pointer),
        )
    };
    if prefix_bytes.is_some() && namespace_bytes.is_empty() {
        return Err(NAMESPACE_ERR);
    }
    if namespace_bytes != XML_NAMESPACE_URI && prefix_bytes.as_deref() == Some(b"xml") {
        return Err(NAMESPACE_ERR);
    }
    let is_xmlns_name = qualified_name == b"xmlns" || prefix_bytes.as_deref() == Some(b"xmlns");
    if is_xmlns_name && namespace_bytes != XMLNS_NAMESPACE_URI {
        return Err(NAMESPACE_ERR);
    }
    if namespace_bytes == XMLNS_NAMESPACE_URI && !is_xmlns_name {
        return Err(NAMESPACE_ERR);
    }
    Ok((
        local_name.unwrap_or_else(|| qualified_name.to_vec()),
        prefix_bytes,
    ))
}

/// The namespace argument at `parameter_index`: `None` for null.
fn read_namespace_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Vec<u8> {
    match native_context
        .read_argument(parameter_index)
        .resolve_reference()
    {
        PhpValue::String(namespace_text) => namespace_text.get_byte_slice().to_vec(),
        _ => Vec::new(),
    }
}

/// The shared namespace of a prefix and URI in a document.
fn find_element_namespace(
    document_pointer: *mut xmlDoc,
    prefix_bytes: Option<&[u8]>,
    namespace_bytes: &[u8],
) -> *mut xmlNs {
    find_mapped_namespace(document_pointer, prefix_bytes, Some(namespace_bytes))
}

/// `Dom\\Implementation::createDocument()`.
pub(crate) fn run_implementation_create_document(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let namespace_bytes = read_namespace_argument(native_context, 0);
    let qualified_name = native_context.read_string_argument(1);
    let doctype_argument = match native_context.read_argument(2).resolve_reference() {
        PhpValue::Object(_) => Some(read_node_argument(native_context, 2)?),
        _ => None,
    };
    // SAFETY: plain libxml2 calls; the new document is freed on errors.
    unsafe {
        let document_pointer = libxml2_sys::xmlNewDoc(c"1.0".as_ptr().cast());
        if document_pointer.is_null() {
            return Err(create_strict_error(native_context, INVALID_STATE_ERR));
        }
        mark_modern_document(document_pointer);
        set_document_encoding(document_pointer, b"UTF-8");
        let mut element_node = std::ptr::null_mut();
        if qualified_name.get_length() != 0 {
            match validate_and_extract(&namespace_bytes, qualified_name.get_byte_slice()) {
                Ok((local_name, prefix_bytes)) => {
                    let namespace_pointer = find_element_namespace(
                        document_pointer,
                        prefix_bytes.as_deref(),
                        &namespace_bytes,
                    );
                    let local_c = make_c_text(&local_name);
                    element_node = libxml2_sys::xmlNewDocNode(
                        document_pointer,
                        namespace_pointer,
                        local_c.as_ptr().cast(),
                        std::ptr::null(),
                    );
                    if element_node.is_null() {
                        libxml2_sys::xmlFreeDoc(document_pointer);
                        return Err(create_strict_error(native_context, INVALID_STATE_ERR));
                    }
                }
                Err(error_code) => {
                    libxml2_sys::xmlFreeDoc(document_pointer);
                    return Err(create_strict_error(native_context, error_code));
                }
            }
        }
        let document_value =
            create_document_object(native_context, "Dom\\XMLDocument", document_pointer)?;
        let PhpValue::Object(document_handle) = &document_value else {
            return Ok(document_value);
        };
        let Some(document_object) = DomObject::find_dom_object(document_handle) else {
            return Ok(document_value);
        };
        if let Some((_, doctype_node)) = doctype_argument {
            crate::modern_tree::adopt_modern_node(doctype_node, &document_object, document_pointer);
            libxml2_sys::xmlAddChild(document_pointer.cast(), doctype_node);
            (*doctype_node).doc = document_pointer;
            (*document_pointer).intSubset = doctype_node.cast();
        }
        if !element_node.is_null() {
            libxml2_sys::xmlAddChild(document_pointer.cast(), element_node);
        }
        Ok(document_value)
    }
}

/// `Dom\\Implementation::createHTMLDocument()`.
pub(crate) fn run_implementation_create_html_document(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let title_text = match native_context.read_argument(0).resolve_reference() {
        PhpValue::String(title_text) => {
            if title_text.get_byte_slice().contains(&0) {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    1,
                    "title",
                    "must not contain any null bytes",
                ));
            }
            Some(title_text)
        }
        _ => None,
    };
    let document_pointer = crate::html_parser::create_html_document();
    if document_pointer.is_null() {
        return Err(create_strict_error(native_context, INVALID_STATE_ERR));
    }
    set_document_encoding(document_pointer, b"UTF-8");
    mark_modern_document(document_pointer);
    // SAFETY: building a new document's tree.
    unsafe {
        libxml2_sys::xmlCreateIntSubset(
            document_pointer,
            c"html".as_ptr().cast(),
            std::ptr::null(),
            std::ptr::null(),
        );
        let html_namespace = find_html_namespace(document_pointer);
        let make_element = |element_name: &std::ffi::CStr| {
            libxml2_sys::xmlNewDocNode(
                document_pointer,
                html_namespace,
                element_name.as_ptr().cast(),
                std::ptr::null(),
            )
        };
        let html_element = make_element(c"html");
        libxml2_sys::xmlAddChild(document_pointer.cast(), html_element);
        let head_element = make_element(c"head");
        libxml2_sys::xmlAddChild(html_element, head_element);
        if let Some(title_text) = &title_text {
            let title_element = make_element(c"title");
            libxml2_sys::xmlAddChild(head_element, title_element);
            let title_bytes = title_text.get_byte_slice();
            let text_node = libxml2_sys::xmlNewDocTextLen(
                document_pointer,
                crate::dom_object::read_byte_pointer(title_bytes),
                title_bytes.len() as c_int,
            );
            libxml2_sys::xmlAddChild(title_element, text_node);
        }
        let body_element = make_element(c"body");
        libxml2_sys::xmlAddChild(html_element, body_element);
    }
    create_document_object(native_context, "Dom\\HTMLDocument", document_pointer)
}

// ---- Dom\Document's create methods ----

/// `Dom\\Document::createElement()`: lowercase and in the HTML
/// namespace in HTML documents.
pub(crate) fn run_modern_create_element(native_context: &mut dyn NativeContext) -> NativeResult {
    let element_name = native_context.read_string_argument(0);
    let (this_object, document_pointer) = read_this_document(native_context)?;
    let name_c = make_c_text(element_name.get_byte_slice());
    // SAFETY: plain libxml2 calls on a live document.
    let element_node = unsafe {
        if element_name.get_byte_slice().contains(&0)
            || libxml2_sys::xmlValidateName(name_c.as_ptr().cast(), 0) != 0
        {
            return Err(create_strict_error(native_context, INVALID_CHARACTER_ERR));
        }
        if (*document_pointer).type_ == libxml2_sys::XML_HTML_DOCUMENT_NODE {
            let lower_c = make_c_text(&element_name.get_byte_slice().to_ascii_lowercase());
            libxml2_sys::xmlNewDocNode(
                document_pointer,
                find_html_namespace(document_pointer),
                lower_c.as_ptr().cast(),
                std::ptr::null(),
            )
        } else {
            libxml2_sys::xmlNewDocNode(
                document_pointer,
                std::ptr::null_mut(),
                name_c.as_ptr().cast(),
                std::ptr::null(),
            )
        }
    };
    if element_node.is_null() {
        return Err(create_strict_error(native_context, INVALID_STATE_ERR));
    }
    create_node_value(native_context, element_node, Some(&this_object))
}

/// `Dom\\Document::createElementNS()`.
pub(crate) fn run_modern_create_element_ns(native_context: &mut dyn NativeContext) -> NativeResult {
    let namespace_bytes = read_namespace_argument(native_context, 0);
    let qualified_name = native_context.read_string_argument(1);
    let (this_object, document_pointer) = read_this_document(native_context)?;
    let (local_name, prefix_bytes) =
        match validate_and_extract(&namespace_bytes, qualified_name.get_byte_slice()) {
            Ok(name_parts) => name_parts,
            Err(error_code) => return Err(create_strict_error(native_context, error_code)),
        };
    let namespace_pointer =
        find_element_namespace(document_pointer, prefix_bytes.as_deref(), &namespace_bytes);
    let local_c = make_c_text(&local_name);
    // SAFETY: a plain libxml2 constructor.
    let element_node = unsafe {
        libxml2_sys::xmlNewDocNode(
            document_pointer,
            namespace_pointer,
            local_c.as_ptr().cast(),
            std::ptr::null(),
        )
    };
    if element_node.is_null() {
        return Err(create_strict_error(native_context, INVALID_STATE_ERR));
    }
    create_node_value(native_context, element_node, Some(&this_object))
}

/// `Dom\\Document::createAttribute()`.
pub(crate) fn run_modern_create_attribute(native_context: &mut dyn NativeContext) -> NativeResult {
    let attribute_name = native_context.read_string_argument(0);
    if attribute_name.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "localName",
            "must not contain any null bytes",
        ));
    }
    let (this_object, document_pointer) = read_this_document(native_context)?;
    let name_c = make_c_text(attribute_name.get_byte_slice());
    // SAFETY: plain libxml2 calls on a live document.
    let attribute_node = unsafe {
        if libxml2_sys::xmlValidateName(name_c.as_ptr().cast(), 0) != 0 {
            return Err(create_strict_error(native_context, INVALID_CHARACTER_ERR));
        }
        if (*document_pointer).type_ == libxml2_sys::XML_HTML_DOCUMENT_NODE {
            let lower_c = make_c_text(&attribute_name.get_byte_slice().to_ascii_lowercase());
            libxml2_sys::xmlNewDocProp(document_pointer, lower_c.as_ptr().cast(), std::ptr::null())
        } else {
            libxml2_sys::xmlNewDocProp(document_pointer, name_c.as_ptr().cast(), std::ptr::null())
        }
    };
    if attribute_node.is_null() {
        return Err(create_strict_error(native_context, INVALID_STATE_ERR));
    }
    create_node_value(native_context, attribute_node.cast(), Some(&this_object))
}

/// `Dom\\Document::createAttributeNS()`.
pub(crate) fn run_modern_create_attribute_ns(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let namespace_bytes = read_namespace_argument(native_context, 0);
    let qualified_name = native_context.read_string_argument(1);
    let (this_object, document_pointer) = read_this_document(native_context)?;
    let (local_name, prefix_bytes) =
        match validate_and_extract(&namespace_bytes, qualified_name.get_byte_slice()) {
            Ok(name_parts) => name_parts,
            Err(error_code) => return Err(create_strict_error(native_context, error_code)),
        };
    let local_c = make_c_text(&local_name);
    // SAFETY: plain libxml2 calls on a live document.
    let attribute_node = unsafe {
        libxml2_sys::xmlNewDocProp(document_pointer, local_c.as_ptr().cast(), std::ptr::null())
    };
    if attribute_node.is_null() {
        return Err(create_strict_error(native_context, INVALID_STATE_ERR));
    }
    if !namespace_bytes.is_empty() {
        // SAFETY: the new attribute.
        unsafe {
            (*attribute_node).ns =
                find_element_namespace(document_pointer, prefix_bytes.as_deref(), &namespace_bytes);
        }
    }
    create_node_value(native_context, attribute_node.cast(), Some(&this_object))
}

/// `Dom\\Node::appendChild()` (php-src's `Dom_Node::appendChild`).
pub(crate) fn run_modern_append_child(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, parent_node) = read_this_node(native_context)?;
    let (child_object, child_node) = read_node_argument(native_context, 0)?;
    if crate::tree_edit::is_parent_invalid(parent_node) {
        return Err(create_strict_error(
            native_context,
            crate::dom_object::HIERARCHY_REQUEST_ERR,
        ));
    }
    this_object.invalidate_list_cache();
    crate::tree_edit::pre_insert_checked(
        native_context,
        true,
        child_node,
        parent_node,
        std::ptr::null_mut(),
    )?;
    create_node_value(native_context, child_node, Some(&child_object))
}

/// `Dom\\Node::insertBefore()` (php-src's `dom_node_insert_before_modern()`).
pub(crate) fn run_modern_insert_before(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, parent_node) = read_this_node(native_context)?;
    let (child_object, child_node) = read_node_argument(native_context, 0)?;
    let reference_node = crate::dom_object::read_optional_node_argument(native_context, 1)?;
    if crate::tree_edit::is_parent_invalid(parent_node) {
        return Err(create_strict_error(
            native_context,
            crate::dom_object::HIERARCHY_REQUEST_ERR,
        ));
    }
    this_object.invalidate_list_cache();
    crate::tree_edit::pre_insert_checked(
        native_context,
        true,
        child_node,
        parent_node,
        reference_node.map_or(std::ptr::null_mut(), |(_, reference_node)| reference_node),
    )?;
    create_node_value(native_context, child_node, Some(&child_object))
}
