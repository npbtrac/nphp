//! PHP's `json` extension: `json_encode()`, `json_decode()`,
//! `json_validate()` and the error functions.

use nphp_ext_api::nphp_runtime::allocation_counter;
use nphp_ext_api::nphp_runtime::float_format::format_float;
use nphp_ext_api::nphp_runtime::numeric_string::{NumericValue, parse_numeric_string};
use nphp_ext_api::{
    ArrayKey, ExtensionModule, NativeContext, NativeContextShortcut, NativeError, NativeHandler,
    NativeResult, ObjectHandle, PhpArray, PhpString, PhpValue, check_stack_limit,
    make_string_value, read_remaining_stack, read_utf8_char,
};

/// The `json` extension.
pub static JSON_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "json",
    extension_version: "8.5.13",
    stub_source: include_str!("json.stub.php"),
    function_items: JSON_FUNCTION_ITEMS,
    method_items: &[],
    class_items: &[],
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

const JSON_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("json_encode", run_json_encode),
    ("json_decode", run_json_decode),
    ("json_validate", run_json_validate),
    ("json_last_error", run_json_last_error),
    ("json_last_error_msg", run_json_last_error_msg),
];

const JSON_HEX_TAG: i64 = 1;
const JSON_HEX_AMP: i64 = 2;
const JSON_HEX_APOS: i64 = 4;
const JSON_HEX_QUOT: i64 = 8;
const JSON_FORCE_OBJECT: i64 = 16;
const JSON_NUMERIC_CHECK: i64 = 32;
const JSON_UNESCAPED_SLASHES: i64 = 64;
const JSON_PRETTY_PRINT: i64 = 128;
const JSON_UNESCAPED_UNICODE: i64 = 256;
const JSON_PARTIAL_OUTPUT_ON_ERROR: i64 = 512;
const JSON_PRESERVE_ZERO_FRACTION: i64 = 1024;
const JSON_UNESCAPED_LINE_TERMINATORS: i64 = 2048;
const JSON_OBJECT_AS_ARRAY: i64 = 1;
const JSON_BIGINT_AS_STRING: i64 = 2;
const JSON_INVALID_UTF8_IGNORE: i64 = 1_048_576;
const JSON_INVALID_UTF8_SUBSTITUTE: i64 = 2_097_152;
const JSON_THROW_ON_ERROR: i64 = 4_194_304;

/// `JSON_ERROR_*` codes.
const ERROR_DEPTH: i64 = 1;
const ERROR_STATE_MISMATCH: i64 = 2;
const ERROR_CTRL_CHAR: i64 = 3;
const ERROR_SYNTAX: i64 = 4;
const ERROR_UTF8: i64 = 5;
const ERROR_RECURSION: i64 = 6;
const ERROR_INF_OR_NAN: i64 = 7;
const ERROR_UNSUPPORTED_TYPE: i64 = 8;
const ERROR_INVALID_PROPERTY_NAME: i64 = 9;
const ERROR_UTF16: i64 = 10;
const ERROR_NON_BACKED_ENUM: i64 = 11;
/// Not a `JSON_ERROR_*` code: decoding stopped at `memory_limit`.
const ERROR_MEMORY_LIMIT: i64 = -1;

/// The last error of the request.
#[derive(Default)]
struct JsonState {
    last_error: i64,
}

fn describe_json_error(error_code: i64) -> &'static str {
    match error_code {
        0 => "No error",
        1 => "Maximum stack depth exceeded",
        2 => "State mismatch (invalid or malformed JSON)",
        3 => "Control character error, possibly incorrectly encoded",
        4 => "Syntax error",
        5 => "Malformed UTF-8 characters, possibly incorrectly encoded",
        6 => "Recursion detected",
        7 => "Inf and NaN cannot be JSON encoded",
        8 => "Type is not supported",
        9 => "The decoded property name is invalid",
        10 => "Single unpaired UTF-16 surrogate in unicode escape",
        11 => "Non-backed enums have no default serialization",
        _ => "Unknown error",
    }
}

/// Records the result of an operation, or throws `JsonException` with
/// `JSON_THROW_ON_ERROR` (which leaves the last error alone).
fn finish_operation(
    native_context: &mut dyn NativeContext,
    error_code: i64,
    option_flags: i64,
) -> Result<(), NativeError> {
    if option_flags & JSON_THROW_ON_ERROR != 0 {
        if error_code != 0 {
            let exception_object = native_context.create_object(
                "JsonException",
                vec![
                    PhpValue::from(describe_json_error(error_code)),
                    PhpValue::Int(error_code),
                ],
            )?;
            return Err(NativeError::ThrowObject(exception_object));
        }
        return Ok(());
    }
    native_context
        .get_extension_state()
        .get_state::<JsonState>()
        .last_error = error_code;
    Ok(())
}

fn run_json_last_error(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(
        native_context
            .get_extension_state()
            .get_state::<JsonState>()
            .last_error,
    ))
}

fn run_json_last_error_msg(native_context: &mut dyn NativeContext) -> NativeResult {
    let last_error = native_context
        .get_extension_state()
        .get_state::<JsonState>()
        .last_error;
    Ok(PhpValue::from(describe_json_error(last_error)))
}

/// How much native stack the decoder keeps free: php-src's parser doesn't
/// recurse, nphp's does, so deep input fails with a depth error instead.
const STACK_RESERVE_SIZE: usize = 256 * 1024;

/// The objects being encoded, across nested `json_encode()` calls (php-src
/// keeps these as flags on the objects themselves).
#[derive(Default)]
struct JsonGuardState {
    /// Objects whose properties are being encoded (`GC_PROTECT_RECURSION`).
    protected_object_items: Vec<u32>,
    /// `JsonSerializable` objects whose `jsonSerialize()` is running.
    serializing_object_items: Vec<u32>,
}

/// What `json_encode()` carries through the value (php-src's
/// `php_json_encoder`).
struct EncodeState {
    maximum_depth: i64,
    current_depth: i64,
    error_code: i64,
    protected_array_items: Vec<usize>,
    serialize_precision: i32,
}

/// `json_encode(mixed $value, int $flags = 0, int $depth = 512): string|false`
fn run_json_encode(native_context: &mut dyn NativeContext) -> NativeResult {
    let encoded_value = native_context.read_argument(0);
    let option_flags = native_context.read_int_argument(1);
    let maximum_depth = native_context.read_int_argument(2);
    if i32::try_from(maximum_depth).is_err() {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "depth",
            &format!("must be between {} and {}", i32::MIN, i32::MAX),
        ));
    }
    let mut encode_state = EncodeState {
        maximum_depth,
        current_depth: 0,
        error_code: 0,
        protected_array_items: Vec::new(),
        serialize_precision: native_context.get_runtime_setting().serialize_precision,
    };
    let mut output_bytes = Vec::new();
    encode_value(
        native_context,
        &mut encode_state,
        &encoded_value,
        option_flags,
        &mut output_bytes,
    )?;
    let error_code = encode_state.error_code;
    if option_flags & JSON_THROW_ON_ERROR == 0 || option_flags & JSON_PARTIAL_OUTPUT_ON_ERROR != 0 {
        native_context
            .get_extension_state()
            .get_state::<JsonState>()
            .last_error = error_code;
        if error_code != 0 && option_flags & JSON_PARTIAL_OUTPUT_ON_ERROR == 0 {
            return Ok(PhpValue::Bool(false));
        }
    } else if error_code != 0 {
        finish_operation(native_context, error_code, option_flags)?;
    }
    Ok(make_string_value(&output_bytes))
}

fn append_pretty_byte(option_flags: i64, output_bytes: &mut Vec<u8>, pretty_byte: u8) {
    if option_flags & JSON_PRETTY_PRINT != 0 {
        output_bytes.push(pretty_byte);
    }
}

fn append_pretty_indent(encode_state: &EncodeState, option_flags: i64, output_bytes: &mut Vec<u8>) {
    if option_flags & JSON_PRETTY_PRINT != 0 {
        for _ in 0..encode_state.current_depth {
            output_bytes.extend_from_slice(b"    ");
        }
    }
}

fn append_partial_null(option_flags: i64, output_bytes: &mut Vec<u8>) {
    if option_flags & JSON_PARTIAL_OUTPUT_ON_ERROR != 0 {
        output_bytes.extend_from_slice(b"null");
    }
}

/// php-src's `php_json_encode_zval()`; `Ok(false)` is its `FAILURE`.
fn encode_value(
    native_context: &mut dyn NativeContext,
    encode_state: &mut EncodeState,
    encoded_value: &PhpValue,
    option_flags: i64,
    output_bytes: &mut Vec<u8>,
) -> Result<bool, NativeError> {
    match encoded_value {
        PhpValue::Null | PhpValue::Uninitialized => output_bytes.extend_from_slice(b"null"),
        PhpValue::Resource(_) => {
            encode_state.error_code = ERROR_UNSUPPORTED_TYPE;
            if option_flags & JSON_PARTIAL_OUTPUT_ON_ERROR != 0 {
                output_bytes.extend_from_slice(b"null");
            }
            return Ok(false);
        }
        PhpValue::Bool(bool_value) => {
            output_bytes.extend_from_slice(if *bool_value { b"true" } else { b"false" })
        }
        PhpValue::Int(int_value) => {
            output_bytes.extend_from_slice(int_value.to_string().as_bytes())
        }
        PhpValue::Float(float_value) => {
            if float_value.is_finite() {
                encode_float(encode_state, *float_value, option_flags, output_bytes);
            } else {
                encode_state.error_code = ERROR_INF_OR_NAN;
                output_bytes.push(b'0');
            }
        }
        PhpValue::String(string_value) => {
            return Ok(encode_string(
                encode_state,
                string_value.get_byte_slice(),
                option_flags,
                output_bytes,
            ));
        }
        PhpValue::Reference(php_reference) => {
            return encode_value(
                native_context,
                encode_state,
                &php_reference.get_value(),
                option_flags,
                output_bytes,
            );
        }
        PhpValue::Array(_) => {
            return encode_container(
                native_context,
                encode_state,
                encoded_value,
                option_flags,
                output_bytes,
            );
        }
        PhpValue::Object(object_handle) => {
            if native_context.is_instance_of(object_handle, "JsonSerializable") {
                return encode_serializable_object(
                    native_context,
                    encode_state,
                    object_handle,
                    option_flags,
                    output_bytes,
                );
            }
            if object_handle.is_uncomparable() {
                // An enum: its value, if it has one.
                return match object_handle.read_property(&PhpString::from("value")) {
                    Some(case_value) => encode_value(
                        native_context,
                        encode_state,
                        &case_value,
                        option_flags,
                        output_bytes,
                    ),
                    None => {
                        encode_state.error_code = ERROR_NON_BACKED_ENUM;
                        output_bytes.push(b'0');
                        Ok(false)
                    }
                };
            }
            return encode_container(
                native_context,
                encode_state,
                encoded_value,
                option_flags,
                output_bytes,
            );
        }
    }
    Ok(true)
}

fn encode_float(
    encode_state: &EncodeState,
    float_value: f64,
    option_flags: i64,
    output_bytes: &mut Vec<u8>,
) {
    let mut float_text =
        format_float(float_value, encode_state.serialize_precision).replace('E', "e");
    if option_flags & JSON_PRESERVE_ZERO_FRACTION != 0 && !float_text.contains('.') {
        float_text.push_str(".0");
    }
    output_bytes.extend_from_slice(float_text.as_bytes());
}

fn read_guard_state(native_context: &mut dyn NativeContext) -> &mut JsonGuardState {
    native_context
        .get_extension_state()
        .get_state::<JsonGuardState>()
}

fn remove_guard_item(guard_items: &mut Vec<u32>, object_id: u32) {
    if let Some(item_index) = guard_items
        .iter()
        .rposition(|guard_item| *guard_item == object_id)
    {
        guard_items.remove(item_index);
    }
}

/// php-src's `php_json_encode_serializable_object()`.
fn encode_serializable_object(
    native_context: &mut dyn NativeContext,
    encode_state: &mut EncodeState,
    object_handle: &ObjectHandle,
    option_flags: i64,
    output_bytes: &mut Vec<u8>,
) -> Result<bool, NativeError> {
    let object_id = object_handle.get_object_id();
    if read_guard_state(native_context)
        .serializing_object_items
        .contains(&object_id)
    {
        encode_state.error_code = ERROR_RECURSION;
        append_partial_null(option_flags, output_bytes);
        return Ok(false);
    }
    read_guard_state(native_context)
        .serializing_object_items
        .push(object_id);
    let serialized_value =
        match native_context.call_method(object_handle, "jsonSerialize", Vec::new()) {
            Ok(serialized_value) => serialized_value,
            Err(native_error) => {
                remove_guard_item(
                    &mut read_guard_state(native_context).serializing_object_items,
                    object_id,
                );
                return Err(native_error);
            }
        };
    if let PhpValue::Object(returned_object) = &serialized_value
        && returned_object.is_same_object(object_handle)
    {
        // `return $this;` encodes the object's properties.
        remove_guard_item(
            &mut read_guard_state(native_context).serializing_object_items,
            object_id,
        );
        return encode_container(
            native_context,
            encode_state,
            &serialized_value,
            option_flags,
            output_bytes,
        );
    }
    let encode_result = encode_value(
        native_context,
        encode_state,
        &serialized_value,
        option_flags,
        output_bytes,
    );
    remove_guard_item(
        &mut read_guard_state(native_context).serializing_object_items,
        object_id,
    );
    encode_result
}

/// The entries an array or object encodes: an array's entries, or an
/// object's public properties.
fn collect_container_entries(
    native_context: &mut dyn NativeContext,
    container_value: &PhpValue,
) -> Result<Vec<(ArrayKey, PhpValue)>, NativeError> {
    Ok(match container_value {
        PhpValue::Array(array_value) => array_value
            .iterate_entry_items()
            .map(|(array_key, element_value)| (array_key, element_value.clone()))
            .collect(),
        PhpValue::Object(object_handle) => native_context
            .read_shown_properties(object_handle)?
            .iterate_entry_items()
            .filter(|(property_key, property_value)| {
                !matches!(property_value, PhpValue::Uninitialized)
                    && !matches!(property_key, ArrayKey::String(string_key) if string_key.get_byte_slice().first() == Some(&0))
            })
            .map(|(property_key, property_value)| (property_key, property_value.clone()))
            .collect(),
        _ => Vec::new(),
    })
}

/// php-src's `php_json_encode_array()`, for arrays and objects.
fn encode_container(
    native_context: &mut dyn NativeContext,
    encode_state: &mut EncodeState,
    container_value: &PhpValue,
    option_flags: i64,
    output_bytes: &mut Vec<u8>,
) -> Result<bool, NativeError> {
    if check_stack_limit(native_context).is_some() {
        encode_state.error_code = ERROR_DEPTH;
        append_partial_null(option_flags, output_bytes);
        return Ok(false);
    }
    let (is_object_output, array_storage_id, object_id) = match container_value {
        PhpValue::Array(array_value) => {
            let is_list = array_value.iterate_entry_items().enumerate().all(
                |(expected_index, (array_key, _))| {
                    array_key == ArrayKey::Int(expected_index as i64)
                },
            );
            let storage_id = (!array_value.is_empty()).then(|| array_value.get_storage_id());
            (
                option_flags & JSON_FORCE_OBJECT != 0 || !is_list,
                storage_id,
                None,
            )
        }
        PhpValue::Object(object_handle) => (true, None, Some(object_handle.get_object_id())),
        _ => return Ok(true),
    };
    let is_recursive = match (array_storage_id, object_id) {
        (Some(storage_id), _) => encode_state.protected_array_items.contains(&storage_id),
        (_, Some(object_id)) => read_guard_state(native_context)
            .protected_object_items
            .contains(&object_id),
        _ => false,
    };
    if is_recursive {
        encode_state.error_code = ERROR_RECURSION;
        output_bytes.extend_from_slice(b"null");
        return Ok(false);
    }
    if let Some(storage_id) = array_storage_id {
        encode_state.protected_array_items.push(storage_id);
    }
    if let Some(object_id) = object_id {
        read_guard_state(native_context)
            .protected_object_items
            .push(object_id);
    }
    let body_result = encode_container_body(
        native_context,
        encode_state,
        container_value,
        is_object_output,
        option_flags,
        output_bytes,
    );
    if let Some(storage_id) = array_storage_id
        && let Some(item_index) = encode_state
            .protected_array_items
            .iter()
            .rposition(|protected_item| *protected_item == storage_id)
    {
        encode_state.protected_array_items.remove(item_index);
    }
    if let Some(object_id) = object_id {
        remove_guard_item(
            &mut read_guard_state(native_context).protected_object_items,
            object_id,
        );
    }
    body_result
}

fn encode_container_body(
    native_context: &mut dyn NativeContext,
    encode_state: &mut EncodeState,
    container_value: &PhpValue,
    is_object_output: bool,
    option_flags: i64,
    output_bytes: &mut Vec<u8>,
) -> Result<bool, NativeError> {
    let is_partial = option_flags & JSON_PARTIAL_OUTPUT_ON_ERROR != 0;
    output_bytes.push(if is_object_output { b'{' } else { b'[' });
    encode_state.current_depth += 1;
    let mut needs_comma = false;
    let container_value = match container_value {
        PhpValue::Object(object_handle) => {
            PhpValue::Object(native_context.resolve_lazy_object(object_handle)?)
        }
        other_value => other_value.clone(),
    };
    for (entry_key, entry_value) in collect_container_entries(native_context, &container_value)? {
        if needs_comma {
            output_bytes.push(b',');
        } else {
            needs_comma = true;
        }
        append_pretty_byte(option_flags, output_bytes, b'\n');
        append_pretty_indent(encode_state, option_flags, output_bytes);
        if is_object_output {
            match entry_key {
                ArrayKey::String(key_text) => {
                    if !encode_string(
                        encode_state,
                        key_text.get_byte_slice(),
                        option_flags & !JSON_NUMERIC_CHECK,
                        output_bytes,
                    ) {
                        if !is_partial {
                            return Ok(false);
                        }
                        output_bytes.truncate(output_bytes.len() - 4);
                        output_bytes.extend_from_slice(b"\"\"");
                    }
                }
                ArrayKey::Int(int_key) => {
                    output_bytes.extend_from_slice(format!("\"{int_key}\"").as_bytes())
                }
            }
            output_bytes.push(b':');
            append_pretty_byte(option_flags, output_bytes, b' ');
        }
        if !encode_value(
            native_context,
            encode_state,
            &entry_value,
            option_flags,
            output_bytes,
        )? && !is_partial
        {
            return Ok(false);
        }
    }
    if encode_state.current_depth > encode_state.maximum_depth {
        encode_state.error_code = ERROR_DEPTH;
        if !is_partial {
            return Ok(false);
        }
    }
    encode_state.current_depth -= 1;
    if needs_comma {
        append_pretty_byte(option_flags, output_bytes, b'\n');
        append_pretty_indent(encode_state, option_flags, output_bytes);
    }
    output_bytes.push(if is_object_output { b'}' } else { b']' });
    Ok(true)
}

fn append_unicode_escape(output_bytes: &mut Vec<u8>, code_unit: u32) {
    output_bytes.extend_from_slice(format!("\\u{code_unit:04x}").as_bytes());
}

/// php-src's `php_json_escape_string()`; `false` on invalid UTF-8.
fn encode_string(
    encode_state: &mut EncodeState,
    string_bytes: &[u8],
    option_flags: i64,
    output_bytes: &mut Vec<u8>,
) -> bool {
    if string_bytes.is_empty() {
        output_bytes.extend_from_slice(b"\"\"");
        return true;
    }
    if option_flags & JSON_NUMERIC_CHECK != 0
        && let Some(numeric_parse) = parse_numeric_string(string_bytes, false)
    {
        match numeric_parse.numeric_value {
            NumericValue::Int(int_value) => {
                output_bytes.extend_from_slice(int_value.to_string().as_bytes());
                return true;
            }
            NumericValue::Float(float_value) if float_value.is_finite() => {
                encode_float(encode_state, float_value, option_flags, output_bytes);
                return true;
            }
            NumericValue::Float(_) => {}
        }
    }
    let checkpoint_length = output_bytes.len();
    output_bytes.push(b'"');
    let mut scan_index = 0;
    while scan_index < string_bytes.len() {
        let lead_byte = string_bytes[scan_index];
        if lead_byte >= 0x80 {
            match read_utf8_char(string_bytes, scan_index) {
                Err(invalid_length) => {
                    if option_flags & JSON_INVALID_UTF8_IGNORE != 0 {
                    } else if option_flags & JSON_INVALID_UTF8_SUBSTITUTE != 0 {
                        if option_flags & JSON_UNESCAPED_UNICODE != 0 {
                            output_bytes.extend_from_slice("\u{fffd}".as_bytes());
                        } else {
                            output_bytes.extend_from_slice(b"\\ufffd");
                        }
                    } else {
                        output_bytes.truncate(checkpoint_length);
                        encode_state.error_code = ERROR_UTF8;
                        append_partial_null(option_flags, output_bytes);
                        return false;
                    }
                    scan_index += invalid_length;
                }
                Ok((code_point, char_length)) => {
                    if option_flags & JSON_UNESCAPED_UNICODE != 0
                        && (option_flags & JSON_UNESCAPED_LINE_TERMINATORS != 0
                            || !(0x2028..=0x2029).contains(&code_point))
                    {
                        output_bytes
                            .extend_from_slice(&string_bytes[scan_index..scan_index + char_length]);
                    } else if code_point >= 0x10000 {
                        let offset_point = code_point - 0x10000;
                        append_unicode_escape(output_bytes, (offset_point >> 10) | 0xd800);
                        append_unicode_escape(output_bytes, (offset_point & 0x3ff) | 0xdc00);
                    } else {
                        append_unicode_escape(output_bytes, code_point);
                    }
                    scan_index += char_length;
                }
            }
            continue;
        }
        match lead_byte {
            b'"' if option_flags & JSON_HEX_QUOT != 0 => output_bytes.extend_from_slice(b"\\u0022"),
            b'"' => output_bytes.extend_from_slice(b"\\\""),
            b'\\' => output_bytes.extend_from_slice(b"\\\\"),
            b'/' if option_flags & JSON_UNESCAPED_SLASHES == 0 => {
                output_bytes.extend_from_slice(b"\\/")
            }
            0x08 => output_bytes.extend_from_slice(b"\\b"),
            0x0c => output_bytes.extend_from_slice(b"\\f"),
            b'\n' => output_bytes.extend_from_slice(b"\\n"),
            b'\r' => output_bytes.extend_from_slice(b"\\r"),
            b'\t' => output_bytes.extend_from_slice(b"\\t"),
            b'<' if option_flags & JSON_HEX_TAG != 0 => output_bytes.extend_from_slice(b"\\u003C"),
            b'>' if option_flags & JSON_HEX_TAG != 0 => output_bytes.extend_from_slice(b"\\u003E"),
            b'&' if option_flags & JSON_HEX_AMP != 0 => output_bytes.extend_from_slice(b"\\u0026"),
            b'\'' if option_flags & JSON_HEX_APOS != 0 => {
                output_bytes.extend_from_slice(b"\\u0027")
            }
            control_byte if control_byte < 0x20 => {
                append_unicode_escape(output_bytes, u32::from(control_byte))
            }
            other_byte => output_bytes.push(other_byte),
        }
        scan_index += 1;
    }
    output_bytes.push(b'"');
    true
}

/// A token of php-src's JSON scanner (`json_scanner.re`).
enum JsonToken {
    OpenBrace,
    CloseBrace,
    OpenBracket,
    CloseBracket,
    Colon,
    Comma,
    Scalar(PhpValue),
    Text(Vec<u8>),
    EndOfInput,
    /// A scanner error, with its `JSON_ERROR_*` code.
    Failure(i64),
}

/// The scanner: one token at a time, as the parser asks for them.
struct JsonScanner<'source> {
    source_bytes: &'source [u8],
    read_offset: usize,
    option_flags: i64,
}

fn check_hex_digit(source_byte: u8) -> bool {
    source_byte.is_ascii_hexdigit()
}

/// The length of the valid UTF-8 character at the start of `char_bytes`
/// (the scanner's `UTF8` rule), or `None`.
fn measure_scanner_utf8(char_bytes: &[u8]) -> Option<usize> {
    let read_byte = |byte_index: usize| char_bytes.get(byte_index).copied().unwrap_or(0);
    let is_trail = |trail_byte: u8| (0x80..=0xBF).contains(&trail_byte);
    let lead_byte = read_byte(0);
    let (char_length, second_range) = match lead_byte {
        0x00..=0x7F => return Some(1),
        0xC2..=0xDF => (2, 0x80..=0xBF),
        0xE0 => (3, 0xA0..=0xBF),
        0xE1..=0xEC | 0xEE..=0xEF => (3, 0x80..=0xBF),
        0xED => (3, 0x80..=0x9F),
        0xF0 => (4, 0x90..=0xBF),
        0xF1..=0xF3 => (4, 0x80..=0xBF),
        0xF4 => (4, 0x80..=0x8F),
        _ => return None,
    };
    if char_bytes.len() < char_length || !second_range.contains(&read_byte(1)) {
        return None;
    }
    (2..char_length)
        .all(|byte_index| is_trail(read_byte(byte_index)))
        .then_some(char_length)
}

/// The value of four hex digits.
fn parse_hex_unit(hex_bytes: &[u8]) -> u32 {
    hex_bytes.iter().fold(0, |unit_value, hex_byte| {
        unit_value * 16 + (*hex_byte as char).to_digit(16).unwrap_or(0)
    })
}

impl JsonScanner<'_> {
    fn read_byte(&self, byte_offset: usize) -> u8 {
        self.source_bytes
            .get(self.read_offset + byte_offset)
            .copied()
            .unwrap_or(0)
    }

    fn scan_token(&mut self) -> JsonToken {
        loop {
            let Some(&current_byte) = self.source_bytes.get(self.read_offset) else {
                return JsonToken::EndOfInput;
            };
            let simple_token = match current_byte {
                b'{' => Some(JsonToken::OpenBrace),
                b'}' => Some(JsonToken::CloseBrace),
                b'[' => Some(JsonToken::OpenBracket),
                b']' => Some(JsonToken::CloseBracket),
                b':' => Some(JsonToken::Colon),
                b',' => Some(JsonToken::Comma),
                _ => None,
            };
            if let Some(simple_token) = simple_token {
                self.read_offset += 1;
                return simple_token;
            }
            match current_byte {
                b' ' | b'\t' | b'\r' | b'\n' => {
                    self.read_offset += 1;
                    continue;
                }
                b'"' => return self.scan_string(),
                b'-' | b'0'..=b'9' => {
                    if let Some(number_token) = self.scan_number() {
                        return number_token;
                    }
                }
                _ => {}
            }
            let rest_bytes = &self.source_bytes[self.read_offset..];
            for (literal_bytes, literal_value) in [
                (&b"null"[..], PhpValue::Null),
                (b"true", PhpValue::Bool(true)),
                (b"false", PhpValue::Bool(false)),
            ] {
                if rest_bytes.starts_with(literal_bytes) {
                    self.read_offset += literal_bytes.len();
                    return JsonToken::Scalar(literal_value);
                }
            }
            return JsonToken::Failure(if current_byte < 0x20 {
                ERROR_CTRL_CHAR
            } else if measure_scanner_utf8(rest_bytes).is_some() {
                ERROR_SYNTAX
            } else {
                ERROR_UTF8
            });
        }
    }

    /// `INT`, `FLOAT` or `EXP` at the cursor; `None` when no number starts
    /// here (a lone `-`).
    fn scan_number(&mut self) -> Option<JsonToken> {
        let number_start = self.read_offset;
        let mut scan_offset = 0;
        let is_negative = self.read_byte(0) == b'-';
        if is_negative {
            scan_offset += 1;
        }
        match self.read_byte(scan_offset) {
            b'0' => scan_offset += 1,
            b'1'..=b'9' => {
                while self.read_byte(scan_offset).is_ascii_digit() {
                    scan_offset += 1;
                }
            }
            _ => return None,
        }
        let int_length = scan_offset;
        let mut is_float = false;
        if self.read_byte(scan_offset) == b'.' && self.read_byte(scan_offset + 1).is_ascii_digit() {
            is_float = true;
            scan_offset += 1;
            while self.read_byte(scan_offset).is_ascii_digit() {
                scan_offset += 1;
            }
        }
        if matches!(self.read_byte(scan_offset), b'e' | b'E') {
            let mut exponent_offset = scan_offset + 1;
            if matches!(self.read_byte(exponent_offset), b'+' | b'-') {
                exponent_offset += 1;
            }
            if self.read_byte(exponent_offset).is_ascii_digit() {
                is_float = true;
                scan_offset = exponent_offset;
                while self.read_byte(scan_offset).is_ascii_digit() {
                    scan_offset += 1;
                }
            }
        }
        if !is_float {
            scan_offset = int_length;
        }
        self.read_offset += scan_offset;
        let number_bytes = &self.source_bytes[number_start..number_start + scan_offset];
        let number_text = std::str::from_utf8(number_bytes).unwrap_or("0");
        if !is_float {
            let digit_bytes = &number_bytes[usize::from(is_negative)..];
            let is_bigint = match digit_bytes.len().cmp(&19) {
                std::cmp::Ordering::Less => false,
                std::cmp::Ordering::Greater => true,
                std::cmp::Ordering::Equal => {
                    let digit_order = digit_bytes.cmp(b"9223372036854775808".as_slice());
                    !(digit_order.is_lt() || (digit_order.is_eq() && is_negative))
                }
            };
            if !is_bigint {
                return Some(JsonToken::Scalar(PhpValue::Int(
                    number_text.parse::<i64>().unwrap_or(0),
                )));
            }
            if self.option_flags & JSON_BIGINT_AS_STRING != 0 {
                return Some(JsonToken::Text(number_bytes.to_vec()));
            }
        }
        Some(JsonToken::Scalar(PhpValue::Float(
            number_text.parse::<f64>().unwrap_or(0.0),
        )))
    }

    /// A string token; the cursor is on the opening quote.
    fn scan_string(&mut self) -> JsonToken {
        self.read_offset += 1;
        let mut string_bytes = Vec::new();
        loop {
            let current_byte = self.read_byte(0);
            if self.read_offset >= self.source_bytes.len() || current_byte < 0x20 {
                return JsonToken::Failure(ERROR_CTRL_CHAR);
            }
            match current_byte {
                b'"' => {
                    self.read_offset += 1;
                    return JsonToken::Text(string_bytes);
                }
                b'\\' => {
                    let escape_byte = self.read_byte(1);
                    if escape_byte == b'u' {
                        let rest_bytes = &self.source_bytes[self.read_offset..];
                        if rest_bytes.len() < 6
                            || !rest_bytes[2..6]
                                .iter()
                                .all(|hex_byte| check_hex_digit(*hex_byte))
                        {
                            return JsonToken::Failure(ERROR_SYNTAX);
                        }
                        let first_unit = parse_hex_unit(&rest_bytes[2..6]);
                        let code_point = if (0xD800..=0xDBFF).contains(&first_unit) {
                            let is_pair = rest_bytes.len() >= 12
                                && rest_bytes[6] == b'\\'
                                && rest_bytes[7] == b'u'
                                && rest_bytes[8..12]
                                    .iter()
                                    .all(|hex_byte| check_hex_digit(*hex_byte))
                                && (0xDC00..=0xDFFF).contains(&parse_hex_unit(&rest_bytes[8..12]));
                            if !is_pair {
                                return JsonToken::Failure(ERROR_UTF16);
                            }
                            let second_unit = parse_hex_unit(&rest_bytes[8..12]);
                            self.read_offset += 6;
                            0x10000 + ((first_unit & 0x3FF) << 10) + (second_unit & 0x3FF)
                        } else if (0xDC00..=0xDFFF).contains(&first_unit) {
                            return JsonToken::Failure(ERROR_UTF16);
                        } else {
                            first_unit
                        };
                        self.read_offset += 6;
                        let decoded_char = char::from_u32(code_point).unwrap_or('\u{fffd}');
                        let mut char_buffer = [0u8; 4];
                        string_bytes.extend_from_slice(
                            decoded_char.encode_utf8(&mut char_buffer).as_bytes(),
                        );
                        continue;
                    }
                    let escaped_byte = match escape_byte {
                        b'"' | b'\\' | b'/' => escape_byte,
                        b'b' => 0x08,
                        b'f' => 0x0c,
                        b'n' => b'\n',
                        b'r' => b'\r',
                        b't' => b'\t',
                        _ => return JsonToken::Failure(ERROR_SYNTAX),
                    };
                    string_bytes.push(escaped_byte);
                    self.read_offset += 2;
                }
                _ => match measure_scanner_utf8(&self.source_bytes[self.read_offset..]) {
                    Some(char_length) => {
                        string_bytes.extend_from_slice(
                            &self.source_bytes[self.read_offset..self.read_offset + char_length],
                        );
                        self.read_offset += char_length;
                    }
                    None => {
                        if self.option_flags & JSON_INVALID_UTF8_SUBSTITUTE != 0 {
                            string_bytes.extend_from_slice("\u{fffd}".as_bytes());
                        } else if self.option_flags & JSON_INVALID_UTF8_IGNORE == 0 {
                            return JsonToken::Failure(ERROR_UTF8);
                        }
                        self.read_offset += 1;
                    }
                },
            }
        }
    }
}

/// php-src's JSON grammar (`json_parser.y`) over the scanner's tokens.
struct JsonParser<'source> {
    json_scanner: JsonScanner<'source>,
    as_array: bool,
    is_validate: bool,
    maximum_depth: i64,
    nesting_depth: i64,
}

/// A parse error: its `JSON_ERROR_*` code.
type DecodeResult<ValueType> = Result<ValueType, i64>;

impl JsonParser<'_> {
    fn fail_token<ValueType>(json_token: JsonToken) -> DecodeResult<ValueType> {
        match json_token {
            JsonToken::Failure(error_code) => Err(error_code),
            _ => Err(ERROR_SYNTAX),
        }
    }

    /// `start: value EOI`.
    fn parse_document(&mut self, native_context: &mut dyn NativeContext) -> DecodeResult<PhpValue> {
        let first_token = self.json_scanner.scan_token();
        let document_value = self.parse_value(native_context, first_token)?;
        match self.json_scanner.scan_token() {
            JsonToken::EndOfInput => Ok(document_value),
            other_token => Self::fail_token(other_token),
        }
    }

    fn parse_value(
        &mut self,
        native_context: &mut dyn NativeContext,
        json_token: JsonToken,
    ) -> DecodeResult<PhpValue> {
        match json_token {
            JsonToken::OpenBrace => self.parse_object(native_context),
            JsonToken::OpenBracket => self.parse_array(native_context),
            JsonToken::Scalar(scalar_value) => Ok(scalar_value),
            JsonToken::Text(text_bytes) => Ok(make_string_value(&text_bytes)),
            other_token => Self::fail_token(other_token),
        }
    }

    /// `PHP_JSON_DEPTH_INC`.
    fn enter_container(&mut self) -> DecodeResult<()> {
        if self.maximum_depth != 0 && self.nesting_depth >= self.maximum_depth {
            return Err(ERROR_DEPTH);
        }
        if read_remaining_stack().is_some_and(|remaining_size| remaining_size < STACK_RESERVE_SIZE)
        {
            return Err(ERROR_DEPTH);
        }
        self.nesting_depth += 1;
        Ok(())
    }

    fn parse_array(&mut self, native_context: &mut dyn NativeContext) -> DecodeResult<PhpValue> {
        self.enter_container()?;
        let mut value_items = Vec::new();
        let mut json_token = self.json_scanner.scan_token();
        match json_token {
            JsonToken::CloseBracket => {}
            JsonToken::CloseBrace => return Err(ERROR_STATE_MISMATCH),
            _ => loop {
                value_items.push(self.parse_value(native_context, json_token)?);
                check_memory_limit()?;
                match self.json_scanner.scan_token() {
                    JsonToken::Comma => json_token = self.json_scanner.scan_token(),
                    JsonToken::CloseBracket => break,
                    JsonToken::CloseBrace => return Err(ERROR_STATE_MISMATCH),
                    other_token => return Self::fail_token(other_token),
                }
            },
        }
        self.nesting_depth -= 1;
        Ok(PhpValue::Array(PhpArray::create_list(value_items)))
    }

    /// An object; like php-src, the object is made once its first member
    /// is read (so objects inside that member are made first).
    fn parse_object(&mut self, native_context: &mut dyn NativeContext) -> DecodeResult<PhpValue> {
        self.enter_container()?;
        let mut result_array = PhpArray::create_empty();
        let mut result_object: Option<ObjectHandle> = None;
        let mut json_token = self.json_scanner.scan_token();
        match json_token {
            JsonToken::CloseBrace => {}
            JsonToken::CloseBracket => return Err(ERROR_STATE_MISMATCH),
            _ => loop {
                let JsonToken::Text(key_bytes) = json_token else {
                    return Self::fail_token(json_token);
                };
                match self.json_scanner.scan_token() {
                    JsonToken::Colon => {}
                    other_token => return Self::fail_token(other_token),
                }
                let value_token = self.json_scanner.scan_token();
                let element_value = self.parse_value(native_context, value_token)?;
                if self.as_array || self.is_validate {
                    if !self.is_validate {
                        result_array.set_value(
                            ArrayKey::create_from_string(PhpString::from(key_bytes)),
                            element_value,
                        );
                    }
                } else {
                    if result_object.is_none() {
                        result_object = Some(create_plain_object(native_context)?);
                    }
                    if key_bytes.first() == Some(&0) {
                        return Err(ERROR_INVALID_PROPERTY_NAME);
                    }
                    if let Some(result_object) = &result_object {
                        result_object.write_property(PhpString::from(key_bytes), element_value);
                    }
                }
                check_memory_limit()?;
                match self.json_scanner.scan_token() {
                    JsonToken::Comma => json_token = self.json_scanner.scan_token(),
                    JsonToken::CloseBrace => break,
                    JsonToken::CloseBracket => return Err(ERROR_STATE_MISMATCH),
                    other_token => return Self::fail_token(other_token),
                }
            },
        }
        self.nesting_depth -= 1;
        if self.as_array || self.is_validate {
            return Ok(PhpValue::Array(result_array));
        }
        match result_object {
            Some(result_object) => Ok(PhpValue::Object(result_object)),
            None => Ok(PhpValue::Object(create_plain_object(native_context)?)),
        }
    }
}

/// php-src's parser stops when an allocation fails at `memory_limit`
/// (`ZEND_HAS_OOM()`): the engine then reports the fatal error.
fn check_memory_limit() -> DecodeResult<()> {
    if allocation_counter::has_pending_limit_error() {
        return Err(ERROR_MEMORY_LIMIT);
    }
    Ok(())
}

fn create_plain_object(native_context: &mut dyn NativeContext) -> DecodeResult<ObjectHandle> {
    native_context
        .create_bare_object("stdClass")
        .map_err(|_| ERROR_SYNTAX)
}

/// Parses a whole document; `Err` with the error code.
fn decode_document(
    native_context: &mut dyn NativeContext,
    source_bytes: &[u8],
    option_flags: i64,
    maximum_depth: i64,
    is_validate: bool,
) -> DecodeResult<PhpValue> {
    let mut json_parser = JsonParser {
        json_scanner: JsonScanner {
            source_bytes,
            read_offset: 0,
            option_flags,
        },
        as_array: option_flags & JSON_OBJECT_AS_ARRAY != 0,
        is_validate,
        maximum_depth,
        nesting_depth: 1,
    };
    json_parser.parse_document(native_context)
}

fn check_depth_argument(
    native_context: &mut dyn NativeContext,
    maximum_depth: i64,
    argument_number: usize,
) -> Result<(), NativeError> {
    if maximum_depth <= 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            argument_number,
            "depth",
            "must be greater than 0",
        ));
    }
    if maximum_depth > i64::from(i32::MAX) {
        return Err(native_context.create_argument_error(
            "ValueError",
            argument_number,
            "depth",
            "must be less than or equal to 2147483647",
        ));
    }
    Ok(())
}

/// `json_decode(string $json, ?bool $associative = null, int $depth = 512, int $flags = 0): mixed`
fn run_json_decode(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let associative_value = native_context.read_argument(1);
    let maximum_depth = native_context.read_int_argument(2);
    let mut option_flags = native_context.read_int_argument(3);
    finish_operation(native_context, 0, option_flags)?;
    if source_text.is_empty() {
        finish_operation(native_context, ERROR_SYNTAX, option_flags)?;
        return Ok(PhpValue::Null);
    }
    check_depth_argument(native_context, maximum_depth, 3)?;
    match associative_value {
        PhpValue::Bool(true) => option_flags |= JSON_OBJECT_AS_ARRAY,
        PhpValue::Bool(false) => option_flags &= !JSON_OBJECT_AS_ARRAY,
        _ => {}
    }
    match decode_document(
        native_context,
        source_text.get_byte_slice(),
        option_flags,
        maximum_depth,
        false,
    ) {
        Ok(decoded_value) => Ok(decoded_value),
        // The fatal error stops the script; nothing else is reported.
        Err(ERROR_MEMORY_LIMIT) => Ok(PhpValue::Null),
        Err(error_code) => {
            finish_operation(native_context, error_code, option_flags)?;
            Ok(PhpValue::Null)
        }
    }
}

/// `json_validate(string $json, int $depth = 512, int $flags = 0): bool`
fn run_json_validate(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let maximum_depth = native_context.read_int_argument(1);
    let option_flags = native_context.read_int_argument(2);
    if option_flags != 0 && option_flags != JSON_INVALID_UTF8_IGNORE {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "flags",
            "must be a valid flag (allowed flags: JSON_INVALID_UTF8_IGNORE)",
        ));
    }
    if source_text.is_empty() {
        finish_operation(native_context, ERROR_SYNTAX, 0)?;
        return Ok(PhpValue::Bool(false));
    }
    finish_operation(native_context, 0, 0)?;
    check_depth_argument(native_context, maximum_depth, 2)?;
    let error_code = decode_document(
        native_context,
        source_text.get_byte_slice(),
        option_flags,
        maximum_depth,
        true,
    )
    .err()
    .unwrap_or(0);
    if error_code == ERROR_MEMORY_LIMIT {
        return Ok(PhpValue::Bool(false));
    }
    finish_operation(native_context, error_code, 0)?;
    Ok(PhpValue::Bool(error_code == 0))
}
