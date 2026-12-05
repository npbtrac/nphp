//! PHP's `iconv` extension, ported from php-src's `ext/iconv/iconv.c` on
//! the C library's `iconv(3)`, as PHP builds it (glibc's, for the
//! reference PHP). The algorithms are php-src's, step for step
//! (`iconv_text`, `mime_header`), so results, errors and quirks are PHP's
//! wherever nphp runs on the same C library.
//!
//! The `convert.iconv.*` stream filters are here too (`iconv_filter`).
//! Not here yet: `ob_iconv_handler`, which php-src registers as an output
//! handler alias, not a function (nphp's output buffers take only
//! callables).

mod iconv_converter;
mod iconv_filter;
mod iconv_text;
mod mime_header;

use nphp_ext_api::{
    ArrayKey, DeprecationTiming, ExtensionModule, IniDeprecation, IniEntry, NativeContext,
    NativeContextShortcut, NativeError, NativeHandler, NativeResult, PhpArray, PhpString, PhpValue,
    make_string_value,
};

use crate::iconv_converter::{IconvError, UCS4_ENCODING, cut_at_nul, describe_iconv_library};
use crate::mime_header::{EncodeRequest, EncodingScheme};

/// The `iconv` extension.
pub static ICONV_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "iconv",
    extension_version: "8.5.13",
    stub_source: include_str!("iconv.stub.php"),
    function_items: ICONV_FUNCTION_ITEMS,
    method_items: &[],
    class_items: &[],
    constant_items: Some(add_iconv_constants),
    ini_items: ICONV_INI_ITEMS,
    stream_wrapper_items: &[],
    stream_filter_items: iconv_filter::ICONV_FILTER_ITEMS,
    socket_transport_items: &[],
};

/// php-src's `ICONV_CSNMAXLEN`: an encoding name must be shorter.
pub(crate) const CHARSET_MAX_LENGTH: usize = 64;

const INPUT_ENCODING_SETTING: &str = "iconv.input_encoding";
const OUTPUT_ENCODING_SETTING: &str = "iconv.output_encoding";
const INTERNAL_ENCODING_SETTING: &str = "iconv.internal_encoding";

/// php-src's `PHP_INI_BEGIN()` list for iconv: each setting is deprecated
/// when set at runtime, and a name of 64 bytes or more is refused
/// without a message.
const ICONV_INI_ITEMS: &[IniEntry] = &[
    IniEntry {
        setting_name: INPUT_ENCODING_SETTING,
        default_value: "",
        check_value: Some(check_charset_setting),
        setting_deprecation: Some(IniDeprecation {
            deprecation_text: "Use of iconv.input_encoding is deprecated",
            deprecation_timing: DeprecationTiming::RuntimeAfterCheck,
        }),
    },
    IniEntry {
        setting_name: OUTPUT_ENCODING_SETTING,
        default_value: "",
        check_value: Some(check_charset_setting),
        setting_deprecation: Some(IniDeprecation {
            deprecation_text: "Use of iconv.output_encoding is deprecated",
            deprecation_timing: DeprecationTiming::RuntimeAfterCheck,
        }),
    },
    IniEntry {
        setting_name: INTERNAL_ENCODING_SETTING,
        default_value: "",
        check_value: Some(check_charset_setting),
        setting_deprecation: Some(IniDeprecation {
            deprecation_text: "Use of iconv.internal_encoding is deprecated",
            deprecation_timing: DeprecationTiming::RuntimeAfterCheck,
        }),
    },
];

const ICONV_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("iconv_strlen", run_iconv_strlen),
    ("iconv_substr", run_iconv_substr),
    ("iconv_strpos", run_iconv_strpos),
    ("iconv_strrpos", run_iconv_strrpos),
    ("iconv_mime_encode", run_iconv_mime_encode),
    ("iconv_mime_decode", run_iconv_mime_decode),
    ("iconv_mime_decode_headers", run_iconv_mime_decode_headers),
    ("iconv", run_iconv),
    ("iconv_set_encoding", run_iconv_set_encoding),
    ("iconv_get_encoding", run_iconv_get_encoding),
];

/// `ICONV_IMPL` and `ICONV_VERSION`, which depend on the C library nphp
/// was built with.
fn add_iconv_constants(constant_items: &mut Vec<(String, PhpValue)>) {
    let (library_name, library_version) = describe_iconv_library();
    constant_items.push((
        "ICONV_IMPL".to_string(),
        make_string_value(library_name.as_bytes()),
    ));
    constant_items.push((
        "ICONV_VERSION".to_string(),
        make_string_value(library_version.as_bytes()),
    ));
}

/// php-src's `OnUpdateInputEncoding` (and the output and internal ones).
fn check_charset_setting(new_value: &PhpString, _current_value: &PhpString) -> Result<(), String> {
    if new_value.get_length() >= CHARSET_MAX_LENGTH {
        return Err(String::new());
    }
    Ok(())
}

/// php-src's `get_internal_encoding()` (and the input and output ones):
/// the iconv setting, else PHP's `internal_encoding` (`input_encoding`,
/// `output_encoding`), else `default_charset`, else UTF-8.
fn read_charset_setting(
    native_context: &dyn NativeContext,
    iconv_setting: &str,
    core_setting: &str,
) -> Vec<u8> {
    for setting_name in [iconv_setting, core_setting, "default_charset"] {
        if let Some(setting_text) = native_context.read_ini_value(setting_name) {
            let setting_bytes = cut_at_nul(setting_text.get_byte_slice());
            if !setting_bytes.is_empty() {
                return setting_bytes.to_vec();
            }
        }
    }
    b"UTF-8".to_vec()
}

fn read_internal_encoding(native_context: &dyn NativeContext) -> Vec<u8> {
    read_charset_setting(
        native_context,
        INTERNAL_ENCODING_SETTING,
        "internal_encoding",
    )
}

/// An optional `?string $encoding` argument: the internal encoding for
/// null, `None` (after php-src's warning) for a name that is too long.
fn read_encoding_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Option<Vec<u8>> {
    match native_context.read_optional_string_argument(parameter_index) {
        None => Some(read_internal_encoding(native_context)),
        Some(charset_name) if charset_name.get_length() >= CHARSET_MAX_LENGTH => {
            report_length_warning(native_context);
            None
        }
        Some(charset_name) => Some(charset_name.get_byte_slice().to_vec()),
    }
}

fn report_length_warning(native_context: &mut dyn NativeContext) {
    native_context.report_warning(&format!(
        "Encoding parameter exceeds the maximum allowed length of {CHARSET_MAX_LENGTH} characters"
    ));
}

/// php-src's `_php_iconv_show_error()`.
fn report_iconv_error(
    native_context: &mut dyn NativeContext,
    iconv_error: IconvError,
    output_charset: &[u8],
    input_charset: &[u8],
) -> Result<(), NativeError> {
    match iconv_error {
        IconvError::OpenFailure => native_context.report_warning("Cannot open converter"),
        IconvError::WrongCharset => native_context.report_warning(&format!(
            "Wrong encoding, conversion from \"{}\" to \"{}\" is not allowed",
            String::from_utf8_lossy(cut_at_nul(input_charset)),
            String::from_utf8_lossy(cut_at_nul(output_charset))
        )),
        IconvError::IncompleteCharacter => native_context
            .report_notice("Detected an incomplete multibyte character in input string"),
        IconvError::IllegalSequence => {
            native_context.report_notice("Detected an illegal character in input string")
        }
        IconvError::BufferTooBig => native_context.report_warning("Buffer length exceeded"),
        IconvError::MalformedText => native_context.report_warning("Malformed string"),
        IconvError::OffsetOutside => {
            return Err(native_context.create_argument_error(
                "ValueError",
                3,
                "offset",
                "must be contained in argument #1 ($haystack)",
            ));
        }
        IconvError::UnknownFailure(errno_value) => {
            native_context.report_notice(&format!("Unknown error ({errno_value})"))
        }
    }
    Ok(())
}

/// `iconv_strlen(string $string, ?string $encoding = null): int|false`
fn run_iconv_strlen(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let Some(charset_name) = read_encoding_argument(native_context, 1) else {
        return Ok(PhpValue::Bool(false));
    };
    match iconv_text::count_characters(source_text.get_byte_slice(), &charset_name) {
        Ok(character_count) => Ok(PhpValue::Int(character_count as i64)),
        Err(iconv_error) => {
            report_iconv_error(native_context, iconv_error, UCS4_ENCODING, &charset_name)?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `iconv_substr(string $string, int $offset, ?int $length = null,
/// ?string $encoding = null): string|false`
fn run_iconv_substr(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let start_offset = native_context.read_int_argument(1);
    let cut_length = native_context.read_optional_int_argument(2);
    let Some(charset_name) = read_encoding_argument(native_context, 3) else {
        return Ok(PhpValue::Bool(false));
    };
    let cut_length = cut_length.unwrap_or(source_text.get_length() as i64);
    match iconv_text::extract_characters(
        source_text.get_byte_slice(),
        start_offset,
        cut_length,
        &charset_name,
    ) {
        Ok(result_text) if result_text.is_started => Ok(make_string_value(&result_text.text_bytes)),
        Ok(_) => Ok(PhpValue::Bool(false)),
        Err(iconv_error) => {
            report_iconv_error(native_context, iconv_error, UCS4_ENCODING, &charset_name)?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `iconv_strpos(string $haystack, string $needle, int $offset = 0,
/// ?string $encoding = null): int|false`
fn run_iconv_strpos(native_context: &mut dyn NativeContext) -> NativeResult {
    let haystack_text = native_context.read_string_argument(0);
    let needle_text = native_context.read_string_argument(1);
    let mut start_offset = native_context.read_int_argument(2);
    let Some(charset_name) = read_encoding_argument(native_context, 3) else {
        return Ok(PhpValue::Bool(false));
    };
    if start_offset < 0 {
        // A negative offset counts from the end.
        match iconv_text::count_characters(haystack_text.get_byte_slice(), &charset_name) {
            Ok(haystack_length) => start_offset += haystack_length as i64,
            Err(iconv_error) => {
                report_iconv_error(native_context, iconv_error, UCS4_ENCODING, &charset_name)?;
                return Ok(PhpValue::Bool(false));
            }
        }
        if start_offset < 0 {
            return Err(native_context.create_argument_error(
                "ValueError",
                3,
                "offset",
                "must be contained in argument #1 ($haystack)",
            ));
        }
    }
    if needle_text.is_empty() {
        return Ok(PhpValue::Bool(false));
    }
    let search_result = iconv_text::find_text_position(
        haystack_text.get_byte_slice(),
        needle_text.get_byte_slice(),
        start_offset as usize,
        &charset_name,
        false,
    );
    finish_position_result(native_context, search_result, &charset_name)
}

/// `iconv_strrpos(string $haystack, string $needle, ?string $encoding =
/// null): int|false`
fn run_iconv_strrpos(native_context: &mut dyn NativeContext) -> NativeResult {
    let haystack_text = native_context.read_string_argument(0);
    let needle_text = native_context.read_string_argument(1);
    if needle_text.is_empty() {
        return Ok(PhpValue::Bool(false));
    }
    let Some(charset_name) = read_encoding_argument(native_context, 2) else {
        return Ok(PhpValue::Bool(false));
    };
    let search_result = iconv_text::find_text_position(
        haystack_text.get_byte_slice(),
        needle_text.get_byte_slice(),
        0,
        &charset_name,
        true,
    );
    finish_position_result(native_context, search_result, &charset_name)
}

fn finish_position_result(
    native_context: &mut dyn NativeContext,
    search_result: Result<Option<usize>, IconvError>,
    charset_name: &[u8],
) -> NativeResult {
    match search_result {
        Ok(Some(found_position)) => Ok(PhpValue::Int(found_position as i64)),
        Ok(None) => Ok(PhpValue::Bool(false)),
        Err(iconv_error) => {
            report_iconv_error(native_context, iconv_error, UCS4_ENCODING, charset_name)?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// An option of `iconv_mime_encode()`, references followed.
fn read_option_value(option_items: &PhpArray, option_name: &str) -> Option<PhpValue> {
    option_items
        .get_value(&ArrayKey::String(PhpString::from(option_name)))
        .map(PhpValue::resolve_reference)
}

/// A charset option: `Ok(None)` when it isn't a non-empty string, `Err`
/// (after the warning) when it is too long.
fn read_charset_option(
    native_context: &mut dyn NativeContext,
    option_items: &PhpArray,
    option_name: &str,
) -> Result<Option<Vec<u8>>, ()> {
    match read_option_value(option_items, option_name) {
        Some(PhpValue::String(charset_name)) => {
            if charset_name.get_length() >= CHARSET_MAX_LENGTH {
                report_length_warning(native_context);
                return Err(());
            }
            Ok((!charset_name.is_empty()).then(|| charset_name.get_byte_slice().to_vec()))
        }
        _ => Ok(None),
    }
}

/// `iconv_mime_encode(string $field_name, string $field_value, array
/// $options = []): string|false`
fn run_iconv_mime_encode(native_context: &mut dyn NativeContext) -> NativeResult {
    let field_name = native_context.read_string_argument(0);
    let field_value = native_context.read_string_argument(1);
    let option_items = match native_context.read_argument(2) {
        PhpValue::Array(option_items) => option_items,
        _ => PhpArray::create_empty(),
    };
    let mut input_charset = read_internal_encoding(native_context);
    let mut output_charset = input_charset.clone();
    let mut max_line_length: i64 = 76;
    let mut line_break = b"\r\n".to_vec();
    let mut encoding_scheme = EncodingScheme::Base64Scheme;
    if let Some(PhpValue::String(scheme_name)) = read_option_value(&option_items, "scheme") {
        match scheme_name.get_byte_slice().first() {
            Some(b'B' | b'b') => encoding_scheme = EncodingScheme::Base64Scheme,
            Some(b'Q' | b'q') => encoding_scheme = EncodingScheme::QuotedScheme,
            _ => {}
        }
    }
    match read_charset_option(native_context, &option_items, "input-charset") {
        Ok(Some(charset_name)) => input_charset = charset_name,
        Ok(None) => {}
        Err(()) => return Ok(PhpValue::Bool(false)),
    }
    match read_charset_option(native_context, &option_items, "output-charset") {
        Ok(Some(charset_name)) => output_charset = charset_name,
        Ok(None) => {}
        Err(()) => return Ok(PhpValue::Bool(false)),
    }
    if let Some(length_value) = read_option_value(&option_items, "line-length") {
        // A negative length works like 0 (php-src's PHP-8.5 branch, after
        // 8.5.13, which turned it into a huge size).
        max_line_length = native_context.convert_to_int(&length_value).max(0);
    }
    if let Some(break_value) = read_option_value(&option_items, "line-break-chars") {
        line_break = match break_value {
            PhpValue::String(break_text) => break_text.get_byte_slice().to_vec(),
            other_value => native_context
                .convert_to_string(&other_value)?
                .get_byte_slice()
                .to_vec(),
        };
    }
    let max_line_length = max_line_length as usize;
    let encode_request = EncodeRequest {
        field_name: field_name.get_byte_slice(),
        field_value: field_value.get_byte_slice(),
        max_line_length,
        line_break: &line_break,
        encoding_scheme,
        output_charset: &output_charset,
        input_charset: &input_charset,
    };
    match mime_header::encode_mime_header(&encode_request) {
        Ok(encoded_bytes) => Ok(make_string_value(&encoded_bytes)),
        Err(iconv_error) => {
            report_iconv_error(native_context, iconv_error, &output_charset, &input_charset)?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `iconv_mime_decode(string $string, int $mode = 0, ?string $encoding =
/// null): string|false`
fn run_iconv_mime_decode(native_context: &mut dyn NativeContext) -> NativeResult {
    let encoded_text = native_context.read_string_argument(0);
    let decode_mode = native_context.read_int_argument(1);
    let Some(charset_name) = read_encoding_argument(native_context, 2) else {
        return Ok(PhpValue::Bool(false));
    };
    let (decode_result, _) = mime_header::decode_mime_header(
        encoded_text.get_byte_slice(),
        &charset_name,
        decode_mode as i32 as i64,
    );
    match decode_result {
        Ok(decoded_text) => Ok(make_string_value(&decoded_text.text_bytes)),
        Err(iconv_error) => {
            report_iconv_error(native_context, iconv_error, &charset_name, b"???")?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `iconv_mime_decode_headers(string $headers, int $mode = 0, ?string
/// $encoding = null): array|false`
fn run_iconv_mime_decode_headers(native_context: &mut dyn NativeContext) -> NativeResult {
    let header_text = native_context.read_string_argument(0);
    let decode_mode = native_context.read_int_argument(1);
    let Some(charset_name) = read_encoding_argument(native_context, 2) else {
        return Ok(PhpValue::Bool(false));
    };
    let mut header_items = PhpArray::create_empty();
    let mut remaining_bytes = header_text.get_byte_slice();
    while !remaining_bytes.is_empty() {
        let (decode_result, next_position) = mime_header::decode_mime_header(
            remaining_bytes,
            &charset_name,
            decode_mode as i32 as i64,
        );
        let decoded_header = match decode_result {
            Ok(decoded_header) => decoded_header,
            Err(iconv_error) => {
                report_iconv_error(native_context, iconv_error, &charset_name, b"???")?;
                return Ok(PhpValue::Bool(false));
            }
        };
        if !decoded_header.is_started {
            break;
        }
        let header_bytes = &decoded_header.text_bytes;
        if let Some(colon_position) = header_bytes
            .iter()
            .position(|header_byte| *header_byte == b':')
        {
            let header_name = &header_bytes[..colon_position];
            let value_start = header_bytes[colon_position + 1..]
                .iter()
                .position(|header_byte| *header_byte != b' ' && *header_byte != b'\t')
                .map_or(header_bytes.len(), |skip_count| {
                    colon_position + 1 + skip_count
                });
            let header_value = make_string_value(&header_bytes[value_start..]);
            let header_key = ArrayKey::create_from_string(PhpString::from(header_name));
            // php-src looks the name up as a string key only, so a numeric
            // name never finds the int key it was stored under.
            let existing_value = match &header_key {
                ArrayKey::String(_) => header_items.get_value_mut(&header_key),
                ArrayKey::Int(_) => None,
            };
            match existing_value {
                Some(PhpValue::Array(value_items)) => {
                    let _ = value_items.push_value(header_value);
                }
                Some(existing_value) => {
                    let first_value = std::mem::take(existing_value);
                    *existing_value =
                        PhpValue::Array(PhpArray::create_list(vec![first_value, header_value]));
                }
                None => header_items.set_value(header_key, header_value),
            }
        }
        remaining_bytes = &remaining_bytes[next_position.min(remaining_bytes.len())..];
    }
    Ok(PhpValue::Array(header_items))
}

/// `iconv(string $from_encoding, string $to_encoding, string $string):
/// string|false`
fn run_iconv(native_context: &mut dyn NativeContext) -> NativeResult {
    let input_charset = native_context.read_string_argument(0);
    let output_charset = native_context.read_string_argument(1);
    let source_text = native_context.read_string_argument(2);
    if input_charset.get_length() >= CHARSET_MAX_LENGTH
        || output_charset.get_length() >= CHARSET_MAX_LENGTH
    {
        report_length_warning(native_context);
        return Ok(PhpValue::Bool(false));
    }
    match iconv_text::convert_text(
        source_text.get_byte_slice(),
        output_charset.get_byte_slice(),
        input_charset.get_byte_slice(),
    ) {
        Ok(converted_bytes) => Ok(make_string_value(&converted_bytes)),
        Err(iconv_error) => {
            report_iconv_error(
                native_context,
                iconv_error,
                output_charset.get_byte_slice(),
                input_charset.get_byte_slice(),
            )?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// The setting `iconv_set_encoding()` and `iconv_get_encoding()` name
/// with `$type`.
fn find_type_setting(type_name: &[u8]) -> Option<(&'static str, &'static str)> {
    [
        ("input_encoding", INPUT_ENCODING_SETTING),
        ("output_encoding", OUTPUT_ENCODING_SETTING),
        ("internal_encoding", INTERNAL_ENCODING_SETTING),
    ]
    .into_iter()
    .find(|(type_label, _)| type_label.as_bytes().eq_ignore_ascii_case(type_name))
}

/// `iconv_set_encoding(string $type, string $encoding): bool`: sets the
/// iconv setting, as `ini_set()` would (with its deprecation).
fn run_iconv_set_encoding(native_context: &mut dyn NativeContext) -> NativeResult {
    let type_name = native_context.read_string_argument(0);
    let charset_name = native_context.read_string_argument(1);
    if charset_name.get_length() >= CHARSET_MAX_LENGTH {
        report_length_warning(native_context);
        return Ok(PhpValue::Bool(false));
    }
    let Some((_, setting_name)) = find_type_setting(type_name.get_byte_slice()) else {
        return Ok(PhpValue::Bool(false));
    };
    native_context.report_deprecation(&format!("Use of {setting_name} is deprecated"));
    native_context.write_ini_value(setting_name, &charset_name);
    Ok(PhpValue::Bool(true))
}

/// `iconv_get_encoding(string $type = "all"): array|string|false`
fn run_iconv_get_encoding(native_context: &mut dyn NativeContext) -> NativeResult {
    let type_name = native_context.read_string_argument(0);
    let read_type_value = |native_context: &dyn NativeContext, type_label: &str| -> Vec<u8> {
        match type_label {
            "input_encoding" => {
                read_charset_setting(native_context, INPUT_ENCODING_SETTING, "input_encoding")
            }
            "output_encoding" => {
                read_charset_setting(native_context, OUTPUT_ENCODING_SETTING, "output_encoding")
            }
            _ => read_internal_encoding(native_context),
        }
    };
    if type_name.get_byte_slice().eq_ignore_ascii_case(b"all") {
        let mut encoding_items = PhpArray::create_empty();
        for type_label in ["input_encoding", "output_encoding", "internal_encoding"] {
            encoding_items.set_value(
                ArrayKey::from(type_label),
                make_string_value(&read_type_value(native_context, type_label)),
            );
        }
        return Ok(PhpValue::Array(encoding_items));
    }
    match find_type_setting(type_name.get_byte_slice()) {
        Some((type_label, _)) => Ok(make_string_value(&read_type_value(
            native_context,
            type_label,
        ))),
        None => Ok(PhpValue::Bool(false)),
    }
}
