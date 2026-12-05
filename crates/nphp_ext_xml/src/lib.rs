//! PHP's `xml` extension: the expat-style `xml_parser_*()` functions,
//! ported from php-src's `ext/xml/xml.c` (PHP 8.5.13) on libxml2.
//!
//! As in PHP built on libxml2, the expat API is php-src's compatibility
//! layer over libxml2's SAX parser (`ext/xml/compat.c`), kept as C in
//! `nphp_libxml2_sys` (`shim/nphp_xml_compat.c`). Its callbacks are the
//! Rust functions here, which call the PHP handlers and build
//! `xml_parse_into_struct()`'s arrays the way `xml.c` does.

use std::cell::RefCell;
use std::ffi::{c_int, c_void};
use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, ExtensionModule, NativeClass, NativeContext, NativeContextShortcut, NativeError,
    NativeHandler, NativeResult, ObjectHandle, ObjectPayload, PhpArray, PhpReference, PhpString,
    PhpValue, make_string_value, read_utf8_char,
};
use nphp_ext_libxml::{
    has_pending_exception, keep_callback_error, run_libxml_operation, take_callback_error,
    with_active_context,
};
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{nphp_xml_parser, xmlChar};

/// The `xml` extension.
pub static XML_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "xml",
    extension_version: "8.5.13",
    stub_source: include_str!("xml.stub.php"),
    function_items: XML_FUNCTION_ITEMS,
    method_items: &[],
    class_items: XML_CLASS_ITEMS,
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

const PARSER_CLASS_NAME: &str = "XMLParser";

const XML_CLASS_ITEMS: &[NativeClass] = &[NativeClass {
    class_name: PARSER_CLASS_NAME,
    create_payload: Some(create_parser_payload),
}];

const XML_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("xml_parser_create", run_parser_create),
    ("xml_parser_create_ns", run_parser_create_ns),
    ("xml_set_object", run_set_object),
    ("xml_set_element_handler", run_set_element_handler),
    (
        "xml_set_character_data_handler",
        run_set_character_data_handler,
    ),
    (
        "xml_set_processing_instruction_handler",
        run_set_processing_instruction_handler,
    ),
    ("xml_set_default_handler", run_set_default_handler),
    (
        "xml_set_unparsed_entity_decl_handler",
        run_set_unparsed_entity_decl_handler,
    ),
    (
        "xml_set_notation_decl_handler",
        run_set_notation_decl_handler,
    ),
    (
        "xml_set_external_entity_ref_handler",
        run_set_external_entity_ref_handler,
    ),
    (
        "xml_set_start_namespace_decl_handler",
        run_set_start_namespace_decl_handler,
    ),
    (
        "xml_set_end_namespace_decl_handler",
        run_set_end_namespace_decl_handler,
    ),
    ("xml_parse", run_parse),
    ("xml_parse_into_struct", run_parse_into_struct),
    ("xml_get_error_code", run_get_error_code),
    ("xml_error_string", run_error_string),
    ("xml_get_current_line_number", run_get_current_line_number),
    (
        "xml_get_current_column_number",
        run_get_current_column_number,
    ),
    ("xml_get_current_byte_index", run_get_current_byte_index),
    ("xml_parser_free", run_parser_free),
    ("xml_parser_set_option", run_parser_set_option),
    ("xml_parser_get_option", run_parser_get_option),
];

/// php-src's `XML_MAXLEVEL`: `xml_parse_into_struct()` keeps this many
/// levels.
const MAX_TAG_LEVEL: i64 = 255;

const OPTION_CASE_FOLDING: i64 = 1;
const OPTION_TARGET_ENCODING: i64 = 2;
const OPTION_SKIP_TAGSTART: i64 = 3;
const OPTION_SKIP_WHITE: i64 = 4;
const OPTION_PARSE_HUGE: i64 = 5;

/// The target encodings (php-src's `xml_encodings`).
const ENCODING_NAME_ITEMS: [&str; 3] = ["ISO-8859-1", "US-ASCII", "UTF-8"];

/// The PHP handlers a parser can have, in php-src's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HandlerSlot {
    StartElement,
    EndElement,
    CharacterData,
    ProcessingInstruction,
    DefaultData,
    UnparsedEntityDecl,
    NotationDecl,
    ExternalEntityRef,
    StartNamespaceDecl,
    EndNamespaceDecl,
}

impl HandlerSlot {
    const SLOT_COUNT: usize = 10;

    /// The function that sets the handler, as `xml_set_object()`'s
    /// error names it.
    fn get_setter_name(self) -> &'static str {
        match self {
            HandlerSlot::StartElement | HandlerSlot::EndElement => "xml_set_element_handler()",
            HandlerSlot::CharacterData => "xml_set_character_data_handler()",
            HandlerSlot::ProcessingInstruction => "xml_set_processing_instruction_handler()",
            HandlerSlot::DefaultData => "xml_set_default_handler()",
            HandlerSlot::UnparsedEntityDecl => "xml_set_unparsed_entity_decl_handler()",
            HandlerSlot::NotationDecl => "xml_set_notation_decl_handler()",
            HandlerSlot::ExternalEntityRef => "xml_set_external_entity_ref_handler()",
            HandlerSlot::StartNamespaceDecl => "xml_set_start_namespace_decl_handler()",
            HandlerSlot::EndNamespaceDecl => "xml_set_end_namespace_decl_handler()",
        }
    }

    const ALL_ITEMS: [HandlerSlot; HandlerSlot::SLOT_COUNT] = [
        HandlerSlot::StartElement,
        HandlerSlot::EndElement,
        HandlerSlot::CharacterData,
        HandlerSlot::ProcessingInstruction,
        HandlerSlot::DefaultData,
        HandlerSlot::UnparsedEntityDecl,
        HandlerSlot::NotationDecl,
        HandlerSlot::ExternalEntityRef,
        HandlerSlot::StartNamespaceDecl,
        HandlerSlot::EndNamespaceDecl,
    ];
}

/// A PHP handler: a callable, or a method name looked up on the object
/// of `xml_set_object()` (deprecated since PHP 8.4).
#[derive(Clone)]
enum ParserHandler {
    Callable(PhpValue),
    ObjectMethod {
        bound_object: ObjectHandle,
        method_name: PhpString,
    },
}

/// php-src's `xml_parser` struct, without the parser itself.
struct ParserState {
    target_encoding: &'static str,
    handler_items: [Option<ParserHandler>; HandlerSlot::SLOT_COUNT],
    bound_object: Option<ObjectHandle>,
    /// The parser's own object while it parses (php-src's `index`), the
    /// first argument of every handler.
    parsing_object: Option<ObjectHandle>,
    /// The variables `xml_parse_into_struct()` fills (its `$values` and
    /// `$index`), changed as the parser goes, as php-src keeps them.
    data_array: Option<PhpReference>,
    info_array: Option<PhpReference>,
    tag_level: i64,
    tag_offset: i64,
    current_tag_number: i64,
    current_tag_key: Option<ArrayKey>,
    level_tag_items: Option<Vec<Option<PhpString>>>,
    was_last_open: bool,
    should_skip_white: bool,
    is_parsing: bool,
    should_parse_huge: bool,
    is_case_folding: bool,
}

impl Default for ParserState {
    fn default() -> Self {
        ParserState {
            target_encoding: "UTF-8",
            handler_items: Default::default(),
            bound_object: None,
            parsing_object: None,
            data_array: None,
            info_array: None,
            tag_level: 0,
            tag_offset: 0,
            current_tag_number: 0,
            current_tag_key: None,
            level_tag_items: None,
            was_last_open: false,
            should_skip_white: false,
            is_parsing: false,
            should_parse_huge: false,
            is_case_folding: true,
        }
    }
}

/// The Rust data of an `XMLParser` object.
struct XmlParserPayload {
    compat_parser: RefCell<*mut nphp_xml_parser>,
    parser_state: RefCell<ParserState>,
}

impl Drop for XmlParserPayload {
    fn drop(&mut self) {
        let compat_parser = *self.compat_parser.get_mut();
        if !compat_parser.is_null() {
            // SAFETY: the parser is owned here and freed once.
            unsafe { libxml2_sys::nphp_xml_parser_free(compat_parser) };
        }
    }
}

impl ObjectPayload for XmlParserPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        let Ok(mut parser_state) = self.parser_state.try_borrow_mut() else {
            return Vec::new();
        };
        let mut owned_items = Vec::new();
        for handler_item in parser_state.handler_items.iter_mut() {
            match handler_item.take() {
                Some(ParserHandler::Callable(callable_value)) => owned_items.push(callable_value),
                Some(ParserHandler::ObjectMethod { bound_object, .. }) => {
                    owned_items.push(PhpValue::Object(bound_object))
                }
                None => {}
            }
        }
        if let Some(bound_object) = parser_state.bound_object.take() {
            owned_items.push(PhpValue::Object(bound_object));
        }
        if let Some(data_array) = parser_state.data_array.take() {
            owned_items.push(PhpValue::Reference(data_array));
        }
        if let Some(info_array) = parser_state.info_array.take() {
            owned_items.push(PhpValue::Reference(info_array));
        }
        owned_items
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn is_uncloneable(&self) -> bool {
        true
    }
}

fn create_parser_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(XmlParserPayload {
        compat_parser: RefCell::new(std::ptr::null_mut()),
        parser_state: RefCell::new(ParserState::default()),
    })
}

/// The parser argument's object and data.
fn read_parser_argument(
    native_context: &mut dyn NativeContext,
) -> Result<(ObjectHandle, Rc<dyn ObjectPayload>), NativeError> {
    let PhpValue::Object(parser_object) = native_context.read_argument(0) else {
        return Err(NativeError::create_type_error(
            "XMLParser object expected".to_string(),
        ));
    };
    let native_payload = parser_object
        .get_native_payload()
        .filter(|native_payload| native_payload.as_any().is::<XmlParserPayload>())
        .ok_or_else(|| NativeError::create_throw("Error", "XMLParser object is not initialized"))?;
    if read_xml_payload(&native_payload)
        .compat_parser
        .borrow()
        .is_null()
    {
        return Err(NativeError::create_throw(
            "Error",
            "XMLParser object is not initialized",
        ));
    }
    Ok((parser_object, native_payload))
}

fn read_xml_payload(native_payload: &Rc<dyn ObjectPayload>) -> &XmlParserPayload {
    native_payload
        .as_any()
        .downcast_ref::<XmlParserPayload>()
        .expect("read_parser_argument keeps only parser payloads")
}

fn get_compat_parser(xml_payload: &XmlParserPayload) -> *mut nphp_xml_parser {
    *xml_payload.compat_parser.borrow()
}

// ---- text conversion ----

/// php-src's `xml_utf8_decode()`: UTF-8 to the target encoding, one byte
/// per character, `?` for what it can't hold.
fn decode_utf8_text(source_bytes: &[u8], target_encoding: &str) -> Vec<u8> {
    let highest_code = match target_encoding {
        "ISO-8859-1" => 0xFF,
        "US-ASCII" => 0x7F,
        _ => return source_bytes.to_vec(),
    };
    let mut decoded_bytes = Vec::with_capacity(source_bytes.len());
    let mut byte_position = 0;
    while byte_position < source_bytes.len() {
        let code_point = match read_utf8_char(source_bytes, byte_position) {
            Ok((code_point, char_length)) => {
                byte_position += char_length;
                if code_point > 0xFF {
                    u32::from(b'?')
                } else {
                    code_point
                }
            }
            Err(invalid_length) => {
                byte_position += invalid_length;
                u32::from(b'?')
            }
        };
        decoded_bytes.push(if code_point > highest_code {
            b'?'
        } else {
            code_point as u8
        });
    }
    decoded_bytes
}

/// php-src's `xml_xmlchar_zval()`: the text in the target encoding, or
/// false for none.
fn make_text_value(text_bytes: Option<&[u8]>, target_encoding: &str) -> PhpValue {
    match text_bytes {
        Some(text_bytes) => make_string_value(&decode_utf8_text(text_bytes, target_encoding)),
        None => PhpValue::Bool(false),
    }
}

/// php-src's `xml_decode_tag()`.
fn decode_tag_name(parser_state: &ParserState, tag_bytes: &[u8]) -> PhpString {
    let mut decoded_bytes = decode_utf8_text(tag_bytes, parser_state.target_encoding);
    if parser_state.is_case_folding {
        decoded_bytes.make_ascii_uppercase();
    }
    PhpString::from(decoded_bytes)
}

/// php-src's `xml_stripped_tag()`.
fn strip_tag_name(tag_name: &PhpString, tag_offset: i64) -> PhpString {
    let name_bytes = tag_name.get_byte_slice();
    if tag_offset == 0 {
        tag_name.clone()
    } else if tag_offset as usize >= name_bytes.len() {
        PhpString::create_empty()
    } else {
        PhpString::from(&name_bytes[tag_offset as usize..])
    }
}

fn make_string_key(key_text: &str) -> ArrayKey {
    ArrayKey::String(PhpString::from(key_text))
}

/// Runs `array_update` on the array a variable holds; `None` when it
/// holds something else (php-src's `xml_get_separated_data()`).
fn update_array_variable<ResultType>(
    array_variable: &PhpReference,
    array_update: impl FnOnce(&mut PhpArray) -> ResultType,
) -> Option<ResultType> {
    array_variable.update_value(|variable_value| match variable_value {
        PhpValue::Array(variable_array) => Some(array_update(variable_array)),
        _ => None,
    })
}

/// php-src's `xml_add_to_info()`.
fn add_tag_to_info(parser_state: &mut ParserState, tag_name: &PhpString) {
    let current_tag_number = parser_state.current_tag_number;
    let Some(info_array) = &parser_state.info_array else {
        return;
    };
    let was_added = update_array_variable(info_array, |info_array| {
        let tag_key = ArrayKey::String(tag_name.clone());
        if info_array.get_value(&tag_key).is_none() {
            info_array.set_value(tag_key.clone(), PhpValue::Array(PhpArray::create_empty()));
        }
        if let Some(PhpValue::Array(number_array)) = info_array.get_value_mut(&tag_key) {
            let _ = number_array.push_value(PhpValue::Int(current_tag_number));
        }
    });
    if was_added.is_some() {
        parser_state.current_tag_number += 1;
    }
}

/// php-src's `xml_get_ctag()`: runs `tag_update` on the array of the
/// last open tag.
fn update_current_tag(parser_state: &ParserState, tag_update: impl FnOnce(&mut PhpArray)) {
    let (Some(data_array), Some(current_tag_key)) =
        (&parser_state.data_array, &parser_state.current_tag_key)
    else {
        return;
    };
    update_array_variable(data_array, |data_array| {
        if let Some(PhpValue::Array(tag_array)) = data_array.get_value_mut(current_tag_key) {
            tag_update(tag_array);
        }
    });
}

// ---- calling the PHP handlers ----

/// Calls a parser's PHP handler with the parser and `argument_items`;
/// `None` when it has none, it threw, or an exception is pending.
fn call_parser_handler(
    native_context: &mut dyn NativeContext,
    xml_payload: &XmlParserPayload,
    handler_slot: HandlerSlot,
    argument_items: Vec<PhpValue>,
) -> Option<PhpValue> {
    if has_pending_exception(native_context) {
        return None;
    }
    let (parser_handler, parser_object) = {
        let parser_state = xml_payload.parser_state.borrow();
        (
            parser_state.handler_items[handler_slot as usize].clone()?,
            parser_state.parsing_object.clone()?,
        )
    };
    let mut full_argument_items = Vec::with_capacity(argument_items.len() + 1);
    full_argument_items.push(PhpValue::Object(parser_object));
    full_argument_items.extend(argument_items);
    let call_result = match &parser_handler {
        ParserHandler::Callable(callable_value) => {
            native_context.call_value(callable_value, full_argument_items)
        }
        ParserHandler::ObjectMethod {
            bound_object,
            method_name,
        } => native_context.call_method(
            bound_object,
            &method_name.convert_to_lossy_text(),
            full_argument_items,
        ),
    };
    match call_result {
        Ok(returned_value) => Some(returned_value),
        Err(native_error) => {
            keep_callback_error(native_context, native_error);
            None
        }
    }
}

fn has_parser_handler(xml_payload: &XmlParserPayload, handler_slot: HandlerSlot) -> bool {
    xml_payload.parser_state.borrow().handler_items[handler_slot as usize].is_some()
}

fn read_target_encoding(xml_payload: &XmlParserPayload) -> &'static str {
    xml_payload.parser_state.borrow().target_encoding
}

/// # Safety
/// `text_pointer` is NULL or NUL-terminated.
unsafe fn read_optional_text<'text>(text_pointer: *const xmlChar) -> Option<&'text [u8]> {
    // SAFETY: as the caller promises.
    (!text_pointer.is_null()).then(|| unsafe { libxml2_sys::read_xml_bytes(text_pointer) })
}

/// # Safety
/// `user_data` is NULL or the payload of a parser that is parsing.
unsafe fn read_user_payload<'payload>(
    user_data: *mut c_void,
) -> Option<&'payload XmlParserPayload> {
    // SAFETY: as the caller promises.
    (!user_data.is_null()).then(|| unsafe { &*user_data.cast::<XmlParserPayload>() })
}

/// php-src's `xml_startElementHandler()`.
fn handle_start_element(
    native_context: &mut dyn NativeContext,
    xml_payload: &XmlParserPayload,
    name_bytes: &[u8],
    attribute_items: &[(Vec<u8>, Vec<u8>)],
) {
    if has_pending_exception(native_context) {
        return;
    }
    let tag_name = {
        let mut parser_state = xml_payload.parser_state.borrow_mut();
        parser_state.tag_level += 1;
        decode_tag_name(&parser_state, name_bytes)
    };
    let build_attribute_array = |parser_state: &ParserState| {
        let mut attribute_array = PhpArray::create_empty();
        for (attribute_name, attribute_value) in attribute_items {
            attribute_array.set_value(
                ArrayKey::create_from_string(decode_tag_name(parser_state, attribute_name)),
                make_string_value(&decode_utf8_text(
                    attribute_value,
                    parser_state.target_encoding,
                )),
            );
        }
        attribute_array
    };
    if has_parser_handler(xml_payload, HandlerSlot::StartElement) {
        let (stripped_tag, attribute_array) = {
            let parser_state = xml_payload.parser_state.borrow();
            (
                strip_tag_name(&tag_name, parser_state.tag_offset),
                build_attribute_array(&parser_state),
            )
        };
        call_parser_handler(
            native_context,
            xml_payload,
            HandlerSlot::StartElement,
            vec![
                PhpValue::String(stripped_tag),
                PhpValue::Array(attribute_array),
            ],
        );
    }
    if has_pending_exception(native_context) {
        return;
    }
    let mut parser_state = xml_payload.parser_state.borrow_mut();
    if parser_state.data_array.is_none() {
        return;
    }
    if parser_state.tag_level <= MAX_TAG_LEVEL {
        let stripped_tag = strip_tag_name(&tag_name, parser_state.tag_offset);
        add_tag_to_info(&mut parser_state, &stripped_tag);
        let mut tag_array = PhpArray::create_empty();
        tag_array.set_value(make_string_key("tag"), PhpValue::String(stripped_tag));
        tag_array.set_value(make_string_key("type"), PhpValue::from("open"));
        tag_array.set_value(
            make_string_key("level"),
            PhpValue::Int(parser_state.tag_level),
        );
        let level_index = (parser_state.tag_level - 1) as usize;
        if let Some(level_tag_items) = &mut parser_state.level_tag_items
            && level_index < level_tag_items.len()
        {
            level_tag_items[level_index] = Some(tag_name.clone());
        }
        parser_state.was_last_open = true;
        let attribute_array = build_attribute_array(&parser_state);
        if !attribute_array.is_empty() {
            tag_array.set_value(
                make_string_key("attributes"),
                PhpValue::Array(attribute_array),
            );
        }
        let pushed_index = parser_state.data_array.as_ref().and_then(|data_array| {
            update_array_variable(data_array, |data_array| {
                data_array.push_value(PhpValue::Array(tag_array)).ok()
            })
            .flatten()
        });
        if let Some(tag_index) = pushed_index {
            parser_state.current_tag_key = Some(ArrayKey::Int(tag_index));
        }
    } else if parser_state.tag_level == MAX_TAG_LEVEL + 1 {
        drop(parser_state);
        native_context.report_warning("Maximum depth exceeded - Results truncated");
    }
}

/// php-src's `xml_endElementHandler()`.
fn handle_end_element(
    native_context: &mut dyn NativeContext,
    xml_payload: &XmlParserPayload,
    name_bytes: &[u8],
) {
    if has_pending_exception(native_context) {
        return;
    }
    let (tag_name, stripped_tag) = {
        let parser_state = xml_payload.parser_state.borrow();
        let tag_name = decode_tag_name(&parser_state, name_bytes);
        let stripped_tag = strip_tag_name(&tag_name, parser_state.tag_offset);
        (tag_name, stripped_tag)
    };
    drop(tag_name);
    call_parser_handler(
        native_context,
        xml_payload,
        HandlerSlot::EndElement,
        vec![PhpValue::String(stripped_tag.clone())],
    );
    let is_aborted = has_pending_exception(native_context);
    let mut parser_state = xml_payload.parser_state.borrow_mut();
    if parser_state.data_array.is_some() && !is_aborted {
        if parser_state.was_last_open {
            update_current_tag(&parser_state, |tag_array| {
                tag_array.set_value(make_string_key("type"), PhpValue::from("complete"));
            });
        } else {
            add_tag_to_info(&mut parser_state, &stripped_tag);
            let tag_level = parser_state.tag_level;
            if let Some(data_array) = &parser_state.data_array {
                let mut tag_array = PhpArray::create_empty();
                tag_array.set_value(make_string_key("tag"), PhpValue::String(stripped_tag));
                tag_array.set_value(make_string_key("type"), PhpValue::from("close"));
                tag_array.set_value(make_string_key("level"), PhpValue::Int(tag_level));
                update_array_variable(data_array, |data_array| {
                    let _ = data_array.push_value(PhpValue::Array(tag_array));
                });
            }
        }
        parser_state.was_last_open = false;
    }
    let tag_level = parser_state.tag_level;
    if let Some(level_tag_items) = &mut parser_state.level_tag_items
        && (1..=MAX_TAG_LEVEL).contains(&tag_level)
    {
        level_tag_items[(tag_level - 1) as usize] = None;
    }
    parser_state.tag_level -= 1;
}

/// Appends `text_bytes` to a string value in place.
fn append_to_value(text_value: &mut PhpValue, text_bytes: &[u8]) {
    if let PhpValue::String(old_text) = text_value {
        let mut joined_bytes = old_text.get_byte_slice().to_vec();
        joined_bytes.extend_from_slice(text_bytes);
        *text_value = PhpValue::String(PhpString::from(joined_bytes));
    }
}

/// php-src's `xml_characterDataHandler()`.
fn handle_character_data(
    native_context: &mut dyn NativeContext,
    xml_payload: &XmlParserPayload,
    text_bytes: &[u8],
) {
    if has_pending_exception(native_context) {
        return;
    }
    let target_encoding = read_target_encoding(xml_payload);
    if has_parser_handler(xml_payload, HandlerSlot::CharacterData) {
        call_parser_handler(
            native_context,
            xml_payload,
            HandlerSlot::CharacterData,
            vec![make_text_value(Some(text_bytes), target_encoding)],
        );
    }
    if has_pending_exception(native_context) {
        return;
    }
    let mut parser_state = xml_payload.parser_state.borrow_mut();
    if parser_state.data_array.is_none() {
        return;
    }
    let decoded_bytes = decode_utf8_text(text_bytes, parser_state.target_encoding);
    let should_skip_white = parser_state.should_skip_white;
    let has_content = should_skip_white
        && decoded_bytes
            .iter()
            .any(|text_byte| !matches!(text_byte, b' ' | b'\t' | b'\n'));
    if parser_state.was_last_open {
        update_current_tag(&parser_state, |tag_array| {
            let value_key = make_string_key("value");
            match tag_array.get_value_mut(&value_key) {
                Some(value_text @ PhpValue::String(_)) => {
                    append_to_value(value_text, &decoded_bytes)
                }
                _ => {
                    if has_content || !should_skip_white {
                        tag_array.set_value(value_key, make_string_value(&decoded_bytes));
                    }
                }
            }
        });
        return;
    }
    let Some(data_array) = parser_state.data_array.clone() else {
        return;
    };
    // A cdata entry right before gets the text appended.
    let was_appended = update_array_variable(&data_array, |data_array| {
        let Some((last_key, PhpValue::Array(last_tag))) = data_array
            .find_last_entry()
            .map(|(last_key, last_value)| (last_key, last_value.clone()))
        else {
            return false;
        };
        let is_cdata = matches!(
            last_tag.get_value(&make_string_key("type")),
            Some(PhpValue::String(type_text)) if type_text.get_byte_slice() == b"cdata"
        );
        if !is_cdata || !last_tag.contains_key(&make_string_key("value")) {
            return false;
        }
        if let Some(PhpValue::Array(last_tag)) = data_array.get_value_mut(&last_key)
            && let Some(value_text) = last_tag.get_value_mut(&make_string_key("value"))
        {
            append_to_value(value_text, &decoded_bytes);
        }
        true
    });
    match was_appended {
        None | Some(true) => return,
        Some(false) => {}
    }
    let tag_level = parser_state.tag_level;
    if tag_level <= MAX_TAG_LEVEL && tag_level > 0 && (has_content || !should_skip_white) {
        let level_tag = parser_state
            .level_tag_items
            .as_ref()
            .and_then(|level_tag_items| level_tag_items[(tag_level - 1) as usize].clone())
            .unwrap_or_default();
        let stripped_tag = strip_tag_name(&level_tag, parser_state.tag_offset);
        add_tag_to_info(&mut parser_state, &stripped_tag);
        let mut tag_array = PhpArray::create_empty();
        tag_array.set_value(make_string_key("tag"), PhpValue::String(stripped_tag));
        tag_array.set_value(make_string_key("value"), make_string_value(&decoded_bytes));
        tag_array.set_value(make_string_key("type"), PhpValue::from("cdata"));
        tag_array.set_value(make_string_key("level"), PhpValue::Int(tag_level));
        update_array_variable(&data_array, |data_array| {
            let _ = data_array.push_value(PhpValue::Array(tag_array));
        });
    } else if tag_level == MAX_TAG_LEVEL + 1 {
        drop(parser_state);
        native_context.report_warning("Maximum depth exceeded - Results truncated");
    }
}

/// The text arguments of a handler, NULL ones as false.
fn make_text_arguments(
    xml_payload: &XmlParserPayload,
    text_items: &[Option<&[u8]>],
) -> Vec<PhpValue> {
    let target_encoding = read_target_encoding(xml_payload);
    text_items
        .iter()
        .map(|text_bytes| make_text_value(*text_bytes, target_encoding))
        .collect()
}

/// Runs one of the simple handlers (php-src's processing instruction,
/// default, declaration and namespace handlers).
fn handle_text_event(
    xml_payload: &XmlParserPayload,
    handler_slot: HandlerSlot,
    text_items: &[Option<&[u8]>],
) {
    if !has_parser_handler(xml_payload, handler_slot) {
        return;
    }
    let argument_items = make_text_arguments(xml_payload, text_items);
    with_active_context(|native_context| {
        call_parser_handler(native_context, xml_payload, handler_slot, argument_items);
    });
}

// ---- the C callbacks ----

unsafe extern "C" fn receive_start_element(
    user_data: *mut c_void,
    element_name: *const xmlChar,
    attribute_list: *const *const xmlChar,
) {
    // SAFETY: the compat layer passes the parser's user data, a name and
    // a NULL-terminated list of name/value pairs.
    unsafe {
        let Some(xml_payload) = read_user_payload(user_data) else {
            return;
        };
        let mut attribute_items = Vec::new();
        let mut attribute_cursor = attribute_list;
        while !attribute_cursor.is_null() && !(*attribute_cursor).is_null() {
            let attribute_name = libxml2_sys::read_xml_bytes(*attribute_cursor).to_vec();
            let attribute_value = libxml2_sys::read_xml_bytes(*attribute_cursor.add(1)).to_vec();
            attribute_items.push((attribute_name, attribute_value));
            attribute_cursor = attribute_cursor.add(2);
        }
        let name_bytes = libxml2_sys::read_xml_bytes(element_name);
        with_active_context(|native_context| {
            handle_start_element(native_context, xml_payload, name_bytes, &attribute_items);
        });
    }
}

unsafe extern "C" fn receive_end_element(user_data: *mut c_void, element_name: *const xmlChar) {
    // SAFETY: the compat layer passes the parser's user data and a name.
    unsafe {
        let Some(xml_payload) = read_user_payload(user_data) else {
            return;
        };
        let name_bytes = libxml2_sys::read_xml_bytes(element_name);
        with_active_context(|native_context| {
            handle_end_element(native_context, xml_payload, name_bytes);
        });
    }
}

unsafe extern "C" fn receive_character_data(
    user_data: *mut c_void,
    text_pointer: *const xmlChar,
    text_length: c_int,
) {
    // SAFETY: the compat layer passes `text_length` readable bytes.
    unsafe {
        let Some(xml_payload) = read_user_payload(user_data) else {
            return;
        };
        let text_bytes = if text_pointer.is_null() {
            &[][..]
        } else {
            std::slice::from_raw_parts(text_pointer, text_length.max(0) as usize)
        };
        with_active_context(|native_context| {
            handle_character_data(native_context, xml_payload, text_bytes);
        });
    }
}

unsafe extern "C" fn receive_processing_instruction(
    user_data: *mut c_void,
    target_text: *const xmlChar,
    data_text: *const xmlChar,
) {
    // SAFETY: the compat layer passes NUL-terminated strings or NULL.
    unsafe {
        let Some(xml_payload) = read_user_payload(user_data) else {
            return;
        };
        handle_text_event(
            xml_payload,
            HandlerSlot::ProcessingInstruction,
            &[
                read_optional_text(target_text),
                read_optional_text(data_text),
            ],
        );
    }
}

unsafe extern "C" fn receive_default_data(
    user_data: *mut c_void,
    text_pointer: *const xmlChar,
    text_length: c_int,
) {
    // SAFETY: the compat layer passes `text_length` readable bytes; a
    // length of 0 means up to the NUL, as php-src's xml_xmlchar_zval().
    unsafe {
        let Some(xml_payload) = read_user_payload(user_data) else {
            return;
        };
        let text_bytes = if text_pointer.is_null() {
            None
        } else if text_length <= 0 {
            Some(libxml2_sys::read_xml_bytes(text_pointer))
        } else {
            Some(std::slice::from_raw_parts(
                text_pointer,
                text_length as usize,
            ))
        };
        handle_text_event(xml_payload, HandlerSlot::DefaultData, &[text_bytes]);
    }
}

unsafe extern "C" fn receive_unparsed_entity_decl(
    user_data: *mut c_void,
    entity_name: *const xmlChar,
    base_text: *const xmlChar,
    system_id: *const xmlChar,
    public_id: *const xmlChar,
    notation_name: *const xmlChar,
) {
    // SAFETY: the compat layer passes NUL-terminated strings or NULL.
    unsafe {
        let Some(xml_payload) = read_user_payload(user_data) else {
            return;
        };
        handle_text_event(
            xml_payload,
            HandlerSlot::UnparsedEntityDecl,
            &[
                read_optional_text(entity_name),
                read_optional_text(base_text),
                read_optional_text(system_id),
                read_optional_text(public_id),
                read_optional_text(notation_name),
            ],
        );
    }
}

unsafe extern "C" fn receive_notation_decl(
    user_data: *mut c_void,
    notation_name: *const xmlChar,
    base_text: *const xmlChar,
    system_id: *const xmlChar,
    public_id: *const xmlChar,
) {
    // SAFETY: the compat layer passes NUL-terminated strings or NULL.
    unsafe {
        let Some(xml_payload) = read_user_payload(user_data) else {
            return;
        };
        handle_text_event(
            xml_payload,
            HandlerSlot::NotationDecl,
            &[
                read_optional_text(notation_name),
                read_optional_text(base_text),
                read_optional_text(system_id),
                read_optional_text(public_id),
            ],
        );
    }
}

/// php-src's `xml_externalEntityRefHandler()`: 0 stops the parser.
unsafe extern "C" fn receive_external_entity_ref(
    compat_parser: *mut nphp_xml_parser,
    open_entity_names: *const xmlChar,
    base_text: *const xmlChar,
    system_id: *const xmlChar,
    public_id: *const xmlChar,
) -> c_int {
    // SAFETY: the compat layer passes its parser and NUL-terminated
    // strings or NULL.
    unsafe {
        let Some(xml_payload) =
            read_user_payload(libxml2_sys::nphp_xml_get_user_data(compat_parser))
        else {
            return 0;
        };
        if !has_parser_handler(xml_payload, HandlerSlot::ExternalEntityRef) {
            return 0;
        }
        let argument_items = make_text_arguments(
            xml_payload,
            &[
                read_optional_text(open_entity_names),
                read_optional_text(base_text),
                read_optional_text(system_id),
                read_optional_text(public_id),
            ],
        );
        with_active_context(|native_context| {
            match call_parser_handler(
                native_context,
                xml_payload,
                HandlerSlot::ExternalEntityRef,
                argument_items,
            ) {
                Some(returned_value) => native_context.convert_to_int(&returned_value) as c_int,
                None => 0,
            }
        })
        .unwrap_or(0)
    }
}

unsafe extern "C" fn receive_start_namespace_decl(
    user_data: *mut c_void,
    prefix_text: *const xmlChar,
    uri_text: *const xmlChar,
) {
    // SAFETY: the compat layer passes NUL-terminated strings or NULL.
    unsafe {
        let Some(xml_payload) = read_user_payload(user_data) else {
            return;
        };
        handle_text_event(
            xml_payload,
            HandlerSlot::StartNamespaceDecl,
            &[
                read_optional_text(prefix_text),
                read_optional_text(uri_text),
            ],
        );
    }
}

unsafe extern "C" fn receive_end_namespace_decl(
    user_data: *mut c_void,
    prefix_text: *const xmlChar,
) {
    // SAFETY: the compat layer passes a NUL-terminated string or NULL.
    unsafe {
        let Some(xml_payload) = read_user_payload(user_data) else {
            return;
        };
        handle_text_event(
            xml_payload,
            HandlerSlot::EndNamespaceDecl,
            &[read_optional_text(prefix_text)],
        );
    }
}

/// Points the compat layer's callback for `handler_slot` at this
/// module's (php-src's `XML_Set*Handler()` calls).
fn install_compat_callback(compat_parser: *mut nphp_xml_parser, handler_slot: HandlerSlot) {
    // SAFETY: a live parser and callbacks that live as long as the
    // program.
    unsafe {
        match handler_slot {
            HandlerSlot::StartElement | HandlerSlot::EndElement => {
                libxml2_sys::nphp_xml_set_element_handler(
                    compat_parser,
                    Some(receive_start_element),
                    Some(receive_end_element),
                )
            }
            HandlerSlot::CharacterData => libxml2_sys::nphp_xml_set_character_data_handler(
                compat_parser,
                Some(receive_character_data),
            ),
            HandlerSlot::ProcessingInstruction => {
                libxml2_sys::nphp_xml_set_processing_instruction_handler(
                    compat_parser,
                    Some(receive_processing_instruction),
                )
            }
            HandlerSlot::DefaultData => {
                libxml2_sys::nphp_xml_set_default_handler(compat_parser, Some(receive_default_data))
            }
            HandlerSlot::UnparsedEntityDecl => {
                libxml2_sys::nphp_xml_set_unparsed_entity_decl_handler(
                    compat_parser,
                    Some(receive_unparsed_entity_decl),
                )
            }
            HandlerSlot::NotationDecl => libxml2_sys::nphp_xml_set_notation_decl_handler(
                compat_parser,
                Some(receive_notation_decl),
            ),
            HandlerSlot::ExternalEntityRef => {
                libxml2_sys::nphp_xml_set_external_entity_ref_handler(
                    compat_parser,
                    Some(receive_external_entity_ref),
                )
            }
            HandlerSlot::StartNamespaceDecl => {
                libxml2_sys::nphp_xml_set_start_namespace_decl_handler(
                    compat_parser,
                    Some(receive_start_namespace_decl),
                )
            }
            HandlerSlot::EndNamespaceDecl => libxml2_sys::nphp_xml_set_end_namespace_decl_handler(
                compat_parser,
                Some(receive_end_namespace_decl),
            ),
        }
    }
}

// ---- the PHP functions ----

/// php-src's `php_xml_parser_create_impl()`.
fn create_parser(native_context: &mut dyn NativeContext, has_namespaces: bool) -> NativeResult {
    let encoding_argument = native_context.read_argument(0);
    let target_encoding = match &encoding_argument {
        PhpValue::String(encoding_name) => {
            let name_bytes = encoding_name.get_byte_slice();
            if name_bytes.is_empty() {
                "UTF-8"
            } else if let Some(encoding_name) = ENCODING_NAME_ITEMS
                .iter()
                .find(|known_name| known_name.as_bytes().eq_ignore_ascii_case(name_bytes))
            {
                encoding_name
            } else {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    1,
                    "encoding",
                    "is not a supported source encoding",
                ));
            }
        }
        _ => "UTF-8",
    };
    let separator_text = if has_namespaces {
        let separator_bytes = native_context.read_string_argument(1);
        Some(nphp_ext_libxml::make_c_string(
            separator_bytes.get_byte_slice(),
        ))
    } else {
        None
    };
    let parser_object = native_context.create_bare_object(PARSER_CLASS_NAME)?;
    let Some(native_payload) = parser_object
        .get_native_payload()
        .filter(|native_payload| native_payload.as_any().is::<XmlParserPayload>())
    else {
        return Err(NativeError::create_throw(
            "Error",
            "XMLParser object is not initialized",
        ));
    };
    let xml_payload = read_xml_payload(&native_payload);
    // SAFETY: the separator is NUL-terminated (or NULL); the parser keeps
    // a pointer to the payload, which lives as long as the parser.
    let compat_parser = run_libxml_operation(native_context, || unsafe {
        libxml2_sys::nphp_xml_parser_create(
            separator_text
                .as_ref()
                .map_or(std::ptr::null(), |separator_text| {
                    separator_text.as_ptr().cast()
                }),
        )
    });
    if compat_parser.is_null() {
        return Err(NativeError::create_throw(
            "Error",
            "Could not create parser",
        ));
    }
    // SAFETY: a parser just made.
    unsafe {
        libxml2_sys::nphp_xml_set_user_data(
            compat_parser,
            (xml_payload as *const XmlParserPayload).cast_mut().cast(),
        );
    }
    *xml_payload.compat_parser.borrow_mut() = compat_parser;
    xml_payload.parser_state.borrow_mut().target_encoding = target_encoding;
    Ok(PhpValue::Object(parser_object))
}

fn run_parser_create(native_context: &mut dyn NativeContext) -> NativeResult {
    create_parser(native_context, false)
}

fn run_parser_create_ns(native_context: &mut dyn NativeContext) -> NativeResult {
    create_parser(native_context, true)
}

/// php-src's `php_xml_check_string_method_arg()`: `Ok(None)` for an
/// empty name (no handler).
fn check_method_argument(
    native_context: &mut dyn NativeContext,
    argument_number: usize,
    parameter_name: &str,
    bound_object: Option<&ObjectHandle>,
    method_name: &PhpString,
) -> Result<Option<ParserHandler>, NativeError> {
    if method_name.get_byte_slice().is_empty() {
        return Ok(None);
    }
    let Some(bound_object) = bound_object else {
        return Err(native_context.create_argument_error(
            "ValueError",
            argument_number,
            parameter_name,
            "an object must be set via xml_set_object() to be able to lookup method",
        ));
    };
    let method_text = method_name.convert_to_lossy_text();
    if !native_context.has_method(bound_object, &method_text) {
        return Err(native_context.create_argument_error(
            "ValueError",
            argument_number,
            parameter_name,
            &format!(
                "method {}::{}() does not exist",
                bound_object.get_display_class_name(),
                method_text
            ),
        ));
    }
    Ok(Some(ParserHandler::ObjectMethod {
        bound_object: bound_object.clone(),
        method_name: method_name.clone(),
    }))
}

/// How a handler argument was given.
enum HandlerArgument {
    Missing,
    Callable(PhpValue),
    MethodName(PhpString),
}

fn classify_handler_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> HandlerArgument {
    let argument_value = native_context.read_argument(parameter_index);
    match argument_value {
        PhpValue::Null => HandlerArgument::Missing,
        PhpValue::String(method_name) => {
            if native_context.check_callable(&PhpValue::String(method_name.clone())) {
                HandlerArgument::Callable(PhpValue::String(method_name))
            } else {
                HandlerArgument::MethodName(method_name)
            }
        }
        callable_value => HandlerArgument::Callable(callable_value),
    }
}

/// Stores the handlers once the arguments are checked; "Cannot change
/// handlers while parsing" during a parse.
fn store_parser_handlers(
    native_context: &mut dyn NativeContext,
    xml_payload: &XmlParserPayload,
    handler_items: Vec<(HandlerSlot, Option<ParserHandler>)>,
) -> NativeResult {
    let _ = native_context;
    let mut parser_state = xml_payload.parser_state.borrow_mut();
    if parser_state.is_parsing {
        return Err(NativeError::create_throw(
            "Error",
            "Cannot change handlers while parsing",
        ));
    }
    let mut installed_slot = None;
    for (handler_slot, parser_handler) in handler_items {
        parser_state.handler_items[handler_slot as usize] = parser_handler;
        installed_slot = Some(handler_slot);
    }
    drop(parser_state);
    if let Some(handler_slot) = installed_slot {
        install_compat_callback(get_compat_parser(xml_payload), handler_slot);
    }
    Ok(PhpValue::Bool(true))
}

/// The `xml_set_*_handler()` functions with one handler.
fn set_single_handler(
    native_context: &mut dyn NativeContext,
    handler_slot: HandlerSlot,
) -> NativeResult {
    let (_, native_payload) = read_parser_argument(native_context)?;
    let xml_payload = read_xml_payload(&native_payload);
    let parser_handler = match classify_handler_argument(native_context, 1) {
        HandlerArgument::Missing => None,
        HandlerArgument::Callable(callable_value) => Some(ParserHandler::Callable(callable_value)),
        HandlerArgument::MethodName(method_name) => {
            native_context
                .report_deprecation("Passing non-callable strings is deprecated since 8.4");
            let bound_object = xml_payload.parser_state.borrow().bound_object.clone();
            check_method_argument(
                native_context,
                2,
                "handler",
                bound_object.as_ref(),
                &method_name,
            )?
        }
    };
    store_parser_handlers(
        native_context,
        xml_payload,
        vec![(handler_slot, parser_handler)],
    )
}

fn run_set_element_handler(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_parser_argument(native_context)?;
    let xml_payload = read_xml_payload(&native_payload);
    let start_argument = classify_handler_argument(native_context, 1);
    let end_argument = classify_handler_argument(native_context, 2);
    if matches!(start_argument, HandlerArgument::MethodName(_))
        || matches!(end_argument, HandlerArgument::MethodName(_))
    {
        native_context.report_deprecation("Passing non-callable strings is deprecated since 8.4");
    }
    let bound_object = xml_payload.parser_state.borrow().bound_object.clone();
    let mut resolved_items = Vec::new();
    for (handler_argument, argument_number, parameter_name) in [
        (start_argument, 2, "start_handler"),
        (end_argument, 3, "end_handler"),
    ] {
        resolved_items.push(match handler_argument {
            HandlerArgument::Missing => None,
            HandlerArgument::Callable(callable_value) => {
                Some(ParserHandler::Callable(callable_value))
            }
            HandlerArgument::MethodName(method_name) => check_method_argument(
                native_context,
                argument_number,
                parameter_name,
                bound_object.as_ref(),
                &method_name,
            )?,
        });
    }
    let end_handler = resolved_items.pop().flatten();
    let start_handler = resolved_items.pop().flatten();
    store_parser_handlers(
        native_context,
        xml_payload,
        vec![
            (HandlerSlot::StartElement, start_handler),
            (HandlerSlot::EndElement, end_handler),
        ],
    )
}

fn run_set_character_data_handler(native_context: &mut dyn NativeContext) -> NativeResult {
    set_single_handler(native_context, HandlerSlot::CharacterData)
}

fn run_set_processing_instruction_handler(native_context: &mut dyn NativeContext) -> NativeResult {
    set_single_handler(native_context, HandlerSlot::ProcessingInstruction)
}

fn run_set_default_handler(native_context: &mut dyn NativeContext) -> NativeResult {
    set_single_handler(native_context, HandlerSlot::DefaultData)
}

fn run_set_unparsed_entity_decl_handler(native_context: &mut dyn NativeContext) -> NativeResult {
    set_single_handler(native_context, HandlerSlot::UnparsedEntityDecl)
}

fn run_set_notation_decl_handler(native_context: &mut dyn NativeContext) -> NativeResult {
    set_single_handler(native_context, HandlerSlot::NotationDecl)
}

fn run_set_external_entity_ref_handler(native_context: &mut dyn NativeContext) -> NativeResult {
    set_single_handler(native_context, HandlerSlot::ExternalEntityRef)
}

fn run_set_start_namespace_decl_handler(native_context: &mut dyn NativeContext) -> NativeResult {
    set_single_handler(native_context, HandlerSlot::StartNamespaceDecl)
}

fn run_set_end_namespace_decl_handler(native_context: &mut dyn NativeContext) -> NativeResult {
    set_single_handler(native_context, HandlerSlot::EndNamespaceDecl)
}

/// `xml_set_object()`: method-name handlers bound to the old object move
/// to the new one.
fn run_set_object(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_parser_argument(native_context)?;
    let xml_payload = read_xml_payload(&native_payload);
    let PhpValue::Object(new_object) = native_context.read_argument(1) else {
        return Ok(PhpValue::Bool(false));
    };
    let old_object = xml_payload.parser_state.borrow().bound_object.clone();
    if let Some(old_object) = old_object {
        for handler_slot in HandlerSlot::ALL_ITEMS {
            let method_name =
                match &xml_payload.parser_state.borrow().handler_items[handler_slot as usize] {
                    Some(ParserHandler::ObjectMethod {
                        bound_object,
                        method_name,
                    }) if bound_object.is_same_object(&old_object) => method_name.clone(),
                    _ => continue,
                };
            let method_text = method_name.convert_to_lossy_text();
            if !native_context.has_method(&new_object, &method_text) {
                xml_payload.parser_state.borrow_mut().handler_items[handler_slot as usize] = None;
                return Err(native_context.create_argument_error(
                    "ValueError",
                    2,
                    "object",
                    &format!(
                        "cannot safely swap to object of class {} as method \"{}\" does not exist, which was set via {}",
                        new_object.get_display_class_name(),
                        method_text,
                        handler_slot.get_setter_name()
                    ),
                ));
            }
            xml_payload.parser_state.borrow_mut().handler_items[handler_slot as usize] =
                Some(ParserHandler::ObjectMethod {
                    bound_object: new_object.clone(),
                    method_name,
                });
        }
    }
    xml_payload.parser_state.borrow_mut().bound_object = Some(new_object);
    Ok(PhpValue::Bool(true))
}

/// php-src's `xml_parse_helper()`.
fn parse_data(
    native_context: &mut dyn NativeContext,
    parser_object: &ObjectHandle,
    xml_payload: &XmlParserPayload,
    data_bytes: &[u8],
    is_final: bool,
) -> Result<c_int, NativeError> {
    let should_parse_huge = {
        let mut parser_state = xml_payload.parser_state.borrow_mut();
        parser_state.is_parsing = true;
        parser_state.parsing_object = Some(parser_object.clone());
        parser_state.should_parse_huge
    };
    let compat_parser = get_compat_parser(xml_payload);
    // SAFETY: a live parser and `data_bytes.len()` readable bytes; the
    // callbacks find the payload through the parser's user data.
    let parse_result = run_libxml_operation(native_context, || unsafe {
        libxml2_sys::nphp_xml_parse(
            compat_parser,
            data_bytes.as_ptr(),
            data_bytes.len() as c_int,
            c_int::from(is_final),
            c_int::from(should_parse_huge),
        )
    });
    {
        let mut parser_state = xml_payload.parser_state.borrow_mut();
        parser_state.is_parsing = false;
        parser_state.parsing_object = None;
    }
    if let Some(native_error) = take_callback_error(native_context) {
        return Err(native_error);
    }
    Ok(parse_result)
}

fn run_parse(native_context: &mut dyn NativeContext) -> NativeResult {
    let (parser_object, native_payload) = read_parser_argument(native_context)?;
    let xml_payload = read_xml_payload(&native_payload);
    let data_text = native_context.read_string_argument(1);
    let is_final = native_context.is_argument_passed(2) && native_context.read_bool_argument(2);
    if xml_payload.parser_state.borrow().is_parsing {
        return Err(NativeError::create_throw(
            "Error",
            "Parser must not be called recursively",
        ));
    }
    let parse_result = parse_data(
        native_context,
        &parser_object,
        xml_payload,
        data_text.get_byte_slice(),
        is_final,
    )?;
    Ok(PhpValue::Int(i64::from(parse_result)))
}

fn run_parse_into_struct(native_context: &mut dyn NativeContext) -> NativeResult {
    let (parser_object, native_payload) = read_parser_argument(native_context)?;
    let xml_payload = read_xml_payload(&native_payload);
    let data_text = native_context.read_string_argument(1);
    if xml_payload.parser_state.borrow().is_parsing {
        native_context.report_warning("Parser must not be called recursively");
        return Ok(PhpValue::Bool(false));
    }
    let has_info = native_context.is_argument_passed(3);
    if has_info {
        native_context.write_reference_argument(3, PhpValue::Array(PhpArray::create_empty()));
    }
    native_context.write_reference_argument(2, PhpValue::Array(PhpArray::create_empty()));
    let make_variable = |parameter_index: usize| {
        native_context
            .read_reference_argument(parameter_index)
            .unwrap_or_else(|| {
                PhpReference::create_reference(PhpValue::Array(PhpArray::create_empty()))
            })
    };
    let data_variable = make_variable(2);
    let info_variable = has_info.then(|| make_variable(3));
    {
        let mut parser_state = xml_payload.parser_state.borrow_mut();
        if let Some(info_variable) = info_variable {
            parser_state.info_array = Some(info_variable);
        }
        parser_state.data_array = Some(data_variable);
        parser_state.tag_level = 0;
        parser_state.level_tag_items = Some(vec![None; MAX_TAG_LEVEL as usize]);
    }
    let compat_parser = get_compat_parser(xml_payload);
    install_compat_callback(compat_parser, HandlerSlot::StartElement);
    install_compat_callback(compat_parser, HandlerSlot::CharacterData);
    let parse_result = parse_data(
        native_context,
        &parser_object,
        xml_payload,
        data_text.get_byte_slice(),
        true,
    );
    Ok(PhpValue::Int(i64::from(parse_result?)))
}

fn run_get_error_code(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_parser_argument(native_context)?;
    let compat_parser = get_compat_parser(read_xml_payload(&native_payload));
    // SAFETY: a live parser.
    let error_code = unsafe { libxml2_sys::nphp_xml_get_error_code(compat_parser) };
    Ok(PhpValue::Int(i64::from(error_code)))
}

fn run_error_string(native_context: &mut dyn NativeContext) -> NativeResult {
    let error_code = native_context.read_int_argument(0) as c_int;
    // SAFETY: the compat layer returns a static string.
    let error_text =
        unsafe { libxml2_sys::read_xml_bytes(libxml2_sys::nphp_xml_error_string(error_code)) };
    Ok(make_string_value(error_text))
}

fn run_get_current_line_number(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_parser_argument(native_context)?;
    let compat_parser = get_compat_parser(read_xml_payload(&native_payload));
    // SAFETY: a live parser.
    let line_number = unsafe { libxml2_sys::nphp_xml_get_current_line_number(compat_parser) };
    Ok(PhpValue::Int(i64::from(line_number)))
}

fn run_get_current_column_number(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_parser_argument(native_context)?;
    let compat_parser = get_compat_parser(read_xml_payload(&native_payload));
    // SAFETY: a live parser.
    let column_number = unsafe { libxml2_sys::nphp_xml_get_current_column_number(compat_parser) };
    Ok(PhpValue::Int(i64::from(column_number)))
}

fn run_get_current_byte_index(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_parser_argument(native_context)?;
    let compat_parser = get_compat_parser(read_xml_payload(&native_payload));
    // SAFETY: a live parser.
    let byte_index = unsafe { libxml2_sys::nphp_xml_get_current_byte_index(compat_parser) };
    Ok(PhpValue::Int(byte_index as i64))
}

fn run_parser_free(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_parser_argument(native_context)?;
    if read_xml_payload(&native_payload)
        .parser_state
        .borrow()
        .is_parsing
    {
        native_context.report_warning("Parser cannot be freed while it is parsing");
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(true))
}

/// php-src's `zend_zval_type_name()`.
fn describe_type_name(php_value: &PhpValue) -> String {
    let type_name = match php_value {
        PhpValue::Null | PhpValue::Uninitialized => "null",
        PhpValue::Bool(_) => "bool",
        PhpValue::Int(_) => "int",
        PhpValue::Float(_) => "float",
        PhpValue::String(_) => "string",
        PhpValue::Array(_) => "array",
        PhpValue::Object(object_handle) => {
            return object_handle.get_display_class_name();
        }
        PhpValue::Resource(_) => "resource",
        PhpValue::Reference(_) => "reference",
    };
    type_name.to_string()
}

fn run_parser_set_option(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_parser_argument(native_context)?;
    let xml_payload = read_xml_payload(&native_payload);
    let option_number = native_context.read_int_argument(1);
    let option_value = native_context.read_argument(2);
    if !matches!(
        option_value,
        PhpValue::Bool(_) | PhpValue::Int(_) | PhpValue::String(_)
    ) {
        native_context.report_warning(&format!(
            "Argument #3 ($value) must be of type string|int|bool, {} given",
            describe_type_name(&option_value)
        ));
    }
    match option_number {
        OPTION_CASE_FOLDING => {
            let is_case_folding = native_context.convert_to_bool(&option_value);
            xml_payload.parser_state.borrow_mut().is_case_folding = is_case_folding;
        }
        OPTION_SKIP_WHITE => {
            let should_skip_white = native_context.convert_to_bool(&option_value);
            xml_payload.parser_state.borrow_mut().should_skip_white = should_skip_white;
        }
        OPTION_PARSE_HUGE => {
            if xml_payload.parser_state.borrow().is_parsing {
                return Err(NativeError::create_throw(
                    "Error",
                    "Cannot change option XML_OPTION_PARSE_HUGE while parsing",
                ));
            }
            let should_parse_huge = native_context.convert_to_bool(&option_value);
            xml_payload.parser_state.borrow_mut().should_parse_huge = should_parse_huge;
        }
        OPTION_SKIP_TAGSTART => {
            let tag_offset = native_context.convert_to_int(&option_value);
            if !(0..=i64::from(i32::MAX)).contains(&tag_offset) {
                native_context.report_warning(&format!(
                    "Argument #3 ($value) must be between 0 and {} for option XML_OPTION_SKIP_TAGSTART",
                    i32::MAX
                ));
                return Ok(PhpValue::Bool(false));
            }
            xml_payload.parser_state.borrow_mut().tag_offset = tag_offset;
        }
        OPTION_TARGET_ENCODING => {
            let encoding_name = native_context.convert_to_string(&option_value)?;
            let Some(target_encoding) = ENCODING_NAME_ITEMS.iter().find(|known_name| {
                known_name
                    .as_bytes()
                    .eq_ignore_ascii_case(encoding_name.get_byte_slice())
            }) else {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    3,
                    "value",
                    "is not a supported target encoding",
                ));
            };
            xml_payload.parser_state.borrow_mut().target_encoding = target_encoding;
        }
        _ => {
            return Err(native_context.create_argument_error(
                "ValueError",
                2,
                "option",
                "must be a XML_OPTION_* constant",
            ));
        }
    }
    Ok(PhpValue::Bool(true))
}

fn run_parser_get_option(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_parser_argument(native_context)?;
    let parser_state = read_xml_payload(&native_payload).parser_state.borrow();
    Ok(match native_context.read_int_argument(1) {
        OPTION_CASE_FOLDING => PhpValue::Bool(parser_state.is_case_folding),
        OPTION_SKIP_TAGSTART => PhpValue::Int(parser_state.tag_offset),
        OPTION_SKIP_WHITE => PhpValue::Bool(parser_state.should_skip_white),
        OPTION_PARSE_HUGE => PhpValue::Bool(parser_state.should_parse_huge),
        OPTION_TARGET_ENCODING => PhpValue::from(parser_state.target_encoding),
        _ => {
            return Err(native_context.create_argument_error(
                "ValueError",
                2,
                "option",
                "must be a XML_OPTION_* constant",
            ));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf8_to_latin1_and_ascii() {
        assert_eq!(decode_utf8_text("aé€".as_bytes(), "ISO-8859-1"), b"a\xE9?");
        assert_eq!(decode_utf8_text("aé".as_bytes(), "US-ASCII"), b"a?");
        assert_eq!(decode_utf8_text(b"a\xFFb", "UTF-8"), b"a\xFFb");
    }
}
