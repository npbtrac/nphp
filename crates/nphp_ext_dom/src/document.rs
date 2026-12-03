//! `DOMDocument`, ported from php-src's `document.c` (legacy DOM paths).

use std::ffi::c_int;
use std::rc::Rc;

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpString, PhpValue,
};
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlDoc, xmlNode, xmlNs};

use crate::dom_object::{
    DocumentHolder, DomObject, INVALID_CHARACTER_ERR, INVALID_STATE_ERR, NAMESPACE_ERR,
    NOT_SUPPORTED_ERR, WRONG_DOCUMENT_ERR, XML_NAMESPACE_URI, XMLNS_NAMESPACE_URI,
    create_node_value, find_node_object, finish_libxml_call, make_c_text, raise_dom_error,
    read_node_argument, read_text, read_this_node, read_this_object, run_libxml, take_text,
};
use crate::tree_edit::find_next_in_tree;

/// How a document is read (php-src's `dom_load_mode`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoadMode {
    FromFile,
    FromString,
}

/// What [`parse_document`] gives: a document, nothing (the parser
/// couldn't start), or a malformed one (php-src's
/// `DOM_DOCUMENT_MALFORMED`).
pub(crate) enum ParsedDocument {
    Parsed(*mut xmlDoc),
    NotParsed,
    Malformed,
}

/// php-src's `dom_get_valid_file_path()`: a `file://` URI or a path,
/// made absolute (`realpath()`, or the working directory joined).
pub(crate) fn resolve_file_path(
    native_context: &mut dyn NativeContext,
    source_bytes: &[u8],
) -> Option<Vec<u8>> {
    let source_c = make_c_text(source_bytes);
    // SAFETY: plain libxml2 URI calls on NUL-terminated strings.
    let has_scheme = unsafe {
        let parsed_uri = libxml2_sys::xmlCreateURI();
        if parsed_uri.is_null() {
            return None;
        }
        let escaped_source =
            libxml2_sys::xmlURIEscapeStr(source_c.as_ptr().cast(), c":".as_ptr().cast());
        libxml2_sys::xmlParseURIReference(parsed_uri, escaped_source.cast());
        libxml2_sys::nphp_xml_free(escaped_source.cast());
        let has_scheme = !(*parsed_uri).scheme.is_null();
        libxml2_sys::xmlFreeURI(parsed_uri);
        has_scheme
    };
    let mut path_bytes = source_bytes;
    let mut is_file_uri = false;
    if has_scheme {
        if source_bytes.len() >= 8 && source_bytes[..8].eq_ignore_ascii_case(b"file:///") {
            is_file_uri = true;
            path_bytes = &source_bytes[7..];
        } else if source_bytes.len() >= 17
            && source_bytes[..17].eq_ignore_ascii_case(b"file://localhost/")
        {
            is_file_uri = true;
            path_bytes = &source_bytes[16..];
        }
    }
    if has_scheme && !is_file_uri {
        return Some(source_bytes.to_vec());
    }
    let os_path = nphp_ext_api::php_stream::make_os_path(path_bytes);
    if let Ok(real_path) = native_context.get_file_access().canonicalize_path(&os_path) {
        return Some(nphp_ext_api::php_stream::convert_path_to_bytes(&real_path));
    }
    // php-src's `expand_filepath()` fails for a path of MAXPATHLEN or
    // more.
    let expanded_path = if os_path.is_absolute() {
        path_bytes.to_vec()
    } else {
        let current_directory = std::env::current_dir().ok()?;
        nphp_ext_api::php_stream::convert_path_to_bytes(&current_directory.join(os_path))
    };
    (expanded_path.len() < MAX_PATH_LENGTH).then_some(expanded_path)
}

/// php-src's `MAXPATHLEN` on Linux.
const MAX_PATH_LENGTH: usize = 4096;

/// php-src's `dom_document_parser()`.
pub(crate) fn parse_document(
    native_context: &mut dyn NativeContext,
    document_props: &crate::dom_object::DocumentProps,
    load_mode: LoadMode,
    source_bytes: &[u8],
    mut parse_options: c_int,
) -> ParsedDocument {
    let is_recovering = document_props.recover_errors
        || (parse_options & libxml2_sys::XML_PARSE_RECOVER) == libxml2_sys::XML_PARSE_RECOVER;
    let file_path = if load_mode == LoadMode::FromFile {
        resolve_file_path(native_context, source_bytes)
    } else {
        None
    };
    let directory_path = if load_mode == LoadMode::FromFile {
        None
    } else {
        std::env::current_dir().ok().map(|current_directory| {
            let mut directory_bytes =
                nphp_ext_api::php_stream::convert_path_to_bytes(&current_directory);
            if directory_bytes.last() != Some(&b'/') {
                directory_bytes.push(b'/');
            }
            directory_bytes
        })
    };
    if document_props.validate_on_parse {
        parse_options |= libxml2_sys::XML_PARSE_DTDVALID;
    }
    if document_props.resolve_externals {
        parse_options |= libxml2_sys::XML_PARSE_DTDATTR;
    }
    if document_props.substitute_entities {
        parse_options |= libxml2_sys::XML_PARSE_NOENT;
    }
    if !document_props.preserve_white_space {
        parse_options |= libxml2_sys::XML_PARSE_NOBLANKS;
    }
    if is_recovering {
        parse_options |= libxml2_sys::XML_PARSE_RECOVER;
    }
    run_libxml(native_context, || {
        // SAFETY: plain libxml2 parser calls; the context is freed here.
        unsafe {
            libxml2_sys::xmlInitParser();
            let parser_context = match load_mode {
                LoadMode::FromFile => match &file_path {
                    Some(file_path) => {
                        let path_c = make_c_text(file_path);
                        libxml2_sys::xmlCreateFileParserCtxt(path_c.as_ptr())
                    }
                    None => std::ptr::null_mut(),
                },
                LoadMode::FromString => libxml2_sys::xmlCreateMemoryParserCtxt(
                    source_bytes.as_ptr().cast(),
                    source_bytes.len() as c_int,
                ),
            };
            if parser_context.is_null() {
                return ParsedDocument::NotParsed;
            }
            if let Some(directory_path) = &directory_path {
                let directory_c = make_c_text(directory_path);
                libxml2_sys::nphp_parser_set_directory(parser_context, directory_c.as_ptr());
            }
            libxml2_sys::nphp_parser_use_php_handlers(parser_context);
            libxml2_sys::nphp_parser_sanitize_options(parser_context);
            libxml2_sys::xmlCtxtUseOptions(parser_context, parse_options);
            libxml2_sys::xmlParseDocument(parser_context);
            let parsed_document =
                if libxml2_sys::nphp_parser_is_well_formed(parser_context) != 0 || is_recovering {
                    let document_pointer = libxml2_sys::nphp_parser_take_document(parser_context);
                    let directory_pointer = libxml2_sys::nphp_parser_get_directory(parser_context);
                    if !document_pointer.is_null()
                        && (*document_pointer).URL.is_null()
                        && !directory_pointer.is_null()
                    {
                        (*document_pointer).URL = libxml2_sys::xmlStrdup(directory_pointer.cast());
                    }
                    if document_pointer.is_null() {
                        ParsedDocument::NotParsed
                    } else {
                        ParsedDocument::Parsed(document_pointer)
                    }
                } else {
                    let document_pointer = libxml2_sys::nphp_parser_take_document(parser_context);
                    if !document_pointer.is_null() {
                        libxml2_sys::xmlFreeDoc(document_pointer);
                    }
                    ParsedDocument::Malformed
                };
            libxml2_sys::xmlFreeParserCtxt(parser_context);
            parsed_document
        }
    })
}

/// php-src's `php_dom_finish_loading_document()`: `$this` takes the new
/// document, keeping its settings.
pub(crate) fn finish_loading_document(
    native_context: &mut dyn NativeContext,
    this_object: &DomObject,
    new_document: *mut xmlDoc,
) -> NativeResult {
    if new_document.is_null() {
        return finish_libxml_call(native_context, Ok(PhpValue::Bool(false)));
    }
    let dom_payload = this_object.read_payload();
    let old_holder = dom_payload.read_holder();
    let old_props = old_holder
        .as_ref()
        .map(|old_holder| old_holder.document_props.borrow().clone());
    let old_number = old_holder
        .as_ref()
        .map(|old_holder| old_holder.modification_number.get());
    dom_payload.release_node();
    *dom_payload.document_holder.borrow_mut() = None;
    drop(old_holder);
    let new_holder = DocumentHolder::create_holder(new_document);
    if let Some(old_props) = old_props {
        *new_holder.document_props.borrow_mut() = old_props;
    }
    if let Some(old_number) = old_number {
        new_holder.modification_number.set(old_number);
        new_holder.invalidate_list_cache();
    }
    this_object.attach_node(new_document.cast(), Some(new_holder));
    finish_libxml_call(native_context, Ok(PhpValue::Bool(true)))
}

/// php-src's `dom_parse_document()`: `load()` and `loadXML()`.
fn load_document(native_context: &mut dyn NativeContext, load_mode: LoadMode) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let parse_options = native_context.read_optional_int_argument(1).unwrap_or(0);
    if source_text.get_length() == 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            if load_mode == LoadMode::FromFile {
                "filename"
            } else {
                "source"
            },
            "must not be empty",
        ));
    }
    if load_mode == LoadMode::FromFile && source_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "filename",
            "must not contain any null bytes",
        ));
    }
    if source_text.get_length() > i32::MAX as usize {
        native_context.report_warning("Input string is too long");
        return Ok(PhpValue::Bool(false));
    }
    if parse_options > i32::MAX as i64 || parse_options < i32::MIN as i64 {
        native_context.report_warning("Invalid options");
        return Ok(PhpValue::Bool(false));
    }
    let this_object = read_this_object(native_context)?;
    let document_props = this_object.read_payload().read_props();
    let parsed_document = parse_document(
        native_context,
        &document_props,
        load_mode,
        source_text.get_byte_slice(),
        parse_options as c_int,
    );
    let new_document = match parsed_document {
        ParsedDocument::Parsed(document_pointer) => document_pointer,
        _ => std::ptr::null_mut(),
    };
    finish_loading_document(native_context, &this_object, new_document)
}

pub(crate) fn run_document_load(native_context: &mut dyn NativeContext) -> NativeResult {
    load_document(native_context, LoadMode::FromFile)
}

pub(crate) fn run_document_load_xml(native_context: &mut dyn NativeContext) -> NativeResult {
    load_document(native_context, LoadMode::FromString)
}

pub(crate) fn run_document_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let version_text = native_context
        .read_optional_string_argument(0)
        .unwrap_or_else(|| PhpString::from("1.0"));
    let encoding_text = native_context
        .read_optional_string_argument(1)
        .unwrap_or_else(PhpString::create_empty);
    let version_c = make_c_text(version_text.get_byte_slice());
    // SAFETY: plain libxml2 calls.
    let document_pointer = unsafe { libxml2_sys::xmlNewDoc(version_c.as_ptr().cast()) };
    if document_pointer.is_null() {
        raise_dom_error(native_context, INVALID_STATE_ERR, true)?;
        return Ok(PhpValue::Null);
    }
    if encoding_text.get_length() > 0 {
        let encoding_c = make_c_text(encoding_text.get_byte_slice());
        // SAFETY: a new document.
        unsafe {
            (*document_pointer).encoding = libxml2_sys::xmlStrdup(encoding_c.as_ptr().cast());
        }
    }
    let this_object = read_this_object(native_context)?;
    let dom_payload = this_object.read_payload();
    dom_payload.release_node();
    *dom_payload.document_holder.borrow_mut() = None;
    this_object.attach_node(
        document_pointer.cast(),
        Some(DocumentHolder::create_holder(document_pointer)),
    );
    Ok(PhpValue::Null)
}

/// `$this`'s document.
pub(crate) fn read_this_document(
    native_context: &mut dyn NativeContext,
) -> Result<(DomObject, *mut xmlDoc), NativeError> {
    let (this_object, node_pointer) = read_this_node(native_context)?;
    Ok((this_object, node_pointer.cast()))
}

/// php-src's `xmlValidateName()` check of the create methods: false
/// after an "Invalid Character Error" that wasn't thrown.
fn check_valid_name(
    native_context: &mut dyn NativeContext,
    this_object: &DomObject,
    name_bytes: &[u8],
) -> Result<bool, NativeError> {
    let name_c = make_c_text(name_bytes);
    // SAFETY: plain libxml2 call.
    if unsafe { libxml2_sys::xmlValidateName(name_c.as_ptr().cast(), 0) } != 0 {
        raise_dom_error(
            native_context,
            INVALID_CHARACTER_ERR,
            this_object.is_strict_error(),
        )?;
        return Ok(false);
    }
    Ok(true)
}

/// Returns a new node, or throws "Invalid State Error" when libxml2
/// couldn't make it.
fn return_new_node(
    native_context: &mut dyn NativeContext,
    this_object: &DomObject,
    node_pointer: *mut xmlNode,
) -> NativeResult {
    if node_pointer.is_null() {
        raise_dom_error(native_context, INVALID_STATE_ERR, true)?;
        return Ok(PhpValue::Null);
    }
    create_node_value(native_context, node_pointer, Some(this_object))
}

pub(crate) fn run_document_create_element(native_context: &mut dyn NativeContext) -> NativeResult {
    let element_name = native_context.read_string_argument(0);
    let value_text = if native_context.is_argument_passed(1) {
        native_context.read_optional_string_argument(1)
    } else {
        None
    };
    let (this_object, document_pointer) = read_this_document(native_context)?;
    if !check_valid_name(native_context, &this_object, element_name.get_byte_slice())? {
        return Ok(PhpValue::Bool(false));
    }
    let name_c = make_c_text(element_name.get_byte_slice());
    let value_c = value_text
        .as_ref()
        .map(|value_text| make_c_text(value_text.get_byte_slice()));
    // SAFETY: plain libxml2 call on a live document.
    let node_pointer = unsafe {
        libxml2_sys::xmlNewDocNode(
            document_pointer,
            std::ptr::null_mut(),
            name_c.as_ptr().cast(),
            value_c
                .as_ref()
                .map_or(std::ptr::null(), |value_c| value_c.as_ptr().cast()),
        )
    };
    return_new_node(native_context, &this_object, node_pointer)
}

pub(crate) fn run_document_create_document_fragment(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let (this_object, document_pointer) = read_this_document(native_context)?;
    // SAFETY: plain libxml2 call on a live document.
    let node_pointer = unsafe { libxml2_sys::xmlNewDocFragment(document_pointer) };
    return_new_node(native_context, &this_object, node_pointer)
}

pub(crate) fn run_document_create_text_node(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let text_value = native_context.read_string_argument(0);
    let (this_object, document_pointer) = read_this_document(native_context)?;
    let text_c = make_c_text(text_value.get_byte_slice());
    // SAFETY: plain libxml2 call on a live document.
    let node_pointer =
        unsafe { libxml2_sys::xmlNewDocText(document_pointer, text_c.as_ptr().cast()) };
    return_new_node(native_context, &this_object, node_pointer)
}

pub(crate) fn run_document_create_comment(native_context: &mut dyn NativeContext) -> NativeResult {
    let comment_value = native_context.read_string_argument(0);
    let (this_object, document_pointer) = read_this_document(native_context)?;
    let comment_c = make_c_text(comment_value.get_byte_slice());
    // SAFETY: plain libxml2 call on a live document.
    let node_pointer =
        unsafe { libxml2_sys::xmlNewDocComment(document_pointer, comment_c.as_ptr().cast()) };
    return_new_node(native_context, &this_object, node_pointer)
}

pub(crate) fn run_document_create_cdata_section(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let cdata_value = native_context.read_string_argument(0);
    let (this_object, document_pointer) = read_this_document(native_context)?;
    let cdata_bytes = cdata_value.get_byte_slice();
    // SAFETY: plain libxml2 call on a live document.
    let node_pointer = unsafe {
        libxml2_sys::xmlNewCDataBlock(
            document_pointer,
            crate::dom_object::read_byte_pointer(&cdata_bytes),
            cdata_bytes.len() as c_int,
        )
    };
    return_new_node(native_context, &this_object, node_pointer)
}

pub(crate) fn run_document_create_processing_instruction(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let target_name = native_context.read_string_argument(0);
    let data_text = if native_context.is_argument_passed(1) {
        native_context.read_optional_string_argument(1)
    } else {
        None
    };
    let (this_object, document_pointer) = read_this_document(native_context)?;
    if !check_valid_name(native_context, &this_object, target_name.get_byte_slice())? {
        return Ok(PhpValue::Bool(false));
    }
    let name_c = make_c_text(target_name.get_byte_slice());
    let data_c = data_text
        .as_ref()
        .map(|data_text| make_c_text(data_text.get_byte_slice()));
    // SAFETY: plain libxml2 call on a live document.
    let node_pointer = unsafe {
        libxml2_sys::xmlNewDocPI(
            document_pointer,
            name_c.as_ptr().cast(),
            data_c
                .as_ref()
                .map_or(std::ptr::null(), |data_c| data_c.as_ptr().cast()),
        )
    };
    return_new_node(native_context, &this_object, node_pointer)
}

pub(crate) fn run_document_create_attribute(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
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
    if !check_valid_name(
        native_context,
        &this_object,
        attribute_name.get_byte_slice(),
    )? {
        return Ok(PhpValue::Bool(false));
    }
    let name_c = make_c_text(attribute_name.get_byte_slice());
    // SAFETY: plain libxml2 call on a live document.
    let attribute_pointer = unsafe {
        libxml2_sys::xmlNewDocProp(document_pointer, name_c.as_ptr().cast(), std::ptr::null())
    };
    return_new_node(native_context, &this_object, attribute_pointer.cast())
}

pub(crate) fn run_document_create_entity_reference(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let reference_name = native_context.read_string_argument(0);
    let (this_object, document_pointer) = read_this_document(native_context)?;
    if !check_valid_name(
        native_context,
        &this_object,
        reference_name.get_byte_slice(),
    )? {
        return Ok(PhpValue::Bool(false));
    }
    let name_c = make_c_text(reference_name.get_byte_slice());
    // SAFETY: plain libxml2 call on a live document.
    let node_pointer =
        unsafe { libxml2_sys::xmlNewReference(document_pointer, name_c.as_ptr().cast()) };
    return_new_node(native_context, &this_object, node_pointer)
}

/// php-src's `php_libxml_write_smart_str()`.
unsafe extern "C" fn append_output_bytes(
    output_buffer: *mut std::ffi::c_void,
    written_bytes: *const std::ffi::c_char,
    written_length: c_int,
) -> c_int {
    // SAFETY: the context is the `Vec<u8>` the caller passed, and libxml2
    // hands over `written_length` readable bytes.
    unsafe {
        let output_buffer = &mut *output_buffer.cast::<Vec<u8>>();
        output_buffer.extend_from_slice(std::slice::from_raw_parts(
            written_bytes.cast::<u8>(),
            written_length.max(0) as usize,
        ));
    }
    written_length
}

/// php-src's `php_libxml_default_dump_doc_to_str()`.
pub(crate) fn dump_document_text(
    document_pointer: *mut xmlDoc,
    save_options: c_int,
) -> Option<Vec<u8>> {
    let mut output_bytes: Vec<u8> = Vec::new();
    // SAFETY: plain libxml2 calls; the buffer outlives the save context.
    unsafe {
        let save_context = libxml2_sys::xmlSaveToIO(
            Some(append_output_bytes),
            None,
            (&mut output_bytes as *mut Vec<u8>).cast(),
            (*document_pointer).encoding.cast(),
            save_options,
        );
        if save_context.is_null() {
            return None;
        }
        let mut save_status = libxml2_sys::xmlSaveDoc(save_context, document_pointer);
        save_status |= libxml2_sys::xmlSaveClose(save_context) as std::ffi::c_long;
        if save_status < 0 {
            return None;
        }
    }
    Some(output_bytes)
}

/// php-src's `php_libxml_default_dump_node_to_str()`.
pub(crate) fn dump_node_text(
    document_pointer: *mut xmlDoc,
    node_pointer: *mut xmlNode,
    is_formatted: bool,
) -> Option<Vec<u8>> {
    let mut output_bytes: Vec<u8> = Vec::new();
    // SAFETY: plain libxml2 calls; the buffer outlives the output buffer.
    unsafe {
        let output_buffer = libxml2_sys::xmlOutputBufferCreateIO(
            Some(append_output_bytes),
            None,
            (&mut output_bytes as *mut Vec<u8>).cast(),
            std::ptr::null_mut(),
        );
        if output_buffer.is_null() {
            return None;
        }
        libxml2_sys::xmlNodeDumpOutput(
            output_buffer,
            document_pointer,
            node_pointer,
            0,
            is_formatted as c_int,
            (*document_pointer).encoding.cast(),
        );
        if libxml2_sys::xmlOutputBufferFlush(output_buffer) < 0 {
            libxml2_sys::xmlOutputBufferClose(output_buffer);
            return None;
        }
        libxml2_sys::xmlOutputBufferClose(output_buffer);
    }
    Some(output_bytes)
}

/// `LIBXML_SAVE_NOEMPTYTAG`.
const SAVE_NO_EMPTY_TAG: i64 = 1 << 2;

pub(crate) fn run_document_save_xml(native_context: &mut dyn NativeContext) -> NativeResult {
    let save_options = native_context.read_optional_int_argument(1).unwrap_or(0);
    let saved_node = match native_context.read_argument(0).resolve_reference() {
        PhpValue::Object(_) => Some(read_node_argument(native_context, 0)?),
        _ => None,
    };
    let (this_object, document_pointer) = read_this_document(native_context)?;
    let is_formatted = this_object.read_payload().read_props().format_output;
    let no_empty_tags = (save_options & SAVE_NO_EMPTY_TAG) != 0;
    let saved_bytes = match saved_node {
        Some((_, node_pointer)) => {
            // SAFETY: a live node.
            if unsafe { (*node_pointer).doc } != document_pointer {
                raise_dom_error(
                    native_context,
                    WRONG_DOCUMENT_ERR,
                    this_object.is_strict_error(),
                )?;
                return Ok(PhpValue::Bool(false));
            }
            run_libxml(native_context, || {
                // SAFETY: the thread's own libxml2 setting, restored.
                let old_setting =
                    unsafe { libxml2_sys::nphp_set_save_no_empty_tags(no_empty_tags as c_int) };
                let saved_bytes = dump_node_text(document_pointer, node_pointer, is_formatted);
                // SAFETY: as above.
                unsafe { libxml2_sys::nphp_set_save_no_empty_tags(old_setting) };
                saved_bytes
            })
        }
        None => {
            let mut converted_options = libxml2_sys::XML_SAVE_AS_XML;
            if (save_options & libxml2_sys::XML_SAVE_NO_DECL as i64) != 0 {
                converted_options |= libxml2_sys::XML_SAVE_NO_DECL;
            }
            if is_formatted {
                converted_options |= libxml2_sys::XML_SAVE_FORMAT;
            }
            run_libxml(native_context, || {
                // SAFETY: the thread's own libxml2 setting, restored.
                let old_setting =
                    unsafe { libxml2_sys::nphp_set_save_no_empty_tags(no_empty_tags as c_int) };
                let saved_bytes = dump_document_text(document_pointer, converted_options);
                // SAFETY: as above.
                unsafe { libxml2_sys::nphp_set_save_no_empty_tags(old_setting) };
                saved_bytes
            })
        }
    };
    let call_result = match saved_bytes {
        Some(saved_bytes) => Ok(PhpValue::String(PhpString::from(saved_bytes))),
        None => {
            if !nphp_ext_libxml::has_pending_exception(native_context) {
                native_context.report_warning("Could not save document");
            }
            Ok(PhpValue::Bool(false))
        }
    };
    finish_libxml_call(native_context, call_result)
}

pub(crate) fn run_document_save(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_name = native_context.read_string_argument(0);
    let save_options = native_context.read_optional_int_argument(1).unwrap_or(0);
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
    let (this_object, document_pointer) = read_this_document(native_context)?;
    let is_formatted = this_object.read_payload().read_props().format_output;
    let no_empty_tags = (save_options & SAVE_NO_EMPTY_TAG) != 0;
    let file_c = make_c_text(file_name.get_byte_slice());
    let written_count = run_libxml(native_context, || {
        // SAFETY: plain libxml2 calls; the setting is restored.
        unsafe {
            let old_setting = if no_empty_tags {
                Some(libxml2_sys::nphp_set_save_no_empty_tags(1))
            } else {
                None
            };
            let written_count = libxml2_sys::xmlSaveFormatFileEnc(
                file_c.as_ptr(),
                document_pointer,
                (*document_pointer).encoding.cast(),
                is_formatted as c_int,
            );
            if let Some(old_setting) = old_setting {
                libxml2_sys::nphp_set_save_no_empty_tags(old_setting);
            }
            written_count
        }
    });
    let call_result = if written_count == -1 {
        Ok(PhpValue::Bool(false))
    } else {
        Ok(PhpValue::Int(written_count as i64))
    };
    finish_libxml_call(native_context, call_result)
}

// ---- namespaces (php-src's `dom_check_qname()`, `dom_get_ns()`) ----

/// php-src's `dom_check_qname()`: the local name and prefix of a
/// qualified name, or the DOM error code.
fn check_qualified_name(
    name_bytes: &[u8],
    uri_length: usize,
) -> (Option<Vec<u8>>, Option<Vec<u8>>, i64) {
    if name_bytes.is_empty() {
        return (None, None, NAMESPACE_ERR);
    }
    let name_c = make_c_text(name_bytes);
    let mut prefix_pointer: *mut u8 = std::ptr::null_mut();
    // SAFETY: plain libxml2 calls on a NUL-terminated name.
    let local_pointer =
        unsafe { libxml2_sys::xmlSplitQName2(name_c.as_ptr().cast(), &mut prefix_pointer) };
    let prefix_bytes = take_text(prefix_pointer);
    let local_bytes = match take_text(local_pointer) {
        Some(local_bytes) => local_bytes,
        None => {
            if prefix_bytes.is_none() && uri_length == 0 {
                return (Some(name_c.as_bytes().to_vec()), None, 0);
            }
            name_c.as_bytes().to_vec()
        }
    };
    // SAFETY: plain libxml2 call.
    if unsafe { libxml2_sys::xmlValidateQName(name_c.as_ptr().cast(), 0) } != 0 {
        return (Some(local_bytes), prefix_bytes, NAMESPACE_ERR);
    }
    if prefix_bytes.is_some() && uri_length == 0 {
        return (Some(local_bytes), prefix_bytes, NAMESPACE_ERR);
    }
    (Some(local_bytes), prefix_bytes, 0)
}

/// php-src's `dom_get_ns_resolve_prefix_conflict()`.
fn create_conflict_namespace(tree_node: *mut xmlNode, uri_bytes: &[u8]) -> *mut xmlNs {
    // SAFETY: a live node.
    unsafe {
        let document_pointer = (*tree_node).doc;
        if document_pointer.is_null() {
            return std::ptr::null_mut();
        }
        let mut prefix_text = b"default".to_vec();
        let mut prefix_counter = 1;
        loop {
            let prefix_c = make_c_text(&prefix_text);
            if libxml2_sys::xmlSearchNs(document_pointer, tree_node, prefix_c.as_ptr().cast())
                .is_null()
            {
                let uri_c = make_c_text(uri_bytes);
                return libxml2_sys::xmlNewNs(
                    tree_node,
                    uri_c.as_ptr().cast(),
                    prefix_c.as_ptr().cast(),
                );
            }
            if prefix_counter > 1000 {
                return std::ptr::null_mut();
            }
            prefix_text = format!("default{prefix_counter}").into_bytes();
            prefix_counter += 1;
        }
    }
}

/// php-src's `dom_get_ns_unchecked()`.
fn create_namespace_unchecked(
    node_pointer: *mut xmlNode,
    uri_bytes: &[u8],
    prefix_bytes: Option<&[u8]>,
) -> *mut xmlNs {
    let uri_c = make_c_text(uri_bytes);
    let prefix_c = prefix_bytes.map(make_c_text);
    // SAFETY: plain libxml2 call; the node may be NULL.
    let namespace_pointer = unsafe {
        libxml2_sys::xmlNewNs(
            node_pointer,
            uri_c.as_ptr().cast(),
            prefix_c
                .as_ref()
                .map_or(std::ptr::null(), |prefix_c| prefix_c.as_ptr().cast()),
        )
    };
    if namespace_pointer.is_null() && !node_pointer.is_null() {
        return create_conflict_namespace(node_pointer, uri_bytes);
    }
    namespace_pointer
}

/// php-src's `dom_get_ns()`: NULL for a namespace error.
fn create_checked_namespace(
    node_pointer: *mut xmlNode,
    uri_bytes: &[u8],
    prefix_bytes: Option<&[u8]>,
) -> *mut xmlNs {
    let is_invalid = match prefix_bytes {
        Some(prefix_bytes) => {
            (prefix_bytes == b"xml" && uri_bytes != XML_NAMESPACE_URI)
                || (prefix_bytes == b"xmlns" && uri_bytes != XMLNS_NAMESPACE_URI)
                || (uri_bytes == XMLNS_NAMESPACE_URI && prefix_bytes != b"xmlns")
        }
        None => false,
    };
    if is_invalid {
        return std::ptr::null_mut();
    }
    create_namespace_unchecked(node_pointer, uri_bytes, prefix_bytes)
}

/// php-src's `dom_validate_and_extract()`.
fn validate_and_extract(
    namespace_bytes: &[u8],
    name_bytes: &[u8],
) -> Result<(Vec<u8>, Option<Vec<u8>>), i64> {
    let name_c = make_c_text(name_bytes);
    // SAFETY: plain libxml2 calls.
    unsafe {
        if libxml2_sys::xmlValidateQName(name_c.as_ptr().cast(), 0) != 0 {
            return Err(INVALID_CHARACTER_ERR);
        }
        let mut prefix_pointer: *mut u8 = std::ptr::null_mut();
        let local_pointer =
            libxml2_sys::xmlSplitQName2(name_c.as_ptr().cast(), &mut prefix_pointer);
        let prefix_bytes = take_text(prefix_pointer);
        let local_bytes = take_text(local_pointer);
        if prefix_bytes.is_some() && namespace_bytes.is_empty() {
            return Err(NAMESPACE_ERR);
        }
        if namespace_bytes != XML_NAMESPACE_URI && prefix_bytes.as_deref() == Some(b"xml") {
            return Err(NAMESPACE_ERR);
        }
        if (name_bytes == b"xmlns" || prefix_bytes.as_deref() == Some(b"xmlns"))
            && namespace_bytes != XMLNS_NAMESPACE_URI
        {
            return Err(NAMESPACE_ERR);
        }
        if namespace_bytes == XMLNS_NAMESPACE_URI
            && name_bytes != b"xmlns"
            && prefix_bytes.as_deref() != Some(b"xmlns")
        {
            return Err(NAMESPACE_ERR);
        }
        Ok((
            local_bytes.unwrap_or_else(|| name_c.as_bytes().to_vec()),
            prefix_bytes,
        ))
    }
}

pub(crate) fn run_document_create_element_ns(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let namespace_text = native_context.read_optional_string_argument(0);
    let qualified_name = native_context.read_string_argument(1);
    let value_text = native_context.read_optional_string_argument(2);
    let (this_object, document_pointer) = read_this_document(native_context)?;
    let uri_length = namespace_text
        .as_ref()
        .map_or(0, |namespace_text| namespace_text.get_length());
    let (local_bytes, prefix_bytes, mut error_code) =
        check_qualified_name(qualified_name.get_byte_slice(), uri_length);
    let mut node_pointer: *mut xmlNode = std::ptr::null_mut();
    if error_code == 0 {
        let local_c = make_c_text(local_bytes.as_deref().unwrap_or_default());
        // SAFETY: plain libxml2 calls on a live document.
        unsafe {
            if libxml2_sys::xmlValidateName(local_c.as_ptr().cast(), 0) == 0 {
                let value_c = value_text
                    .as_ref()
                    .map(|value_text| make_c_text(value_text.get_byte_slice()));
                node_pointer = libxml2_sys::xmlNewDocNode(
                    document_pointer,
                    std::ptr::null_mut(),
                    local_c.as_ptr().cast(),
                    value_c
                        .as_ref()
                        .map_or(std::ptr::null(), |value_c| value_c.as_ptr().cast()),
                );
                if node_pointer.is_null() {
                    raise_dom_error(native_context, INVALID_STATE_ERR, true)?;
                    return Ok(PhpValue::Null);
                }
                if let Some(namespace_text) = &namespace_text {
                    let uri_c = make_c_text(namespace_text.get_byte_slice());
                    let mut namespace_pointer = libxml2_sys::xmlSearchNsByHref(
                        (*node_pointer).doc,
                        node_pointer,
                        uri_c.as_ptr().cast(),
                    );
                    if namespace_pointer.is_null() {
                        namespace_pointer = create_checked_namespace(
                            node_pointer,
                            namespace_text.get_byte_slice(),
                            prefix_bytes.as_deref(),
                        );
                        if namespace_pointer.is_null() {
                            error_code = NAMESPACE_ERR;
                        }
                    }
                    (*node_pointer).ns = namespace_pointer;
                }
            } else {
                error_code = INVALID_CHARACTER_ERR;
            }
        }
    }
    if error_code != 0 {
        if !node_pointer.is_null() {
            // SAFETY: the node was made above and nobody holds it.
            unsafe { libxml2_sys::xmlFreeNode(node_pointer) };
        }
        raise_dom_error(native_context, error_code, this_object.is_strict_error())?;
        return Ok(PhpValue::Bool(false));
    }
    create_node_value(native_context, node_pointer, Some(&this_object))
}

pub(crate) fn run_document_create_attribute_ns(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let namespace_text = native_context.read_optional_string_argument(0);
    let qualified_name = native_context.read_string_argument(1);
    let (this_object, document_pointer) = read_this_document(native_context)?;
    // SAFETY: a live document.
    let root_node = unsafe { libxml2_sys::xmlDocGetRootElement(document_pointer) };
    if root_node.is_null() {
        native_context.report_warning("Document Missing Root Element");
        return Ok(PhpValue::Bool(false));
    }
    let namespace_bytes = namespace_text
        .as_ref()
        .map(|namespace_text| namespace_text.get_byte_slice().to_vec())
        .unwrap_or_default();
    let (local_bytes, prefix_bytes) =
        match validate_and_extract(&namespace_bytes, qualified_name.get_byte_slice()) {
            Ok(name_parts) => name_parts,
            Err(_) => {
                raise_dom_error(native_context, NAMESPACE_ERR, this_object.is_strict_error())?;
                return Ok(PhpValue::Bool(false));
            }
        };
    let local_c = make_c_text(&local_bytes);
    // SAFETY: plain libxml2 calls on a live document.
    let attribute_pointer = unsafe {
        libxml2_sys::xmlNewDocProp(document_pointer, local_c.as_ptr().cast(), std::ptr::null())
    };
    if attribute_pointer.is_null() {
        raise_dom_error(native_context, INVALID_STATE_ERR, true)?;
        return Ok(PhpValue::Null);
    }
    let mut error_code = 0;
    if !namespace_bytes.is_empty() {
        let uri_c = make_c_text(&namespace_bytes);
        // SAFETY: plain libxml2 calls on a live document.
        unsafe {
            let mut namespace_pointer =
                libxml2_sys::xmlSearchNsByHref(document_pointer, root_node, uri_c.as_ptr().cast());
            if qualified_name.get_byte_slice() == b"xmlns"
                || prefix_bytes.as_deref() == Some(b"xml")
            {
                if namespace_pointer.is_null() {
                    let prefix_c = prefix_bytes.as_deref().map(make_c_text);
                    namespace_pointer = libxml2_sys::xmlNewNs(
                        std::ptr::null_mut(),
                        uri_c.as_ptr().cast(),
                        prefix_c
                            .as_ref()
                            .map_or(std::ptr::null(), |prefix_c| prefix_c.as_ptr().cast()),
                    );
                    nphp_ext_libxml::set_old_namespace(document_pointer, namespace_pointer);
                }
            } else if namespace_pointer.is_null() || (*namespace_pointer).prefix.is_null() {
                namespace_pointer = create_namespace_unchecked(
                    root_node,
                    &namespace_bytes,
                    Some(prefix_bytes.as_deref().unwrap_or(b"default")),
                );
                if namespace_pointer.is_null() {
                    error_code = NAMESPACE_ERR;
                }
            }
            (*attribute_pointer).ns = namespace_pointer;
        }
    }
    if error_code != 0 {
        // SAFETY: the attribute was made above and nobody holds it.
        unsafe { libxml2_sys::xmlFreeProp(attribute_pointer) };
        raise_dom_error(native_context, error_code, this_object.is_strict_error())?;
        return Ok(PhpValue::Bool(false));
    }
    create_node_value(native_context, attribute_pointer.cast(), Some(&this_object))
}

// ---- getElementById ----

pub(crate) fn run_document_get_element_by_id(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let id_text = native_context.read_string_argument(0);
    let (this_object, document_pointer) = read_this_document(native_context)?;
    let id_c = make_c_text(id_text.get_byte_slice());
    let is_modified = this_object
        .read_holder()
        .is_none_or(|document_holder| document_holder.modification_number.get() > 2);
    let mut found_node: *mut xmlNode = std::ptr::null_mut();
    // SAFETY: walking a live document.
    unsafe {
        if !is_modified {
            let attribute_pointer = libxml2_sys::xmlGetID(document_pointer, id_c.as_ptr().cast());
            if !attribute_pointer.is_null() && !(*attribute_pointer).parent.is_null() {
                found_node = (*attribute_pointer).parent;
            }
        } else {
            let base_node = document_pointer.cast::<xmlNode>();
            let mut current_node = (*base_node).children;
            'tree_walk: while !current_node.is_null() {
                if (*current_node).type_ == libxml2_sys::XML_ELEMENT_NODE {
                    let mut attribute_node = (*current_node).properties;
                    while !attribute_node.is_null() {
                        if (*attribute_node).atype == libxml2_sys::XML_ATTRIBUTE_ID
                            && nphp_ext_libxml::read_attribute_value(attribute_node)
                                == id_text.get_byte_slice()
                        {
                            found_node = current_node;
                            break 'tree_walk;
                        }
                        attribute_node = (*attribute_node).next;
                    }
                }
                current_node = find_next_in_tree(current_node, base_node);
            }
        }
    }
    if found_node.is_null() {
        return Ok(PhpValue::Null);
    }
    create_node_value(native_context, found_node, Some(&this_object))
}

// ---- importNode, adoptNode ----

/// php-src's legacy `dom_clone_node()`.
pub(crate) fn clone_legacy_node(
    node_pointer: *mut xmlNode,
    document_pointer: *mut xmlDoc,
    is_recursive: bool,
) -> *mut xmlNode {
    // SAFETY: plain libxml2 calls on live nodes.
    unsafe {
        if (*node_pointer).type_ == libxml2_sys::XML_DTD_NODE {
            let dtd_pointer = libxml2_sys::xmlCopyDtd(node_pointer.cast());
            libxml2_sys::xmlSetTreeDoc(dtd_pointer.cast(), document_pointer);
            return dtd_pointer.cast();
        }
        let extended_recursive =
            if !is_recursive && (*node_pointer).type_ == libxml2_sys::XML_ELEMENT_NODE {
                2
            } else {
                is_recursive as c_int
            };
        libxml2_sys::xmlDocCopyNode(node_pointer, document_pointer, extended_recursive)
    }
}

pub(crate) fn run_document_import_node(native_context: &mut dyn NativeContext) -> NativeResult {
    let is_recursive = native_context.is_argument_passed(1) && native_context.read_bool_argument(1);
    let (this_object, document_pointer) = read_this_document(native_context)?;
    let (_, node_pointer) = read_node_argument(native_context, 0)?;
    // SAFETY: live nodes.
    unsafe {
        let node_type = (*node_pointer).type_;
        if node_type == libxml2_sys::XML_HTML_DOCUMENT_NODE
            || node_type == libxml2_sys::XML_DOCUMENT_NODE
        {
            native_context.report_warning("Cannot import: Node Type Not Supported");
            return Ok(PhpValue::Bool(false));
        }
        let imported_node = if (*node_pointer).doc == document_pointer {
            node_pointer
        } else {
            let imported_node = clone_legacy_node(node_pointer, document_pointer, is_recursive);
            if imported_node.is_null() {
                return Ok(PhpValue::Bool(false));
            }
            if (*imported_node).type_ == libxml2_sys::XML_ATTRIBUTE_NODE
                && !(*node_pointer).ns.is_null()
                && (*imported_node).ns.is_null()
            {
                let root_node = libxml2_sys::xmlDocGetRootElement(document_pointer);
                let source_namespace = (*node_pointer).ns;
                let mut namespace_pointer = libxml2_sys::xmlSearchNsByHref(
                    document_pointer,
                    root_node,
                    (*source_namespace).href,
                );
                if namespace_pointer.is_null() || (*namespace_pointer).prefix.is_null() {
                    let prefix_bytes = if (*source_namespace).prefix.is_null() {
                        None
                    } else {
                        Some(read_text((*source_namespace).prefix).to_vec())
                    };
                    namespace_pointer = create_checked_namespace(
                        root_node,
                        read_text((*source_namespace).href),
                        prefix_bytes.as_deref(),
                    );
                    if !namespace_pointer.is_null() && root_node.is_null() {
                        nphp_ext_libxml::set_old_namespace(document_pointer, namespace_pointer);
                    }
                }
                (*imported_node).ns = namespace_pointer;
            }
            imported_node
        };
        create_node_value(native_context, imported_node, Some(&this_object))
    }
}

/// php-src's `php_dom_transfer_document_ref()`: the wrappers of a subtree
/// take the new document's holder.
fn transfer_document_holders(
    node_pointer: *mut xmlNode,
    document_holder: &Option<Rc<DocumentHolder>>,
) {
    let transfer_single = |node_pointer: *mut xmlNode| {
        if let Some(node_object) = find_node_object(node_pointer) {
            *node_object.read_payload().document_holder.borrow_mut() = document_holder.clone();
        }
    };
    let transfer_with_attributes = |node_pointer: *mut xmlNode| {
        transfer_single(node_pointer);
        // SAFETY: a live node and its attributes.
        unsafe {
            if (*node_pointer).type_ == libxml2_sys::XML_ELEMENT_NODE {
                let mut attribute_node = (*node_pointer).properties;
                while !attribute_node.is_null() {
                    transfer_single(attribute_node.cast());
                    let mut attribute_child = (*attribute_node).children;
                    while !attribute_child.is_null() {
                        transfer_single(attribute_child);
                        attribute_child = (*attribute_child).next;
                    }
                    attribute_node = (*attribute_node).next;
                }
            }
        }
    };
    transfer_with_attributes(node_pointer);
    // SAFETY: a live node.
    let mut current_node = unsafe { (*node_pointer).children };
    while !current_node.is_null() {
        transfer_with_attributes(current_node);
        current_node = find_next_in_tree(current_node, node_pointer);
    }
}

/// php-src's `php_dom_adopt_node()` (legacy DOM).
pub(crate) fn adopt_node_into(
    node_pointer: *mut xmlNode,
    document_object: &DomObject,
    new_document: *mut xmlDoc,
) -> bool {
    // SAFETY: live nodes and documents.
    unsafe {
        let old_document = (*node_pointer).doc;
        if !old_document.is_null()
            && let Some(old_object) = find_node_object(old_document.cast())
        {
            old_object.invalidate_list_cache();
        }
        if old_document != new_document {
            document_object.invalidate_list_cache();
            let adopt_status = libxml2_sys::xmlDOMWrapAdoptNode(
                std::ptr::null_mut(),
                old_document,
                node_pointer,
                new_document,
                std::ptr::null_mut(),
                0,
            );
            if adopt_status != 0 {
                return false;
            }
            transfer_document_holders(node_pointer, &document_object.read_holder());
        } else {
            libxml2_sys::xmlUnlinkNode(node_pointer);
        }
    }
    true
}

pub(crate) fn run_document_adopt_node(native_context: &mut dyn NativeContext) -> NativeResult {
    let (node_object, node_pointer) = read_node_argument(native_context, 0)?;
    // SAFETY: a live node.
    let node_type = unsafe { (*node_pointer).type_ };
    if matches!(
        node_type,
        libxml2_sys::XML_DOCUMENT_NODE
            | libxml2_sys::XML_HTML_DOCUMENT_NODE
            | libxml2_sys::XML_DOCUMENT_TYPE_NODE
            | libxml2_sys::XML_DTD_NODE
            | libxml2_sys::XML_ENTITY_NODE
            | libxml2_sys::XML_NOTATION_NODE
    ) {
        raise_dom_error(
            native_context,
            NOT_SUPPORTED_ERR,
            node_object.is_strict_error(),
        )?;
        return Ok(PhpValue::Bool(false));
    }
    let (this_object, document_pointer) = read_this_document(native_context)?;
    if !adopt_node_into(node_pointer, &this_object, document_pointer) {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Object(node_object.object_handle))
}

// ---- normalizeDocument ----

/// php-src's `php_dom_normalize_legacy()`, with its own stack instead of
/// recursion.
pub(crate) fn normalize_legacy_tree(base_node: *mut xmlNode) {
    let mut pending_items = vec![base_node];
    while let Some(parent_node) = pending_items.pop() {
        // SAFETY: walking a live subtree.
        unsafe {
            let mut child_node = (*parent_node).children;
            while !child_node.is_null() {
                match (*child_node).type_ {
                    libxml2_sys::XML_TEXT_NODE => {
                        let mut next_node = (*child_node).next;
                        while !next_node.is_null()
                            && (*next_node).type_ == libxml2_sys::XML_TEXT_NODE
                        {
                            let following_node = (*next_node).next;
                            if !(*next_node).content.is_null() {
                                libxml2_sys::xmlNodeAddContent(child_node, (*next_node).content);
                            }
                            libxml2_sys::xmlUnlinkNode(next_node);
                            if (*next_node)._private.is_null() {
                                libxml2_sys::xmlFreeNode(next_node);
                            }
                            next_node = following_node;
                        }
                        if (*child_node).content.is_null() || *(*child_node).content == 0 {
                            let next_node = (*child_node).next;
                            libxml2_sys::xmlUnlinkNode(child_node);
                            if (*child_node)._private.is_null() {
                                libxml2_sys::xmlFreeNode(child_node);
                            }
                            child_node = next_node;
                            continue;
                        }
                    }
                    libxml2_sys::XML_ELEMENT_NODE => {
                        pending_items.push(child_node);
                        let mut attribute_node = (*child_node).properties;
                        while !attribute_node.is_null() {
                            pending_items.push(attribute_node.cast());
                            attribute_node = (*attribute_node).next;
                        }
                    }
                    _ => {}
                }
                child_node = (*child_node).next;
            }
        }
    }
}

pub(crate) fn run_document_normalize_document(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let (_, document_pointer) = read_this_document(native_context)?;
    normalize_legacy_tree(document_pointer.cast());
    Ok(PhpValue::Null)
}

// ---- registerNodeClass ----

/// Whether `class_name` is `base_class` or one of its subclasses.
fn is_class_derived(
    native_context: &mut dyn NativeContext,
    class_name: &PhpString,
    base_class: &PhpString,
) -> bool {
    if class_name
        .get_byte_slice()
        .eq_ignore_ascii_case(base_class.get_byte_slice())
    {
        return true;
    }
    native_context
        .get_engine_inspector()
        .find_class_relation(&class_name.convert_to_lossy_text())
        .is_some_and(|class_relation| {
            class_relation.parent_name_items.iter().any(|parent_name| {
                parent_name
                    .get_byte_slice()
                    .eq_ignore_ascii_case(base_class.get_byte_slice())
            })
        })
}

fn is_class_abstract(native_context: &mut dyn NativeContext, class_name: &PhpString) -> bool {
    matches!(
        native_context
            .get_engine_inspector()
            .describe_class(class_name.get_byte_slice(), false),
        Ok(Some(class_description)) if class_description.is_explicit_abstract
    )
}

pub(crate) fn run_document_register_node_class(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let base_text = native_context.read_string_argument(0);
    let extended_text = native_context.read_optional_string_argument(1);
    let node_class = PhpString::from("DOMNode");
    let base_class = native_context
        .find_class_name(&base_text.convert_to_lossy_text(), true)
        .filter(|base_class| is_class_derived(native_context, base_class, &node_class));
    let Some(base_class) = base_class else {
        return Err(NativeError::create_type_error(format!(
            "DOMDocument::registerNodeClass(): Argument #1 ($baseClass) must be a class name derived from DOMNode, {} given",
            base_text.convert_to_lossy_text()
        )));
    };
    let extended_class = match &extended_text {
        Some(extended_text) => {
            match native_context.find_class_name(&extended_text.convert_to_lossy_text(), true) {
                Some(extended_class) => Some(extended_class),
                None => {
                    return Err(NativeError::create_type_error(format!(
                        "DOMDocument::registerNodeClass(): Argument #2 ($extendedClass) must be a valid class name or null, {} given",
                        extended_text.convert_to_lossy_text()
                    )));
                }
            }
        }
        None => None,
    };
    if is_class_abstract(native_context, &base_class) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "baseClass",
            "must not be an abstract class",
        ));
    }
    if let Some(extended_class) = &extended_class
        && !is_class_derived(native_context, extended_class, &base_class)
    {
        return Err(NativeError::create_throw(
            "Error",
            format!(
                "DOMDocument::registerNodeClass(): Argument #2 ($extendedClass) must be a class name derived from {} or null, {} given",
                base_class.convert_to_lossy_text(),
                extended_class.convert_to_lossy_text()
            ),
        ));
    }
    if let Some(extended_class) = &extended_class
        && is_class_abstract(native_context, extended_class)
    {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "extendedClass",
            "must not be an abstract class",
        ));
    }
    let this_object = read_this_object(native_context)?;
    if let Some(document_holder) = this_object.read_holder() {
        let lower_base = base_class.convert_to_lossy_text().to_ascii_lowercase();
        let class_map_items = &mut document_holder.document_props.borrow_mut().class_map_items;
        class_map_items.retain(|(mapped_base, _)| *mapped_base != lower_base);
        if let Some(extended_class) = extended_class {
            class_map_items.push((lower_base, extended_class.convert_to_lossy_text()));
        }
    }
    Ok(PhpValue::Bool(true))
}

// ---- HTML ----

/// php-src's `dom_load_html()`.
fn load_html_document(native_context: &mut dyn NativeContext, load_mode: LoadMode) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let parse_options = native_context.read_optional_int_argument(1).unwrap_or(0);
    if source_text.get_length() == 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            if load_mode == LoadMode::FromFile {
                "filename"
            } else {
                "source"
            },
            "must not be empty",
        ));
    }
    if parse_options > i32::MAX as i64 || parse_options < i32::MIN as i64 {
        native_context.report_warning("Invalid options");
        return Ok(PhpValue::Bool(false));
    }
    if load_mode == LoadMode::FromFile && source_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "filename",
            "must not contain any null bytes",
        ));
    }
    if load_mode == LoadMode::FromString && source_text.get_length() > i32::MAX as usize {
        native_context.report_warning("Input string is too long");
        return Ok(PhpValue::Bool(false));
    }
    let this_object = read_this_object(native_context)?;
    let source_bytes = source_text.get_byte_slice();
    let new_document = run_libxml(native_context, || {
        // SAFETY: plain libxml2 parser calls; the context is freed here.
        unsafe {
            let parser_context = match load_mode {
                LoadMode::FromFile => {
                    let path_c = make_c_text(source_bytes);
                    libxml2_sys::htmlCreateFileParserCtxt(path_c.as_ptr(), std::ptr::null())
                }
                LoadMode::FromString => libxml2_sys::nphp_html_create_memory_parser(
                    source_bytes.as_ptr().cast(),
                    source_bytes.len() as c_int,
                ),
            };
            if parser_context.is_null() {
                return std::ptr::null_mut();
            }
            libxml2_sys::nphp_parser_use_php_handlers(parser_context);
            libxml2_sys::nphp_parser_sanitize_options(parser_context);
            if parse_options != 0 {
                libxml2_sys::htmlCtxtUseOptions(parser_context, parse_options as c_int);
            }
            libxml2_sys::htmlParseDocument(parser_context);
            let new_document = libxml2_sys::nphp_parser_take_document(parser_context);
            libxml2_sys::htmlFreeParserCtxt(parser_context);
            new_document
        }
    });
    finish_loading_document(native_context, &this_object, new_document)
}

pub(crate) fn run_document_load_html(native_context: &mut dyn NativeContext) -> NativeResult {
    load_html_document(native_context, LoadMode::FromString)
}

pub(crate) fn run_document_load_html_file(native_context: &mut dyn NativeContext) -> NativeResult {
    load_html_document(native_context, LoadMode::FromFile)
}

pub(crate) fn run_document_save_html_file(native_context: &mut dyn NativeContext) -> NativeResult {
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
    let (this_object, document_pointer) = read_this_document(native_context)?;
    let is_formatted = this_object.read_payload().read_props().format_output;
    let file_c = make_c_text(file_name.get_byte_slice());
    let written_count = run_libxml(native_context, || {
        // SAFETY: plain libxml2 calls on a live document.
        unsafe {
            let encoding_pointer = libxml2_sys::htmlGetMetaEncoding(document_pointer);
            libxml2_sys::htmlSaveFileFormat(
                file_c.as_ptr(),
                document_pointer,
                encoding_pointer.cast(),
                is_formatted as c_int,
            )
        }
    });
    let call_result = if written_count == -1 {
        Ok(PhpValue::Bool(false))
    } else {
        Ok(PhpValue::Int(written_count as i64))
    };
    finish_libxml_call(native_context, call_result)
}

pub(crate) fn run_document_save_html(native_context: &mut dyn NativeContext) -> NativeResult {
    let saved_node = match native_context.read_argument(0).resolve_reference() {
        PhpValue::Object(_) => Some(read_node_argument(native_context, 0)?),
        _ => None,
    };
    let (this_object, document_pointer) = read_this_document(native_context)?;
    let is_formatted = this_object.read_payload().read_props().format_output;
    let call_result = match saved_node {
        Some((_, node_pointer)) => {
            // SAFETY: a live node.
            if unsafe { (*node_pointer).doc } != document_pointer {
                raise_dom_error(
                    native_context,
                    WRONG_DOCUMENT_ERR,
                    this_object.is_strict_error(),
                )?;
                return Ok(PhpValue::Bool(false));
            }
            let mut output_bytes: Vec<u8> = Vec::new();
            run_libxml(native_context, || {
                // SAFETY: plain libxml2 calls; the buffer outlives the
                // output buffer.
                unsafe {
                    let output_buffer = libxml2_sys::xmlOutputBufferCreateIO(
                        Some(append_output_bytes),
                        None,
                        (&mut output_bytes as *mut Vec<u8>).cast(),
                        std::ptr::null_mut(),
                    );
                    if output_buffer.is_null() {
                        return;
                    }
                    if (*node_pointer).type_ == libxml2_sys::XML_DOCUMENT_FRAG_NODE {
                        let mut child_node = (*node_pointer).children;
                        while !child_node.is_null() {
                            libxml2_sys::htmlNodeDumpFormatOutput(
                                output_buffer,
                                document_pointer,
                                child_node,
                                std::ptr::null(),
                                is_formatted as c_int,
                            );
                            child_node = (*child_node).next;
                        }
                    } else {
                        libxml2_sys::htmlNodeDumpFormatOutput(
                            output_buffer,
                            document_pointer,
                            node_pointer,
                            std::ptr::null(),
                            is_formatted as c_int,
                        );
                    }
                    libxml2_sys::xmlOutputBufferFlush(output_buffer);
                    libxml2_sys::xmlOutputBufferClose(output_buffer);
                }
            });
            Ok(PhpValue::String(PhpString::from(output_bytes)))
        }
        None => {
            let dumped_bytes = run_libxml(native_context, || {
                let mut memory_pointer: *mut u8 = std::ptr::null_mut();
                let mut memory_size: c_int = 0;
                // SAFETY: plain libxml2 call on a live document.
                unsafe {
                    libxml2_sys::htmlDocDumpMemoryFormat(
                        document_pointer,
                        &mut memory_pointer,
                        &mut memory_size,
                        is_formatted as c_int,
                    );
                }
                if memory_pointer.is_null() {
                    return None;
                }
                // SAFETY: libxml2 allocated `memory_size` bytes.
                let dumped_bytes = unsafe {
                    std::slice::from_raw_parts(memory_pointer, memory_size.max(0) as usize).to_vec()
                };
                // SAFETY: freed once.
                unsafe { libxml2_sys::nphp_xml_free(memory_pointer.cast()) };
                (memory_size > 0).then_some(dumped_bytes)
            });
            match dumped_bytes {
                Some(dumped_bytes) => Ok(PhpValue::String(PhpString::from(dumped_bytes))),
                None => Ok(PhpValue::Bool(false)),
            }
        }
    };
    finish_libxml_call(native_context, call_result)
}

// ---- validation ----

/// php-src's `PHP_LIBXML_SANITIZE_GLOBALS()`/`RESTORE_GLOBALS()` around
/// an operation.
fn run_sanitized<ResultType>(sanitized_operation: impl FnOnce() -> ResultType) -> ResultType {
    let mut saved_values = [0 as c_int; 6];
    // SAFETY: the thread's own libxml2 defaults, restored below.
    unsafe { libxml2_sys::nphp_sanitize_parser_globals(saved_values.as_mut_ptr()) };
    let operation_result = sanitized_operation();
    // SAFETY: as above.
    unsafe { libxml2_sys::nphp_restore_parser_globals(saved_values.as_ptr()) };
    operation_result
}

pub(crate) fn run_document_validate(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, document_pointer) = read_this_document(native_context)?;
    let is_valid = run_libxml(native_context, || {
        run_sanitized(|| {
            // SAFETY: plain libxml2 calls on a live document.
            unsafe {
                let valid_context = libxml2_sys::nphp_new_php_valid_ctxt();
                if valid_context.is_null() {
                    return false;
                }
                let is_valid =
                    libxml2_sys::xmlValidateDocument(valid_context, document_pointer) != 0;
                libxml2_sys::xmlFreeValidCtxt(valid_context);
                is_valid
            }
        })
    });
    finish_libxml_call(native_context, Ok(PhpValue::Bool(is_valid)))
}

/// Which schema language a validation uses.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SchemaKind {
    XmlSchema,
    RelaxNg,
}

/// What a schema validation ended with.
enum SchemaOutcome {
    InvalidSchema,
    NoContext,
    Validated(bool),
}

/// php-src's `dom_document_schema_validate()` and
/// `dom_document_relaxNG_validate()`.
fn validate_with_schema(
    native_context: &mut dyn NativeContext,
    load_mode: LoadMode,
    schema_kind: SchemaKind,
) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let validation_flags = if schema_kind == SchemaKind::XmlSchema {
        native_context.read_optional_int_argument(1).unwrap_or(0)
    } else {
        0
    };
    let parameter_name = if load_mode == LoadMode::FromFile {
        "filename"
    } else {
        "source"
    };
    if source_text.get_length() == 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            parameter_name,
            "must not be empty",
        ));
    }
    let (_, document_pointer) = read_this_document(native_context)?;
    let mut schema_file = None;
    if load_mode == LoadMode::FromFile {
        if source_text.get_byte_slice().contains(&0) {
            return Err(native_context.create_argument_error(
                "ValueError",
                1,
                parameter_name,
                "must not contain any null bytes",
            ));
        }
        match resolve_file_path(native_context, source_text.get_byte_slice()) {
            Some(file_path) => schema_file = Some(make_c_text(&file_path)),
            None => {
                native_context.report_warning(if schema_kind == SchemaKind::XmlSchema {
                    "Invalid Schema file source"
                } else {
                    "Invalid RelaxNG file source"
                });
                return Ok(PhpValue::Bool(false));
            }
        }
    }
    let source_bytes = source_text.get_byte_slice();
    let validation_outcome = run_libxml(native_context, || {
        // SAFETY: plain libxml2 calls; every context is freed here.
        unsafe {
            match schema_kind {
                SchemaKind::XmlSchema => {
                    let schema_pointer = run_sanitized(|| {
                        let schema_parser = match &schema_file {
                            Some(schema_file) => {
                                libxml2_sys::xmlSchemaNewParserCtxt(schema_file.as_ptr())
                            }
                            None => libxml2_sys::xmlSchemaNewMemParserCtxt(
                                source_bytes.as_ptr().cast(),
                                source_bytes.len() as c_int,
                            ),
                        };
                        if schema_parser.is_null() {
                            return std::ptr::null_mut();
                        }
                        libxml2_sys::nphp_schema_parser_use_php_handlers(schema_parser);
                        let schema_pointer = libxml2_sys::xmlSchemaParse(schema_parser);
                        libxml2_sys::xmlSchemaFreeParserCtxt(schema_parser);
                        schema_pointer
                    });
                    if schema_pointer.is_null() {
                        return SchemaOutcome::InvalidSchema;
                    }
                    let valid_context = libxml2_sys::xmlSchemaNewValidCtxt(schema_pointer);
                    if valid_context.is_null() {
                        libxml2_sys::xmlSchemaFree(schema_pointer);
                        return SchemaOutcome::NoContext;
                    }
                    let is_valid = run_sanitized(|| {
                        libxml2_sys::xmlSchemaSetValidOptions(
                            valid_context,
                            (validation_flags & SCHEMA_CREATE_FLAG) as c_int,
                        );
                        libxml2_sys::nphp_schema_use_php_handlers(valid_context);
                        libxml2_sys::xmlSchemaValidateDoc(valid_context, document_pointer) == 0
                    });
                    libxml2_sys::xmlSchemaFree(schema_pointer);
                    libxml2_sys::xmlSchemaFreeValidCtxt(valid_context);
                    SchemaOutcome::Validated(is_valid)
                }
                SchemaKind::RelaxNg => {
                    let schema_parser = match &schema_file {
                        Some(schema_file) => {
                            libxml2_sys::xmlRelaxNGNewParserCtxt(schema_file.as_ptr())
                        }
                        None => libxml2_sys::xmlRelaxNGNewMemParserCtxt(
                            source_bytes.as_ptr().cast(),
                            source_bytes.len() as c_int,
                        ),
                    };
                    let schema_pointer = run_sanitized(|| {
                        if schema_parser.is_null() {
                            return std::ptr::null_mut();
                        }
                        libxml2_sys::nphp_relaxng_parser_use_php_handlers(schema_parser);
                        let schema_pointer = libxml2_sys::xmlRelaxNGParse(schema_parser);
                        libxml2_sys::xmlRelaxNGFreeParserCtxt(schema_parser);
                        schema_pointer
                    });
                    if schema_pointer.is_null() {
                        return SchemaOutcome::InvalidSchema;
                    }
                    let valid_context = libxml2_sys::xmlRelaxNGNewValidCtxt(schema_pointer);
                    if valid_context.is_null() {
                        libxml2_sys::xmlRelaxNGFree(schema_pointer);
                        return SchemaOutcome::NoContext;
                    }
                    libxml2_sys::nphp_relaxng_use_php_handlers(valid_context);
                    let is_valid =
                        libxml2_sys::xmlRelaxNGValidateDoc(valid_context, document_pointer) == 0;
                    libxml2_sys::xmlRelaxNGFree(schema_pointer);
                    libxml2_sys::xmlRelaxNGFreeValidCtxt(valid_context);
                    SchemaOutcome::Validated(is_valid)
                }
            }
        }
    });
    let call_result = match validation_outcome {
        SchemaOutcome::InvalidSchema => {
            if schema_kind == SchemaKind::RelaxNg
                || !nphp_ext_libxml::has_pending_exception(native_context)
            {
                native_context.report_warning(if schema_kind == SchemaKind::XmlSchema {
                    "Invalid Schema"
                } else {
                    "Invalid RelaxNG"
                });
            }
            Ok(PhpValue::Bool(false))
        }
        SchemaOutcome::NoContext => Err(NativeError::create_throw(
            "Error",
            if schema_kind == SchemaKind::XmlSchema {
                "Invalid Schema Validation Context"
            } else {
                "Invalid RelaxNG Validation Context"
            },
        )),
        SchemaOutcome::Validated(is_valid) => Ok(PhpValue::Bool(is_valid)),
    };
    finish_libxml_call(native_context, call_result)
}

/// `LIBXML_SCHEMA_CREATE` (libxml2's `XML_SCHEMA_VAL_VC_I_CREATE`).
const SCHEMA_CREATE_FLAG: i64 = 1;

pub(crate) fn run_document_schema_validate(native_context: &mut dyn NativeContext) -> NativeResult {
    validate_with_schema(native_context, LoadMode::FromFile, SchemaKind::XmlSchema)
}

pub(crate) fn run_document_schema_validate_source(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    validate_with_schema(native_context, LoadMode::FromString, SchemaKind::XmlSchema)
}

pub(crate) fn run_document_relaxng_validate(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    validate_with_schema(native_context, LoadMode::FromFile, SchemaKind::RelaxNg)
}

pub(crate) fn run_document_relaxng_validate_source(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    validate_with_schema(native_context, LoadMode::FromString, SchemaKind::RelaxNg)
}

// ---- xinclude ----

/// Detaches a node's wrapper from it (php-src's
/// `php_libxml_node_free_resource()` on a node still in the tree).
fn detach_node_object(node_pointer: *mut xmlNode) {
    if let Some(node_object) = find_node_object(node_pointer) {
        let dom_payload = node_object.read_payload();
        dom_payload.node_pointer.set(std::ptr::null_mut());
        dom_payload.registered_id.set(0);
        // SAFETY: a live node.
        unsafe { (*node_pointer)._private = std::ptr::null_mut() };
        let old_holder = dom_payload.document_holder.borrow_mut().take();
        drop(old_holder);
    }
}

/// php-src's `dom_xinclude_strip_references_for_attributes()`.
fn detach_attribute_objects(element_node: *mut xmlNode) {
    // SAFETY: a live element and its attributes.
    unsafe {
        let mut attribute_node = (*element_node).properties;
        while !attribute_node.is_null() {
            detach_node_object(attribute_node.cast());
            let mut attribute_child = (*attribute_node).children;
            while !attribute_child.is_null() {
                detach_node_object(attribute_child);
                attribute_child = (*attribute_child).next;
            }
            attribute_node = (*attribute_node).next;
        }
    }
}

/// php-src's `dom_xinclude_strip_references()`.
fn detach_subtree_objects(base_node: *mut xmlNode) {
    detach_node_object(base_node);
    detach_attribute_objects(base_node);
    // SAFETY: a live node.
    let mut current_node = unsafe { (*base_node).children };
    while !current_node.is_null() {
        detach_node_object(current_node);
        // SAFETY: a live node.
        if unsafe { (*current_node).type_ } == libxml2_sys::XML_ELEMENT_NODE {
            detach_attribute_objects(current_node);
        }
        current_node = find_next_in_tree(current_node, base_node);
    }
}

/// php-src's `dom_xinclude_strip_fallback_references()`.
fn detach_include_objects(document_node: *mut xmlNode) {
    // SAFETY: walking a live document.
    let mut current_node = unsafe { (*document_node).children };
    while !current_node.is_null() {
        // SAFETY: a live node.
        unsafe {
            if (*current_node).type_ == libxml2_sys::XML_ELEMENT_NODE
                && !(*current_node).ns.is_null()
                && read_text((*current_node).name) == b"include"
            {
                let namespace_href = read_text((*(*current_node).ns).href);
                if namespace_href == b"http://www.w3.org/2001/XInclude"
                    || namespace_href == b"http://www.w3.org/2003/XInclude"
                {
                    detach_subtree_objects(current_node);
                }
            }
        }
        current_node = find_next_in_tree(current_node, document_node);
    }
}

pub(crate) fn run_document_xinclude(native_context: &mut dyn NativeContext) -> NativeResult {
    let include_flags = native_context.read_optional_int_argument(0).unwrap_or(0);
    if include_flags > i32::MAX as i64 || include_flags < i32::MIN as i64 {
        native_context.report_warning("Invalid flags");
        return Ok(PhpValue::Bool(false));
    }
    let (this_object, document_pointer) = read_this_document(native_context)?;
    detach_include_objects(document_pointer.cast());
    let include_status = run_libxml(native_context, || {
        run_sanitized(|| {
            // SAFETY: plain libxml2 call on a live document.
            unsafe {
                libxml2_sys::xmlXIncludeProcessFlags(
                    document_pointer,
                    include_flags as c_int | libxml2_sys::XML_PARSE_NOXINCNODE,
                )
            }
        })
    });
    this_object.invalidate_list_cache();
    let call_result = if include_status != 0 {
        Ok(PhpValue::Int(include_status as i64))
    } else {
        Ok(PhpValue::Bool(false))
    };
    finish_libxml_call(native_context, call_result)
}
