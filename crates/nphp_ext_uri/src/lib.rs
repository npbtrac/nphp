//! PHP's `uri` extension (new in PHP 8.5): `Uri\Rfc3986\Uri`, which
//! follows RFC 3986 on uriparser, and `Uri\WhatWg\Url`, which follows the
//! WHATWG URL standard on lexbor. Both libraries are PHP's own bundled
//! copies (`nphp_uriparser_sys`, `nphp_lexbor_sys`), so URIs parse,
//! normalize, serialize and fail exactly as in PHP.
//!
//! The handlers follow php-src's `ext/uri/php_uri.c`,
//! `uri_parser_rfc3986.c` and `uri_parser_whatwg.c`: the same messages,
//! the same exception classes and the same order of checks.

use std::cell::RefCell;
use std::ffi::{c_int, c_uint, c_void};
use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, ExtensionModule, NativeClass, NativeContext, NativeContextShortcut, NativeError,
    NativeHandler, NativeResult, ObjectHandle, ObjectPayload, PhpArray, PhpString, PhpValue,
    make_string_value,
};
use nphp_lexbor_sys::{UrlPartKind, lxb_url_t};
use nphp_uriparser_sys::{UriPartKind, nphp_rfc3986_uri};

/// The `uri` extension.
pub static URI_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "uri",
    extension_version: "8.5.13",
    stub_source: include_str!("uri.stub.php"),
    function_items: &[],
    method_items: URI_METHOD_ITEMS,
    class_items: URI_CLASS_ITEMS,
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

const RFC3986_CLASS: &str = "Uri\\Rfc3986\\Uri";
const WHATWG_CLASS: &str = "Uri\\WhatWg\\Url";
const URI_ERROR_CLASS: &str = "Uri\\UriError";
const INVALID_URI_CLASS: &str = "Uri\\InvalidUriException";
const INVALID_URL_CLASS: &str = "Uri\\WhatWg\\InvalidUrlException";
const VALIDATION_ERROR_CLASS: &str = "Uri\\WhatWg\\UrlValidationError";
const VALIDATION_TYPE_CLASS: &str = "Uri\\WhatWg\\UrlValidationErrorType";

const URI_CLASS_ITEMS: &[NativeClass] = &[
    NativeClass {
        class_name: RFC3986_CLASS,
        create_payload: Some(create_rfc3986_payload),
    },
    NativeClass {
        class_name: WHATWG_CLASS,
        create_payload: Some(create_whatwg_payload),
    },
];

const URI_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    (RFC3986_CLASS, "parse", run_uri_parse),
    (RFC3986_CLASS, "__construct", run_uri_construct),
    (RFC3986_CLASS, "getScheme", run_get_scheme),
    (RFC3986_CLASS, "getRawScheme", run_get_raw_scheme),
    (RFC3986_CLASS, "withScheme", run_with_scheme),
    (RFC3986_CLASS, "getUserInfo", run_get_user_info),
    (RFC3986_CLASS, "getRawUserInfo", run_get_raw_user_info),
    (RFC3986_CLASS, "withUserInfo", run_with_user_info),
    (RFC3986_CLASS, "getUsername", run_get_username),
    (RFC3986_CLASS, "getRawUsername", run_get_raw_username),
    (RFC3986_CLASS, "getPassword", run_get_password),
    (RFC3986_CLASS, "getRawPassword", run_get_raw_password),
    (RFC3986_CLASS, "getHost", run_get_host),
    (RFC3986_CLASS, "getRawHost", run_get_raw_host),
    (RFC3986_CLASS, "withHost", run_with_host),
    (RFC3986_CLASS, "getPort", run_get_port),
    (RFC3986_CLASS, "withPort", run_with_port),
    (RFC3986_CLASS, "getPath", run_get_path),
    (RFC3986_CLASS, "getRawPath", run_get_raw_path),
    (RFC3986_CLASS, "withPath", run_with_path),
    (RFC3986_CLASS, "getQuery", run_get_query),
    (RFC3986_CLASS, "getRawQuery", run_get_raw_query),
    (RFC3986_CLASS, "withQuery", run_with_query),
    (RFC3986_CLASS, "getFragment", run_get_fragment),
    (RFC3986_CLASS, "getRawFragment", run_get_raw_fragment),
    (RFC3986_CLASS, "withFragment", run_with_fragment),
    (RFC3986_CLASS, "equals", run_uri_equals),
    (RFC3986_CLASS, "toString", run_to_normalized_string),
    (RFC3986_CLASS, "toRawString", run_to_raw_string),
    (RFC3986_CLASS, "resolve", run_uri_resolve),
    (RFC3986_CLASS, "__serialize", run_uri_serialize),
    (RFC3986_CLASS, "__unserialize", run_uri_unserialize),
    (RFC3986_CLASS, "__debugInfo", run_uri_debug_info),
    (WHATWG_CLASS, "parse", run_uri_parse),
    (WHATWG_CLASS, "__construct", run_uri_construct),
    (WHATWG_CLASS, "getScheme", run_get_scheme),
    (WHATWG_CLASS, "withScheme", run_with_scheme),
    (WHATWG_CLASS, "getUsername", run_get_username),
    (WHATWG_CLASS, "withUsername", run_with_username),
    (WHATWG_CLASS, "getPassword", run_get_password),
    (WHATWG_CLASS, "withPassword", run_with_password),
    (WHATWG_CLASS, "getAsciiHost", run_get_host),
    (WHATWG_CLASS, "getUnicodeHost", run_get_unicode_host),
    (WHATWG_CLASS, "withHost", run_with_host),
    (WHATWG_CLASS, "getPort", run_get_port),
    (WHATWG_CLASS, "withPort", run_with_port),
    (WHATWG_CLASS, "getPath", run_get_path),
    (WHATWG_CLASS, "withPath", run_with_path),
    (WHATWG_CLASS, "getQuery", run_get_query),
    (WHATWG_CLASS, "withQuery", run_with_query),
    (WHATWG_CLASS, "getFragment", run_get_fragment),
    (WHATWG_CLASS, "withFragment", run_with_fragment),
    (WHATWG_CLASS, "equals", run_uri_equals),
    (WHATWG_CLASS, "toAsciiString", run_to_raw_string),
    (WHATWG_CLASS, "toUnicodeString", run_to_unicode_string),
    (WHATWG_CLASS, "resolve", run_uri_resolve),
    (WHATWG_CLASS, "__serialize", run_uri_serialize),
    (WHATWG_CLASS, "__unserialize", run_uri_unserialize),
    (WHATWG_CLASS, "__debugInfo", run_uri_debug_info),
    (INVALID_URL_CLASS, "__construct", run_invalid_url_construct),
    (
        VALIDATION_ERROR_CLASS,
        "__construct",
        run_validation_error_construct,
    ),
];

/// `Uri\WhatWg\UrlValidationErrorType`'s cases in lexbor's order of
/// `lxb_url_error_type_t`, and whether each makes parsing fail (php-src's
/// `fill_errors()`).
const VALIDATION_TYPE_ITEMS: &[(&str, bool)] = &[
    ("DomainToAscii", true),
    ("DomainToUnicode", false),
    ("DomainInvalidCodePoint", true),
    ("HostInvalidCodePoint", true),
    ("Ipv4EmptyPart", false),
    ("Ipv4TooManyParts", true),
    ("Ipv4NonNumericPart", true),
    ("Ipv4NonDecimalPart", false),
    ("Ipv4OutOfRangePart", true),
    ("Ipv6Unclosed", true),
    ("Ipv6InvalidCompression", true),
    ("Ipv6TooManyPieces", true),
    ("Ipv6MultipleCompression", true),
    ("Ipv6InvalidCodePoint", true),
    ("Ipv6TooFewPieces", true),
    ("Ipv4InIpv6TooManyPieces", true),
    ("Ipv4InIpv6InvalidCodePoint", true),
    ("Ipv4InIpv6OutOfRangePart", true),
    ("Ipv4InIpv6TooFewParts", true),
    ("InvalidUrlUnit", false),
    ("SpecialSchemeMissingFollowingSolidus", false),
    ("MissingSchemeNonRelativeUrl", true),
    ("InvalidReverseSoldius", false),
    ("InvalidCredentials", false),
    ("HostMissing", true),
    ("PortOutOfRange", true),
    ("PortInvalid", true),
    ("FileInvalidWindowsDriveLetter", false),
    ("FileInvalidWindowsDriveLetterHost", false),
];

/// php-src's `MAX_LENGTH_OF_LONG` on 64-bit systems.
const LONG_DIGIT_LIMIT: usize = 20;

/// Which parser a URI object belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParserKind {
    Rfc3986,
    WhatWg,
}

/// A parsed URI, owned by its object.
enum ParsedUri {
    Rfc3986(*mut nphp_rfc3986_uri),
    WhatWg(*mut lxb_url_t),
}

impl ParsedUri {
    /// A copy that can be changed on its own; `None` when it can't be
    /// made.
    fn clone_parsed(&self) -> Option<ParsedUri> {
        match self {
            // SAFETY: the pointer is a live URI this object owns.
            ParsedUri::Rfc3986(uri_pointer) => {
                let new_pointer =
                    unsafe { nphp_uriparser_sys::nphp_clone_rfc3986_uri(*uri_pointer) };
                (!new_pointer.is_null()).then_some(ParsedUri::Rfc3986(new_pointer))
            }
            // SAFETY: the pointer is a live URL this object owns, made on
            // this thread (objects never leave their thread).
            ParsedUri::WhatWg(url_pointer) => {
                let new_pointer = unsafe { nphp_lexbor_sys::nphp_clone_whatwg_url(*url_pointer) };
                (!new_pointer.is_null()).then_some(ParsedUri::WhatWg(new_pointer))
            }
        }
    }
}

impl Drop for ParsedUri {
    fn drop(&mut self) {
        match self {
            // SAFETY: the URI is owned here and freed once.
            ParsedUri::Rfc3986(uri_pointer) => unsafe {
                nphp_uriparser_sys::nphp_destroy_rfc3986_uri(*uri_pointer);
            },
            // SAFETY: the URL is owned here and freed once.
            ParsedUri::WhatWg(url_pointer) => unsafe {
                nphp_lexbor_sys::nphp_destroy_whatwg_url(*url_pointer);
            },
        }
    }
}

/// The Rust data of a `Uri\Rfc3986\Uri` or `Uri\WhatWg\Url` object
/// (php-src's `php_uri_object`): no URI until the constructor ran.
struct UriPayload {
    parser_kind: ParserKind,
    parsed_state: RefCell<Option<ParsedUri>>,
}

impl ObjectPayload for UriPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn clone_payload(&self) -> Option<Rc<dyn ObjectPayload>> {
        let cloned_state = self
            .parsed_state
            .borrow()
            .as_ref()
            .and_then(ParsedUri::clone_parsed);
        Some(Rc::new(UriPayload {
            parser_kind: self.parser_kind,
            parsed_state: RefCell::new(cloned_state),
        }))
    }
}

fn create_rfc3986_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(UriPayload {
        parser_kind: ParserKind::Rfc3986,
        parsed_state: RefCell::new(None),
    })
}

fn create_whatwg_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(UriPayload {
        parser_kind: ParserKind::WhatWg,
        parsed_state: RefCell::new(None),
    })
}

/// The URI data of an object, if it is a URI object.
fn read_object_payload(object_handle: &ObjectHandle) -> Option<Rc<dyn ObjectPayload>> {
    object_handle
        .get_native_payload()
        .filter(|native_payload| native_payload.as_any().is::<UriPayload>())
}

fn downcast_payload(native_payload: &Rc<dyn ObjectPayload>) -> &UriPayload {
    native_payload
        .as_any()
        .downcast_ref::<UriPayload>()
        .expect("read_object_payload keeps only URI payloads")
}

/// `$this` and its URI data.
fn read_this_uri(
    native_context: &mut dyn NativeContext,
) -> Result<(ObjectHandle, Rc<dyn ObjectPayload>), NativeError> {
    let this_object = native_context.get_this_object().ok_or_else(|| {
        NativeError::create_throw("Error", "Using $this when not in object context")
    })?;
    let native_payload = read_object_payload(&this_object).ok_or_else(|| {
        NativeError::create_throw(
            "Error",
            format!(
                "{} object is not initialized",
                this_object.get_display_class_name()
            ),
        )
    })?;
    Ok((this_object, native_payload))
}

/// Runs `read_parsed` on `$this`'s URI. php-src asserts the URI exists;
/// an object whose constructor never ran gets an `Error` here instead.
fn with_this_parsed<ResultType>(
    native_context: &mut dyn NativeContext,
    read_parsed: impl FnOnce(&ParsedUri) -> ResultType,
) -> Result<ResultType, NativeError> {
    let (this_object, native_payload) = read_this_uri(native_context)?;
    let uri_payload = downcast_payload(&native_payload);
    let parsed_state = uri_payload.parsed_state.borrow();
    match parsed_state.as_ref() {
        Some(parsed_uri) => Ok(read_parsed(parsed_uri)),
        None => Err(NativeError::create_throw(
            "Error",
            format!(
                "{} object is not initialized",
                this_object.get_display_class_name()
            ),
        )),
    }
}

unsafe extern "C" fn append_output_byte(
    append_context: *mut c_void,
    byte_data: *const u8,
    byte_length: usize,
) {
    // SAFETY: the context is the `Vec<u8>` the caller passed, and the
    // library hands over `byte_length` readable bytes.
    unsafe {
        let output_buffer = &mut *append_context.cast::<Vec<u8>>();
        output_buffer.extend_from_slice(std::slice::from_raw_parts(byte_data, byte_length));
    }
}

/// The bytes of `input_text` followed by a NUL byte, as a zend_string
/// keeps them (lexbor reads error contexts up to the NUL).
fn make_terminated_buffer(input_bytes: &[u8]) -> Vec<u8> {
    let mut terminated_buffer = Vec::with_capacity(input_bytes.len() + 1);
    terminated_buffer.extend_from_slice(input_bytes);
    terminated_buffer.push(0);
    terminated_buffer
}

/// The components, named as messages show them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ComponentKind {
    Scheme,
    Username,
    Password,
    Host,
    Port,
    Path,
    Query,
    Fragment,
}

impl ComponentKind {
    const ALL_ITEMS: [ComponentKind; 8] = [
        ComponentKind::Scheme,
        ComponentKind::Username,
        ComponentKind::Password,
        ComponentKind::Host,
        ComponentKind::Port,
        ComponentKind::Path,
        ComponentKind::Query,
        ComponentKind::Fragment,
    ];

    fn get_property_name(self) -> &'static str {
        match self {
            ComponentKind::Scheme => "scheme",
            ComponentKind::Username => "username",
            ComponentKind::Password => "password",
            ComponentKind::Host => "host",
            ComponentKind::Port => "port",
            ComponentKind::Path => "path",
            ComponentKind::Query => "query",
            ComponentKind::Fragment => "fragment",
        }
    }

    fn get_uri_part(self) -> UriPartKind {
        match self {
            ComponentKind::Scheme => UriPartKind::Scheme,
            ComponentKind::Username => UriPartKind::Username,
            ComponentKind::Password => UriPartKind::Password,
            ComponentKind::Host => UriPartKind::Host,
            ComponentKind::Port => UriPartKind::Port,
            ComponentKind::Path => UriPartKind::Path,
            ComponentKind::Query => UriPartKind::Query,
            ComponentKind::Fragment => UriPartKind::Fragment,
        }
    }

    fn get_url_part(self) -> UrlPartKind {
        match self {
            ComponentKind::Scheme => UrlPartKind::Scheme,
            ComponentKind::Username => UrlPartKind::Username,
            ComponentKind::Password => UrlPartKind::Password,
            ComponentKind::Host => UrlPartKind::Host,
            ComponentKind::Port => UrlPartKind::Port,
            ComponentKind::Path => UrlPartKind::Path,
            ComponentKind::Query => UrlPartKind::Query,
            ComponentKind::Fragment => UrlPartKind::Fragment,
        }
    }
}

/// php-src's `php_uri_component_read_mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReadMode {
    Raw,
    NormalizedAscii,
    NormalizedUnicode,
}

/// Reads an RFC 3986 component: `Ok(None)` for null, `Err(())` when the
/// normalized form can't be made.
fn read_rfc3986_text(
    uri_pointer: *mut nphp_rfc3986_uri,
    part_kind: UriPartKind,
    read_mode: ReadMode,
) -> Result<Option<Vec<u8>>, ()> {
    let mut output_buffer: Vec<u8> = Vec::new();
    // SAFETY: the URI is live, and the callback appends to the buffer.
    let read_result = unsafe {
        nphp_uriparser_sys::nphp_read_uri_part(
            uri_pointer,
            part_kind as c_int,
            c_int::from(read_mode != ReadMode::Raw),
            append_output_byte,
            (&raw mut output_buffer).cast::<c_void>(),
        )
    };
    match read_result {
        1 => Ok(Some(output_buffer)),
        0 => Ok(None),
        _ => Err(()),
    }
}

/// php-src's `port_str_to_zend_long_checked()`: -1 when the port doesn't
/// fit an int.
fn convert_port_text(port_text: &[u8]) -> i64 {
    let mut digit_slice = port_text;
    while digit_slice.len() > 1 && digit_slice[0] == b'0' {
        digit_slice = &digit_slice[1..];
    }
    if digit_slice.len() > LONG_DIGIT_LIMIT {
        return -1;
    }
    let mut port_number: u64 = 0;
    for digit_byte in digit_slice {
        if !digit_byte.is_ascii_digit() {
            break;
        }
        match port_number
            .checked_mul(10)
            .and_then(|shifted_number| shifted_number.checked_add(u64::from(digit_byte - b'0')))
        {
            Some(next_number) => port_number = next_number,
            None => return -1,
        }
    }
    i64::try_from(port_number).unwrap_or(-1)
}

/// Reads a component as the getters do: `Ok(value)`, or `Err(())` when it
/// can't be retrieved.
fn read_component(
    parsed_uri: &ParsedUri,
    component_kind: ComponentKind,
    read_mode: ReadMode,
) -> Result<PhpValue, ()> {
    match parsed_uri {
        ParsedUri::Rfc3986(uri_pointer) => {
            let component_text =
                read_rfc3986_text(*uri_pointer, component_kind.get_uri_part(), read_mode)?;
            Ok(match (component_kind, component_text) {
                (_, None) => PhpValue::Null,
                (ComponentKind::Port, Some(port_text)) => {
                    PhpValue::Int(convert_port_text(&port_text))
                }
                (_, Some(component_text)) => make_string_value(&component_text),
            })
        }
        ParsedUri::WhatWg(url_pointer) => {
            if component_kind == ComponentKind::Port {
                let mut port_number: i64 = 0;
                // SAFETY: the URL is live.
                let has_port =
                    unsafe { nphp_lexbor_sys::nphp_read_url_port(*url_pointer, &mut port_number) };
                return Ok(if has_port == 1 {
                    PhpValue::Int(port_number)
                } else {
                    PhpValue::Null
                });
            }
            let mut output_buffer: Vec<u8> = Vec::new();
            // SAFETY: the URL is live, and the callback appends to the
            // buffer.
            let read_result = unsafe {
                nphp_lexbor_sys::nphp_read_url_part(
                    *url_pointer,
                    component_kind.get_url_part() as c_int,
                    c_int::from(read_mode == ReadMode::NormalizedUnicode),
                    append_output_byte,
                    (&raw mut output_buffer).cast::<c_void>(),
                )
            };
            Ok(if read_result == 1 {
                make_string_value(&output_buffer)
            } else {
                PhpValue::Null
            })
        }
    }
}

/// php-src's `php_uri_property_read_helper()`.
fn read_this_component(
    native_context: &mut dyn NativeContext,
    component_kind: ComponentKind,
    read_mode: ReadMode,
) -> NativeResult {
    with_this_parsed(native_context, |parsed_uri| {
        read_component(parsed_uri, component_kind, read_mode)
    })?
    .map_err(|()| {
        NativeError::create_throw(
            URI_ERROR_CLASS,
            format!(
                "The {} component cannot be retrieved",
                component_kind.get_property_name()
            ),
        )
    })
}

fn run_get_scheme(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_component(
        native_context,
        ComponentKind::Scheme,
        ReadMode::NormalizedAscii,
    )
}

fn run_get_raw_scheme(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_component(native_context, ComponentKind::Scheme, ReadMode::Raw)
}

fn run_get_username(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_component(
        native_context,
        ComponentKind::Username,
        ReadMode::NormalizedAscii,
    )
}

fn run_get_raw_username(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_component(native_context, ComponentKind::Username, ReadMode::Raw)
}

fn run_get_password(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_component(
        native_context,
        ComponentKind::Password,
        ReadMode::NormalizedAscii,
    )
}

fn run_get_raw_password(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_component(native_context, ComponentKind::Password, ReadMode::Raw)
}

fn run_get_host(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_component(
        native_context,
        ComponentKind::Host,
        ReadMode::NormalizedAscii,
    )
}

fn run_get_raw_host(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_component(native_context, ComponentKind::Host, ReadMode::Raw)
}

fn run_get_unicode_host(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_component(
        native_context,
        ComponentKind::Host,
        ReadMode::NormalizedUnicode,
    )
}

/// `getPort()` reads the raw port in both classes.
fn run_get_port(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_component(native_context, ComponentKind::Port, ReadMode::Raw)
}

fn run_get_path(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_component(
        native_context,
        ComponentKind::Path,
        ReadMode::NormalizedAscii,
    )
}

fn run_get_raw_path(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_component(native_context, ComponentKind::Path, ReadMode::Raw)
}

fn run_get_query(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_component(
        native_context,
        ComponentKind::Query,
        ReadMode::NormalizedAscii,
    )
}

fn run_get_raw_query(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_component(native_context, ComponentKind::Query, ReadMode::Raw)
}

/// `Url::getFragment()` reads in Unicode mode, which only matters for the
/// host; `Uri::getFragment()` reads the normalized fragment.
fn run_get_fragment(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_component(
        native_context,
        ComponentKind::Fragment,
        ReadMode::NormalizedAscii,
    )
}

fn run_get_raw_fragment(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_component(native_context, ComponentKind::Fragment, ReadMode::Raw)
}

fn read_user_info(native_context: &mut dyn NativeContext, read_mode: ReadMode) -> NativeResult {
    let read_result = with_this_parsed(native_context, |parsed_uri| match parsed_uri {
        ParsedUri::Rfc3986(uri_pointer) => {
            read_rfc3986_text(*uri_pointer, UriPartKind::UserInfo, read_mode)
        }
        ParsedUri::WhatWg(_) => Err(()),
    })?;
    match read_result {
        Ok(Some(info_text)) => Ok(make_string_value(&info_text)),
        Ok(None) => Ok(PhpValue::Null),
        Err(()) => Err(NativeError::create_throw(
            "Error",
            "The userinfo component cannot be retrieved",
        )),
    }
}

fn run_get_user_info(native_context: &mut dyn NativeContext) -> NativeResult {
    read_user_info(native_context, ReadMode::NormalizedAscii)
}

fn run_get_raw_user_info(native_context: &mut dyn NativeContext) -> NativeResult {
    read_user_info(native_context, ReadMode::Raw)
}

/// The value a setter writes: text (None for null) or a port.
enum WrittenValue {
    Text(Option<PhpString>),
    Port(Option<i64>),
}

/// A `ValidationError` list of the last lexbor parse or change, and the
/// failure that explains it (php-src's `fill_errors()`).
fn collect_validation_errors(
    native_context: &mut dyn NativeContext,
) -> Result<(PhpArray, Option<&'static str>), NativeError> {
    let mut error_list = PhpArray::create_empty();
    let mut failure_reason = None;
    loop {
        let mut error_type: c_uint = 0;
        let mut context_data: *const u8 = std::ptr::null();
        let mut context_length: usize = 0;
        // SAFETY: the out-pointers are valid; the context stays readable
        // until the next parse or change, and is copied right away.
        let has_error = unsafe {
            nphp_lexbor_sys::nphp_pop_url_error(
                &mut error_type,
                &mut context_data,
                &mut context_length,
            )
        };
        if has_error != 1 {
            break;
        }
        let context_bytes = if context_data.is_null() {
            Vec::new()
        } else {
            // SAFETY: lexbor's log points at `context_length` bytes.
            unsafe { std::slice::from_raw_parts(context_data, context_length) }.to_vec()
        };
        let Some(&(case_name, is_failure)) = VALIDATION_TYPE_ITEMS.get(error_type as usize) else {
            continue;
        };
        let type_case = native_context.read_class_constant(VALIDATION_TYPE_CLASS, case_name)?;
        let error_object = native_context.create_bare_object(VALIDATION_ERROR_CLASS)?;
        error_object.write_property(
            PhpString::from("context"),
            make_string_value(&context_bytes),
        );
        error_object.write_property(PhpString::from("type"), type_case);
        error_object.write_property(PhpString::from("failure"), PhpValue::Bool(is_failure));
        if is_failure {
            failure_reason = Some(case_name);
        }
        let _ = error_list.push_value(PhpValue::Object(error_object));
    }
    Ok((error_list, failure_reason))
}

/// An `InvalidUrlException` "The specified X is malformed (Reason)" with
/// its `$errors`.
fn create_invalid_url_error(
    native_context: &mut dyn NativeContext,
    subject_text: &str,
    error_list: PhpArray,
    failure_reason: Option<&str>,
) -> NativeError {
    let error_message = match failure_reason {
        Some(reason_text) => format!("The specified {subject_text} is malformed ({reason_text})"),
        None => format!("The specified {subject_text} is malformed"),
    };
    match native_context.create_object(
        INVALID_URL_CLASS,
        vec![
            PhpValue::from(error_message.as_str()),
            PhpValue::Array(error_list),
        ],
    ) {
        Ok(exception_object) => NativeError::ThrowObject(exception_object),
        Err(native_error) => native_error,
    }
}

/// Changes a component of `parsed_uri` (a fresh copy), throwing PHP's
/// error when the new value is rejected.
fn write_component(
    native_context: &mut dyn NativeContext,
    parsed_uri: &ParsedUri,
    component_kind: Option<ComponentKind>,
    written_value: &WrittenValue,
) -> Result<(), NativeError> {
    match parsed_uri {
        ParsedUri::Rfc3986(uri_pointer) => {
            let input_bytes: Option<Vec<u8>> = match written_value {
                WrittenValue::Text(text_value) => text_value
                    .as_ref()
                    .map(|text_value| text_value.get_byte_slice().to_vec()),
                WrittenValue::Port(port_value) => {
                    port_value.map(|port_number| port_number.to_string().into_bytes())
                }
            };
            let input_bytes = match (component_kind, input_bytes) {
                // An empty path is written as no path.
                (Some(ComponentKind::Path), Some(path_bytes)) if path_bytes.is_empty() => None,
                (_, input_bytes) => input_bytes,
            };
            let part_kind =
                component_kind.map_or(UriPartKind::UserInfo, ComponentKind::get_uri_part);
            let (input_pointer, input_length) = match &input_bytes {
                Some(input_bytes) => (input_bytes.as_ptr().cast(), input_bytes.len()),
                None => (std::ptr::null(), 0),
            };
            // SAFETY: the URI is live, and the input outlives the call.
            let write_result = unsafe {
                nphp_uriparser_sys::nphp_write_uri_part(
                    *uri_pointer,
                    part_kind as c_int,
                    input_pointer,
                    input_length,
                )
            };
            describe_rfc3986_write_error(component_kind, write_result).map_or(
                Ok(()),
                |(class_name, error_message)| {
                    Err(NativeError::create_throw(class_name, error_message))
                },
            )
        }
        ParsedUri::WhatWg(url_pointer) => {
            let component_kind = component_kind.unwrap_or(ComponentKind::Username);
            let input_bytes = match written_value {
                WrittenValue::Text(text_value) => text_value
                    .as_ref()
                    .map(|text_value| text_value.get_byte_slice().to_vec())
                    .unwrap_or_default(),
                WrittenValue::Port(port_value) => port_value
                    .map(|port_number| port_number.to_string().into_bytes())
                    .unwrap_or_default(),
            };
            let terminated_buffer = make_terminated_buffer(&input_bytes);
            // SAFETY: the URL is live, and the NUL-terminated input
            // outlives the call and the error contexts read below.
            let write_result = unsafe {
                nphp_lexbor_sys::nphp_write_url_part(
                    *url_pointer,
                    component_kind.get_url_part() as c_int,
                    terminated_buffer.as_ptr(),
                    input_bytes.len(),
                )
            };
            if write_result == 1 {
                return Ok(());
            }
            let (error_list, failure_reason) = collect_validation_errors(native_context)?;
            drop(terminated_buffer);
            let subject_text = match component_kind {
                ComponentKind::Query => "query string",
                other_kind => other_kind.get_property_name(),
            };
            Err(create_invalid_url_error(
                native_context,
                subject_text,
                error_list,
                failure_reason,
            ))
        }
    }
}

/// The exception for a uriparser setter's result code (`None` on
/// success); a `None` component is the userinfo.
fn describe_rfc3986_write_error(
    component_kind: Option<ComponentKind>,
    write_result: c_int,
) -> Option<(&'static str, String)> {
    use nphp_uriparser_sys::{
        URI_ERROR_SETHOST_PORT_SET, URI_ERROR_SETHOST_USERINFO_SET, URI_ERROR_SETPORT_HOST_NOT_SET,
        URI_ERROR_SETUSERINFO_HOST_NOT_SET, URI_ERROR_SYNTAX, URI_SUCCESS,
    };
    let subject_text = component_kind.map_or("userinfo", ComponentKind::get_property_name);
    let invalid_message = match (component_kind, write_result) {
        (_, URI_SUCCESS) => return None,
        (None, URI_ERROR_SETUSERINFO_HOST_NOT_SET) => {
            "Cannot set a userinfo without having a host".to_string()
        }
        (Some(ComponentKind::Host), URI_ERROR_SETHOST_PORT_SET) => {
            "Cannot remove the host from a URI that has a port".to_string()
        }
        (Some(ComponentKind::Host), URI_ERROR_SETHOST_USERINFO_SET) => {
            "Cannot remove the host from a URI that has a userinfo".to_string()
        }
        (Some(ComponentKind::Port), URI_ERROR_SETPORT_HOST_NOT_SET) => {
            "Cannot set a port without having a host".to_string()
        }
        (_, URI_ERROR_SYNTAX) => format!("The specified {subject_text} is malformed"),
        _ => {
            return Some((
                URI_ERROR_CLASS,
                format!("Failed to update the {subject_text}"),
            ));
        }
    };
    Some((INVALID_URI_CLASS, invalid_message))
}

/// php-src's `php_uri_property_write_helper()`: a changed copy of
/// `$this`.
fn write_this_component(
    native_context: &mut dyn NativeContext,
    component_kind: Option<ComponentKind>,
    written_value: WrittenValue,
) -> NativeResult {
    let (this_object, _) = read_this_uri(native_context)?;
    let cloned_parsed = with_this_parsed(native_context, ParsedUri::clone_parsed)?
        .ok_or_else(|| NativeError::create_throw("Error", "Cannot clone the URI"))?;
    write_component(
        native_context,
        &cloned_parsed,
        component_kind,
        &written_value,
    )?;
    let new_object =
        native_context.create_bare_object(&this_object.get_class_name().convert_to_lossy_text())?;
    let parser_kind = match cloned_parsed {
        ParsedUri::Rfc3986(_) => ParserKind::Rfc3986,
        ParsedUri::WhatWg(_) => ParserKind::WhatWg,
    };
    new_object.set_native_payload(Rc::new(UriPayload {
        parser_kind,
        parsed_state: RefCell::new(Some(cloned_parsed)),
    }));
    Ok(PhpValue::Object(new_object))
}

fn run_with_scheme(native_context: &mut dyn NativeContext) -> NativeResult {
    let scheme_value = native_context.read_optional_string_argument(0);
    write_this_component(
        native_context,
        Some(ComponentKind::Scheme),
        WrittenValue::Text(scheme_value),
    )
}

fn run_with_user_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let info_value = native_context.read_optional_string_argument(0);
    write_this_component(native_context, None, WrittenValue::Text(info_value))
}

fn run_with_username(native_context: &mut dyn NativeContext) -> NativeResult {
    let name_value = native_context.read_optional_string_argument(0);
    write_this_component(
        native_context,
        Some(ComponentKind::Username),
        WrittenValue::Text(name_value),
    )
}

fn run_with_password(native_context: &mut dyn NativeContext) -> NativeResult {
    let password_value = native_context.read_optional_string_argument(0);
    write_this_component(
        native_context,
        Some(ComponentKind::Password),
        WrittenValue::Text(password_value),
    )
}

fn run_with_host(native_context: &mut dyn NativeContext) -> NativeResult {
    let host_value = native_context.read_optional_string_argument(0);
    write_this_component(
        native_context,
        Some(ComponentKind::Host),
        WrittenValue::Text(host_value),
    )
}

fn run_with_port(native_context: &mut dyn NativeContext) -> NativeResult {
    let port_value = native_context.read_optional_int_argument(0);
    write_this_component(
        native_context,
        Some(ComponentKind::Port),
        WrittenValue::Port(port_value),
    )
}

fn run_with_path(native_context: &mut dyn NativeContext) -> NativeResult {
    let path_value = native_context.read_string_argument(0);
    write_this_component(
        native_context,
        Some(ComponentKind::Path),
        WrittenValue::Text(Some(path_value)),
    )
}

fn run_with_query(native_context: &mut dyn NativeContext) -> NativeResult {
    let query_value = native_context.read_optional_string_argument(0);
    write_this_component(
        native_context,
        Some(ComponentKind::Query),
        WrittenValue::Text(query_value),
    )
}

fn run_with_fragment(native_context: &mut dyn NativeContext) -> NativeResult {
    let fragment_value = native_context.read_optional_string_argument(0);
    write_this_component(
        native_context,
        Some(ComponentKind::Fragment),
        WrittenValue::Text(fragment_value),
    )
}

/// php-src's `php_uri_recomposition_mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RecomposeMode {
    RawAscii,
    RawUnicode,
    NormalizedAscii,
}

/// The URI as a string; `None` when it can't be recomposed.
fn recompose_uri(
    parsed_uri: &ParsedUri,
    recompose_mode: RecomposeMode,
    exclude_fragment: bool,
) -> Option<Vec<u8>> {
    let mut output_buffer: Vec<u8> = Vec::new();
    match parsed_uri {
        ParsedUri::Rfc3986(uri_pointer) => {
            // SAFETY: the URI is live, and the callback appends to the
            // buffer.
            let recompose_result = unsafe {
                nphp_uriparser_sys::nphp_recompose_rfc3986_uri(
                    *uri_pointer,
                    c_int::from(recompose_mode == RecomposeMode::NormalizedAscii),
                    append_output_byte,
                    (&raw mut output_buffer).cast::<c_void>(),
                )
            };
            if recompose_result != 1 {
                return None;
            }
            if exclude_fragment
                && let Some(hash_position) = output_buffer.iter().rposition(|&byte| byte == b'#')
            {
                output_buffer.truncate(hash_position);
            }
        }
        ParsedUri::WhatWg(url_pointer) => {
            // SAFETY: the URL is live, and the callback appends to the
            // buffer.
            unsafe {
                nphp_lexbor_sys::nphp_serialize_whatwg_url(
                    *url_pointer,
                    c_int::from(recompose_mode == RecomposeMode::RawUnicode),
                    c_int::from(exclude_fragment),
                    append_output_byte,
                    (&raw mut output_buffer).cast::<c_void>(),
                );
            }
        }
    }
    Some(output_buffer)
}

fn create_recompose_error(class_name: &str) -> NativeError {
    NativeError::create_throw(
        URI_ERROR_CLASS,
        format!("Cannot recompose {class_name} to a string"),
    )
}

fn recompose_this_uri(
    native_context: &mut dyn NativeContext,
    recompose_mode: RecomposeMode,
) -> NativeResult {
    let (this_object, _) = read_this_uri(native_context)?;
    with_this_parsed(native_context, |parsed_uri| {
        recompose_uri(parsed_uri, recompose_mode, false)
    })?
    .map(|uri_text| make_string_value(&uri_text))
    .ok_or_else(|| create_recompose_error(&this_object.get_display_class_name()))
}

fn run_to_normalized_string(native_context: &mut dyn NativeContext) -> NativeResult {
    recompose_this_uri(native_context, RecomposeMode::NormalizedAscii)
}

fn run_to_raw_string(native_context: &mut dyn NativeContext) -> NativeResult {
    recompose_this_uri(native_context, RecomposeMode::RawAscii)
}

fn run_to_unicode_string(native_context: &mut dyn NativeContext) -> NativeResult {
    recompose_this_uri(native_context, RecomposeMode::RawUnicode)
}

/// php-src's `uri_equals()`.
fn run_uri_equals(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, this_payload) = read_this_uri(native_context)?;
    let PhpValue::Object(that_object) = native_context.read_argument(0).resolve_reference() else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(that_payload) = read_object_payload(&that_object) else {
        return Ok(PhpValue::Bool(false));
    };
    let exclude_fragment = match native_context.read_argument(1).resolve_reference() {
        PhpValue::Object(mode_object) => !matches!(
            mode_object.read_property(&PhpString::from("name")),
            Some(PhpValue::String(case_name)) if case_name.get_byte_slice() == b"IncludeFragment"
        ),
        _ => true,
    };
    let this_text = downcast_payload(&this_payload)
        .parsed_state
        .borrow()
        .as_ref()
        .and_then(|parsed_uri| {
            recompose_uri(parsed_uri, RecomposeMode::NormalizedAscii, exclude_fragment)
        })
        .ok_or_else(|| create_recompose_error(&this_object.get_display_class_name()))?;
    let that_text = downcast_payload(&that_payload)
        .parsed_state
        .borrow()
        .as_ref()
        .and_then(|parsed_uri| {
            recompose_uri(parsed_uri, RecomposeMode::NormalizedAscii, exclude_fragment)
        })
        .ok_or_else(|| create_recompose_error(&that_object.get_display_class_name()))?;
    Ok(PhpValue::Bool(this_text == that_text))
}

/// Why parsing failed, to throw unless the parse is silent.
type ParseFailure = Option<NativeError>;

/// Parses `input_text` with the parser of `parser_kind` (php-src's
/// `parse` handlers). The second result is the WhatWg `$errors` list when
/// `want_error_list` (always set, even when parsing fails).
fn parse_uri_text(
    native_context: &mut dyn NativeContext,
    parser_kind: ParserKind,
    input_text: &[u8],
    base_parsed: Option<&ParsedUri>,
    want_error_list: bool,
    is_silent: bool,
) -> (Result<ParsedUri, ParseFailure>, Option<PhpArray>) {
    match parser_kind {
        ParserKind::Rfc3986 => (parse_rfc3986_text(input_text, base_parsed, is_silent), None),
        ParserKind::WhatWg => {
            let base_pointer = match base_parsed {
                Some(ParsedUri::WhatWg(url_pointer)) => *url_pointer as *const lxb_url_t,
                _ => std::ptr::null(),
            };
            let terminated_buffer = make_terminated_buffer(input_text);
            // SAFETY: the input is NUL-terminated and outlives the error
            // contexts read below; the base URL is live.
            let url_pointer = unsafe {
                nphp_lexbor_sys::nphp_parse_whatwg_url(
                    terminated_buffer.as_ptr(),
                    input_text.len(),
                    base_pointer,
                )
            };
            let parse_result = (!url_pointer.is_null()).then_some(ParsedUri::WhatWg(url_pointer));
            if (parse_result.is_none() && !is_silent) || want_error_list {
                let (error_list, failure_reason) = match collect_validation_errors(native_context) {
                    Ok(error_pair) => error_pair,
                    Err(native_error) => return (Err(Some(native_error)), None),
                };
                drop(terminated_buffer);
                return match parse_result {
                    Some(parsed_uri) => (Ok(parsed_uri), Some(error_list)),
                    None if is_silent => (Err(None), Some(error_list)),
                    None => {
                        let native_error = create_invalid_url_error(
                            native_context,
                            "URI",
                            error_list.clone(),
                            failure_reason,
                        );
                        (Err(Some(native_error)), Some(error_list))
                    }
                };
            }
            (parse_result.ok_or(None), None)
        }
    }
}

fn parse_rfc3986_text(
    input_text: &[u8],
    base_parsed: Option<&ParsedUri>,
    is_silent: bool,
) -> Result<ParsedUri, ParseFailure> {
    let base_pointer = match base_parsed {
        Some(ParsedUri::Rfc3986(uri_pointer)) => *uri_pointer as *const nphp_rfc3986_uri,
        _ => std::ptr::null(),
    };
    let mut error_code: c_int = 0;
    // SAFETY: the input outlives the call (the parsed URI owns its
    // copy), and the base URI is live.
    let uri_pointer = unsafe {
        nphp_uriparser_sys::nphp_parse_rfc3986_uri(
            input_text.as_ptr().cast(),
            input_text.len(),
            base_pointer,
            &mut error_code,
        )
    };
    let silent_error = |class_name: &str, error_message: &str| {
        (!is_silent).then(|| NativeError::create_throw(class_name, error_message))
    };
    if uri_pointer.is_null() {
        return Err(match error_code {
            nphp_uriparser_sys::URI_ERROR_SYNTAX => {
                silent_error(INVALID_URI_CLASS, "The specified URI is malformed")
            }
            nphp_uriparser_sys::URI_ERROR_ADDBASE_REL_BASE => {
                silent_error(INVALID_URI_CLASS, "The specified base URI must be absolute")
            }
            _ => silent_error(URI_ERROR_CLASS, "Failed to parse the specified URI"),
        });
    }
    let parsed_uri = ParsedUri::Rfc3986(uri_pointer);
    if let Ok(Some(port_text)) = read_rfc3986_text(uri_pointer, UriPartKind::Port, ReadMode::Raw)
        && convert_port_text(&port_text) == -1
    {
        return Err(silent_error(INVALID_URI_CLASS, "The port is out of range"));
    }
    Ok(parsed_uri)
}

fn read_parser_kind(class_name: &[u8]) -> ParserKind {
    if class_name.eq_ignore_ascii_case(WHATWG_CLASS.as_bytes()) {
        ParserKind::WhatWg
    } else {
        ParserKind::Rfc3986
    }
}

/// php-src's `php_uri_instantiate_uri()`: `parse()`, the constructor and
/// `resolve()`.
fn instantiate_uri(
    native_context: &mut dyn NativeContext,
    input_text: PhpString,
    base_object: Option<ObjectHandle>,
    should_throw: bool,
    target_object: Option<ObjectHandle>,
    error_parameter: Option<usize>,
) -> NativeResult {
    let (result_object, is_update) = match target_object {
        Some(this_object) => {
            let native_payload = read_object_payload(&this_object);
            if native_payload.as_ref().is_some_and(|native_payload| {
                downcast_payload(native_payload)
                    .parsed_state
                    .borrow()
                    .is_some()
            }) {
                return Err(NativeError::create_throw(
                    "Error",
                    format!(
                        "Cannot modify readonly object of class {}",
                        this_object.get_display_class_name()
                    ),
                ));
            }
            (this_object, true)
        }
        None => {
            let class_name = match native_context.get_this_object() {
                Some(this_object) => this_object.get_class_name(),
                None => native_context
                    .get_called_class_name()
                    .unwrap_or_else(|| PhpString::from(RFC3986_CLASS)),
            };
            (
                native_context.create_bare_object(&class_name.convert_to_lossy_text())?,
                false,
            )
        }
    };
    let parser_kind = read_parser_kind(result_object.get_class_name().get_byte_slice());
    let base_payload = base_object.as_ref().and_then(read_object_payload);
    let base_state = base_payload
        .as_ref()
        .map(|base_payload| downcast_payload(base_payload).parsed_state.borrow());
    let base_parsed = base_state
        .as_ref()
        .and_then(|base_state| base_state.as_ref());
    let want_error_list = error_parameter
        .is_some_and(|parameter_index| native_context.is_argument_passed(parameter_index));
    let (parse_result, error_list) = parse_uri_text(
        native_context,
        parser_kind,
        input_text.get_byte_slice(),
        base_parsed,
        want_error_list,
        !should_throw,
    );
    drop(base_state);
    let parsed_uri = match parse_result {
        Ok(parsed_uri) => parsed_uri,
        Err(Some(native_error)) => return Err(native_error),
        Err(None) => {
            if let (Some(parameter_index), Some(error_list)) = (error_parameter, error_list)
                && want_error_list
            {
                native_context
                    .write_reference_argument(parameter_index, PhpValue::Array(error_list));
            }
            return Ok(PhpValue::Null);
        }
    };
    if let (Some(parameter_index), Some(error_list)) = (error_parameter, error_list)
        && want_error_list
    {
        native_context.write_reference_argument(parameter_index, PhpValue::Array(error_list));
    }
    let uri_payload = Rc::new(UriPayload {
        parser_kind,
        parsed_state: RefCell::new(Some(parsed_uri)),
    });
    result_object.set_native_payload(uri_payload);
    Ok(if is_update {
        PhpValue::Null
    } else {
        PhpValue::Object(result_object)
    })
}

/// The optional base URL argument.
fn read_base_object(
    native_context: &dyn NativeContext,
    parameter_index: usize,
) -> Option<ObjectHandle> {
    match native_context
        .read_argument(parameter_index)
        .resolve_reference()
    {
        PhpValue::Object(base_object) => Some(base_object),
        _ => None,
    }
}

/// `Uri::parse()` and `Url::parse()`: null for an invalid URI.
fn run_uri_parse(native_context: &mut dyn NativeContext) -> NativeResult {
    let input_text = native_context.read_string_argument(0);
    let base_object = read_base_object(native_context, 1);
    let error_parameter = read_error_parameter(native_context);
    instantiate_uri(
        native_context,
        input_text,
        base_object,
        false,
        None,
        error_parameter,
    )
}

fn run_uri_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let input_text = native_context.read_string_argument(0);
    let base_object = read_base_object(native_context, 1);
    let error_parameter = read_error_parameter(native_context);
    let this_object = native_context.get_this_object();
    instantiate_uri(
        native_context,
        input_text,
        base_object,
        true,
        this_object,
        error_parameter,
    )
}

/// The by-reference `$errors`/`$softErrors` parameter of `Url`'s
/// `parse()` and constructor.
fn read_error_parameter(native_context: &mut dyn NativeContext) -> Option<usize> {
    let class_name = native_context
        .get_this_object()
        .map(|this_object| this_object.get_class_name())
        .or_else(|| native_context.get_called_class_name())?;
    (read_parser_kind(class_name.get_byte_slice()) == ParserKind::WhatWg).then_some(2)
}

fn run_uri_resolve(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, this_payload) = read_this_uri(native_context)?;
    let input_text = native_context.read_string_argument(0);
    let error_parameter =
        (downcast_payload(&this_payload).parser_kind == ParserKind::WhatWg).then_some(1);
    instantiate_uri(
        native_context,
        input_text,
        Some(this_object),
        true,
        None,
        error_parameter,
    )
}

/// `[['uri' => toRawString()], []]`.
fn run_uri_serialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_this_uri(native_context)?;
    let uri_text = with_this_parsed(native_context, |parsed_uri| {
        recompose_uri(parsed_uri, RecomposeMode::RawAscii, false)
    })?
    .ok_or_else(|| create_recompose_error(&this_object.get_display_class_name()))?;
    let mut state_array = PhpArray::create_empty();
    state_array.set_value(
        ArrayKey::String(PhpString::from("uri")),
        make_string_value(&uri_text),
    );
    Ok(PhpValue::Array(PhpArray::create_list(vec![
        PhpValue::Array(state_array),
        PhpValue::Array(PhpArray::create_empty()),
    ])))
}

/// php-src's `uri_unserialize()`.
fn run_uri_unserialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, this_payload) = read_this_uri(native_context)?;
    let class_name = this_object.get_display_class_name();
    let invalid_message = format!("Invalid serialization data for {class_name} object");
    let uri_payload = downcast_payload(&this_payload);
    if uri_payload.parsed_state.borrow().is_some() {
        // Two exceptions, the second chained to the first, as in PHP.
        let readonly_error = native_context.create_object(
            "Error",
            vec![PhpValue::from(
                format!("Cannot modify readonly object of class {class_name}").as_str(),
            )],
        )?;
        let chained_error = native_context.create_object(
            "Exception",
            vec![
                PhpValue::from(invalid_message.as_str()),
                PhpValue::Int(0),
                PhpValue::Object(readonly_error),
            ],
        )?;
        return Err(NativeError::ThrowObject(chained_error));
    }
    let invalid_error = || NativeError::create_throw("Exception", invalid_message.clone());
    let data_array = native_context.read_array_argument(0);
    if data_array.get_length() != 2 {
        return Err(invalid_error());
    }
    let Some(PhpValue::Array(state_array)) = data_array
        .get_value(&ArrayKey::Int(0))
        .map(PhpValue::resolve_reference)
    else {
        return Err(invalid_error());
    };
    if state_array.get_length() != 1 {
        return Err(invalid_error());
    }
    let Some(PhpValue::String(uri_text)) = state_array
        .get_value(&ArrayKey::String(PhpString::from("uri")))
        .map(PhpValue::resolve_reference)
    else {
        return Err(invalid_error());
    };
    let (parse_result, _) = parse_uri_text(
        native_context,
        uri_payload.parser_kind,
        uri_text.get_byte_slice(),
        None,
        false,
        true,
    );
    let Ok(parsed_uri) = parse_result else {
        return Err(invalid_error());
    };
    *uri_payload.parsed_state.borrow_mut() = Some(parsed_uri);
    match data_array
        .get_value(&ArrayKey::Int(1))
        .map(PhpValue::resolve_reference)
    {
        Some(PhpValue::Array(property_array)) if property_array.is_empty() => Ok(PhpValue::Null),
        _ => Err(invalid_error()),
    }
}

/// The properties, then each component as read raw.
fn run_uri_debug_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, this_payload) = read_this_uri(native_context)?;
    let mut debug_array = this_object.get_property_table();
    if let Some(parsed_uri) = downcast_payload(&this_payload)
        .parsed_state
        .borrow()
        .as_ref()
    {
        for component_kind in ComponentKind::ALL_ITEMS {
            if let Ok(component_value) = read_component(parsed_uri, component_kind, ReadMode::Raw) {
                debug_array.set_value(
                    ArrayKey::String(PhpString::from(component_kind.get_property_name())),
                    component_value,
                );
            }
        }
    }
    Ok(PhpValue::Array(debug_array))
}

/// Whether a property slot already holds a value (readonly properties can
/// be set once).
fn has_property_value(object_handle: &ObjectHandle, property_name: &str) -> bool {
    !matches!(
        object_handle.read_property(&PhpString::from(property_name)),
        None | Some(PhpValue::Uninitialized)
    )
}

fn create_readonly_error(class_name: &str, property_name: &str) -> NativeError {
    NativeError::create_throw(
        "Error",
        format!("Cannot modify readonly property {class_name}::${property_name}"),
    )
}

/// `new InvalidUrlException($message, $errors, $code, $previous)`.
fn run_invalid_url_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let Some(this_object) = native_context.get_this_object() else {
        return Ok(PhpValue::Null);
    };
    // zend_update_exception_properties(): only what was passed.
    if native_context.is_argument_passed(0) {
        let message_value = native_context.read_argument(0);
        this_object.write_property(PhpString::from("\0*\0message"), message_value);
    }
    let code_value = native_context.read_int_argument(2);
    if code_value != 0 {
        this_object.write_property(PhpString::from("\0*\0code"), PhpValue::Int(code_value));
    }
    if let PhpValue::Object(previous_object) = native_context.read_argument(3).resolve_reference() {
        this_object.write_property(
            PhpString::from("\0Exception\0previous"),
            PhpValue::Object(previous_object),
        );
    }
    let error_list = native_context.read_array_argument(1);
    for (expected_index, (entry_key, entry_value)) in error_list.iterate_entry_items().enumerate() {
        let is_validation_error = matches!(entry_value, PhpValue::Object(entry_object)
            if native_context.is_instance_of(entry_object, VALIDATION_ERROR_CLASS));
        if entry_key != ArrayKey::Int(expected_index as i64) || !is_validation_error {
            return Err(native_context.create_argument_error(
                "ValueError",
                2,
                "errors",
                &format!("must be a list of {VALIDATION_ERROR_CLASS}"),
            ));
        }
    }
    if has_property_value(&this_object, "errors") {
        return Err(create_readonly_error(INVALID_URL_CLASS, "errors"));
    }
    this_object.write_property(PhpString::from("errors"), PhpValue::Array(error_list));
    Ok(PhpValue::Null)
}

/// `new UrlValidationError($context, $type, $failure)`.
fn run_validation_error_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let Some(this_object) = native_context.get_this_object() else {
        return Ok(PhpValue::Null);
    };
    for (parameter_index, property_name) in ["context", "type", "failure"].into_iter().enumerate() {
        if has_property_value(&this_object, property_name) {
            return Err(create_readonly_error(VALIDATION_ERROR_CLASS, property_name));
        }
        let property_value = native_context.read_argument(parameter_index);
        this_object.write_property(PhpString::from(property_name), property_value);
    }
    Ok(PhpValue::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_port_text_conversion() {
        assert_eq!(convert_port_text(b"8080"), 8080);
        assert_eq!(convert_port_text(b"000443"), 443);
        assert_eq!(convert_port_text(b"0"), 0);
        assert_eq!(convert_port_text(b"9223372036854775807"), i64::MAX);
        assert_eq!(convert_port_text(b"9223372036854775808"), -1);
        assert_eq!(convert_port_text(b"99999999999999999999999"), -1);
    }

    #[test]
    fn test_rfc3986_round_trip() {
        let parsed_uri =
            parse_rfc3986_text(b"HTTPS://user:pw@Example.COM:8080/a/../b?q#f", None, true)
                .expect("a valid URI");
        let raw_text = recompose_uri(&parsed_uri, RecomposeMode::RawAscii, false).unwrap();
        assert_eq!(raw_text, b"HTTPS://user:pw@Example.COM:8080/a/../b?q#f");
        let normalized_text =
            recompose_uri(&parsed_uri, RecomposeMode::NormalizedAscii, true).unwrap();
        assert_eq!(normalized_text, b"https://user:pw@example.com:8080/b?q");
        assert!(matches!(
            read_component(&parsed_uri, ComponentKind::Port, ReadMode::Raw),
            Ok(PhpValue::Int(8080))
        ));
        assert!(parse_rfc3986_text(b"http://[::1", None, true).is_err());
    }

    #[test]
    fn test_whatwg_serialization() {
        let input_text = make_terminated_buffer(b"HTTPS://EXAMPLE.com:443/a/./b");
        // SAFETY: the input is NUL-terminated.
        let url_pointer = unsafe {
            nphp_lexbor_sys::nphp_parse_whatwg_url(
                input_text.as_ptr(),
                input_text.len() - 1,
                std::ptr::null(),
            )
        };
        assert!(!url_pointer.is_null());
        let parsed_url = ParsedUri::WhatWg(url_pointer);
        let serialized_text = recompose_uri(&parsed_url, RecomposeMode::RawAscii, false).unwrap();
        assert_eq!(serialized_text, b"https://example.com/a/b");
        assert!(matches!(
            read_component(&parsed_url, ComponentKind::Port, ReadMode::Raw),
            Ok(PhpValue::Null)
        ));
        let cloned_url = parsed_url.clone_parsed().expect("a copy");
        drop(parsed_url);
        let cloned_text = recompose_uri(&cloned_url, RecomposeMode::RawAscii, false).unwrap();
        assert_eq!(cloned_text, b"https://example.com/a/b");
    }
}
