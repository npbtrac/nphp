//! `DOMDocument`, ported from php-src's `document.c` (legacy DOM paths).

use std::ffi::c_int;
use std::rc::Rc;

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpString, PhpValue,
};
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlDoc, xmlNode};

use crate::dom_object::{
    DocumentHolder, DomObject, INVALID_CHARACTER_ERR, INVALID_STATE_ERR, WRONG_DOCUMENT_ERR,
    create_node_value, finish_libxml_call, make_c_text, raise_dom_error, read_node_argument,
    read_this_node, read_this_object, run_libxml, take_text,
};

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
    if os_path.is_absolute() {
        return Some(path_bytes.to_vec());
    }
    let current_directory = std::env::current_dir().ok()?;
    Some(nphp_ext_api::php_stream::convert_path_to_bytes(
        &current_directory.join(os_path),
    ))
}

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
    let value_text = native_context.read_optional_string_argument(1);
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
            cdata_bytes.as_ptr(),
            cdata_bytes.len() as c_int,
        )
    };
    return_new_node(native_context, &this_object, node_pointer)
}

pub(crate) fn run_document_create_processing_instruction(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let target_name = native_context.read_string_argument(0);
    let data_text = native_context.read_optional_string_argument(1);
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

/// The holder of `$this`'s document (for helpers of the other methods).
pub(crate) fn read_document_holder(this_object: &DomObject) -> Option<Rc<DocumentHolder>> {
    this_object.read_holder()
}

/// Copies and frees a libxml2 string into a PHP value (null for NULL).
pub(crate) fn take_text_value(text_pointer: *mut u8) -> PhpValue {
    match take_text(text_pointer) {
        Some(text_bytes) => PhpValue::String(PhpString::from(text_bytes)),
        None => PhpValue::Null,
    }
}

fn report_unfinished(native_context: &mut dyn NativeContext) -> NativeResult {
    Err(NativeError::create_throw(
        "Error",
        format!(
            "nphp: not supported yet: {}()",
            native_context.get_function_name()
        ),
    ))
}

macro_rules! define_unfinished_handlers {
    ($($handler_name:ident),* $(,)?) => {
        $(
            pub(crate) fn $handler_name(native_context: &mut dyn NativeContext) -> NativeResult {
                report_unfinished(native_context)
            }
        )*
    };
}

define_unfinished_handlers!(
    run_document_create_attribute_ns,
    run_document_create_element_ns,
    run_document_get_element_by_id,
    run_document_import_node,
    run_document_normalize_document,
    run_document_register_node_class,
    run_document_load_html,
    run_document_load_html_file,
    run_document_save_html,
    run_document_save_html_file,
    run_document_schema_validate,
    run_document_schema_validate_source,
    run_document_relaxng_validate,
    run_document_relaxng_validate_source,
    run_document_validate,
    run_document_xinclude,
    run_document_adopt_node,
);
