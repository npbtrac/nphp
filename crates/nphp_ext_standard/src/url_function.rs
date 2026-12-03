//! URL and encoding functions: `urlencode()`, `base64_encode()`,
//! `parse_url()`, `http_build_query()`, `parse_str()`, and the hashes the
//! standard extension has (`md5()`, `sha1()`, `crc32()`).

use md5::Digest;
use nphp_ext_api::nphp_runtime::float_format::format_float;
use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpString,
    PhpValue, make_string_value,
};

use crate::var_function::unmangle_property_key;

/// The deepest `a[b][c]` nesting `parse_str()` reads
/// (`max_input_nesting_level`).
const MAX_INPUT_NESTING_LEVEL: usize = 64;

/// `urlencode()` (`is_raw` false: space becomes `+`) or `rawurlencode()`
/// (RFC 3986).
pub fn encode_url_bytes(source_bytes: &[u8], is_raw: bool) -> Vec<u8> {
    const HEX_DIGIT_ITEMS: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded_bytes = Vec::with_capacity(source_bytes.len() * 3);
    for source_byte in source_bytes {
        match source_byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                encoded_bytes.push(*source_byte)
            }
            b'~' if is_raw => encoded_bytes.push(*source_byte),
            b' ' if !is_raw => encoded_bytes.push(b'+'),
            other_byte => {
                encoded_bytes.push(b'%');
                encoded_bytes.push(HEX_DIGIT_ITEMS[(other_byte >> 4) as usize]);
                encoded_bytes.push(HEX_DIGIT_ITEMS[(other_byte & 15) as usize]);
            }
        }
    }
    encoded_bytes
}

/// `urldecode()` (`+` becomes a space) or `rawurldecode()`.
pub fn decode_url_bytes(source_bytes: &[u8], is_raw: bool) -> Vec<u8> {
    let mut decoded_bytes = Vec::with_capacity(source_bytes.len());
    let mut scan_index = 0;
    while scan_index < source_bytes.len() {
        let current_byte = source_bytes[scan_index];
        if current_byte == b'+' && !is_raw {
            decoded_bytes.push(b' ');
        } else if current_byte == b'%'
            && let (Some(high_digit), Some(low_digit)) = (
                source_bytes
                    .get(scan_index + 1)
                    .and_then(|hex_byte| (*hex_byte as char).to_digit(16)),
                source_bytes
                    .get(scan_index + 2)
                    .and_then(|hex_byte| (*hex_byte as char).to_digit(16)),
            )
        {
            decoded_bytes.push((high_digit * 16 + low_digit) as u8);
            scan_index += 2;
        } else {
            decoded_bytes.push(current_byte);
        }
        scan_index += 1;
    }
    decoded_bytes
}

pub fn run_urlencode(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    Ok(make_string_value(&encode_url_bytes(
        source_text.get_byte_slice(),
        false,
    )))
}

pub fn run_rawurlencode(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    Ok(make_string_value(&encode_url_bytes(
        source_text.get_byte_slice(),
        true,
    )))
}

pub fn run_urldecode(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    Ok(make_string_value(&decode_url_bytes(
        source_text.get_byte_slice(),
        false,
    )))
}

pub fn run_rawurldecode(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    Ok(make_string_value(&decode_url_bytes(
        source_text.get_byte_slice(),
        true,
    )))
}

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn encode_base64_bytes(source_bytes: &[u8]) -> Vec<u8> {
    let mut encoded_bytes = Vec::with_capacity(source_bytes.len().div_ceil(3) * 4);
    for chunk_slice in source_bytes.chunks(3) {
        let combined_value = (u32::from(chunk_slice[0]) << 16)
            | (u32::from(chunk_slice.get(1).copied().unwrap_or(0)) << 8)
            | u32::from(chunk_slice.get(2).copied().unwrap_or(0));
        encoded_bytes.push(BASE64_ALPHABET[(combined_value >> 18) as usize & 63]);
        encoded_bytes.push(BASE64_ALPHABET[(combined_value >> 12) as usize & 63]);
        encoded_bytes.push(if chunk_slice.len() > 1 {
            BASE64_ALPHABET[(combined_value >> 6) as usize & 63]
        } else {
            b'='
        });
        encoded_bytes.push(if chunk_slice.len() > 2 {
            BASE64_ALPHABET[combined_value as usize & 63]
        } else {
            b'='
        });
    }
    encoded_bytes
}

/// php-src's `php_base64_decode_ex()`: invalid characters are skipped
/// unless `is_strict`; `None` for data that can't be decoded.
pub fn decode_base64_bytes(source_bytes: &[u8], is_strict: bool) -> Option<Vec<u8>> {
    let mut decoded_bytes = Vec::with_capacity(source_bytes.len() * 3 / 4);
    let mut accumulated_bits: u32 = 0;
    let mut sextet_count = 0usize;
    let mut padding_count = 0usize;
    for source_byte in source_bytes {
        if *source_byte == b'=' {
            padding_count += 1;
            continue;
        }
        let Some(sextet_value) = BASE64_ALPHABET
            .iter()
            .position(|alphabet_byte| alphabet_byte == source_byte)
        else {
            if !is_strict || source_byte.is_ascii_whitespace() {
                continue;
            }
            return None;
        };
        // Data after padding is an error in strict mode.
        if padding_count > 0 && is_strict {
            return None;
        }
        accumulated_bits = (accumulated_bits << 6) | sextet_value as u32;
        sextet_count += 1;
        if sextet_count.is_multiple_of(4) {
            decoded_bytes.push((accumulated_bits >> 16) as u8);
            decoded_bytes.push((accumulated_bits >> 8) as u8);
            decoded_bytes.push(accumulated_bits as u8);
            accumulated_bits = 0;
        }
    }
    match sextet_count % 4 {
        0 => {}
        1 if is_strict => return None,
        1 => {}
        2 => {
            if is_strict && padding_count > 0 && padding_count != 2 {
                return None;
            }
            decoded_bytes.push((accumulated_bits >> 4) as u8);
        }
        _ => {
            if is_strict && padding_count > 1 {
                return None;
            }
            decoded_bytes.push((accumulated_bits >> 10) as u8);
            decoded_bytes.push((accumulated_bits >> 2) as u8);
        }
    }
    if is_strict && sextet_count.is_multiple_of(4) && padding_count > 0 {
        return None;
    }
    Some(decoded_bytes)
}

pub fn run_base64_encode(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    Ok(make_string_value(&encode_base64_bytes(
        source_text.get_byte_slice(),
    )))
}

pub fn run_base64_decode(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let is_strict = native_context.read_bool_argument(1);
    Ok(
        match decode_base64_bytes(source_text.get_byte_slice(), is_strict) {
            Some(decoded_bytes) => make_string_value(&decoded_bytes),
            None => PhpValue::Bool(false),
        },
    )
}

/// The parts `parse_url()` finds.
#[derive(Default)]
pub struct UrlPartSet {
    pub scheme_part: Option<Vec<u8>>,
    pub host_part: Option<Vec<u8>>,
    pub port_part: Option<u16>,
    pub user_part: Option<Vec<u8>>,
    pub pass_part: Option<Vec<u8>>,
    pub path_part: Option<Vec<u8>>,
    pub query_part: Option<Vec<u8>>,
    pub fragment_part: Option<Vec<u8>>,
}

/// Control characters become `_`, as php-src's
/// `php_replace_controlchars()` does.
fn clean_url_part(part_bytes: &[u8]) -> Vec<u8> {
    part_bytes
        .iter()
        .map(|part_byte| {
            if part_byte.is_ascii_control() {
                b'_'
            } else {
                *part_byte
            }
        })
        .collect()
}

fn find_any_byte(
    source_bytes: &[u8],
    start_index: usize,
    end_index: usize,
    wanted_bytes: &[u8],
) -> usize {
    (start_index..end_index)
        .find(|byte_index| wanted_bytes.contains(&source_bytes[*byte_index]))
        .unwrap_or(end_index)
}

/// php-src's `php_url_parse_ex2()`. `None` for a URL it rejects.
pub fn parse_url_bytes(source_bytes: &[u8]) -> Option<UrlPartSet> {
    let mut url_parts = UrlPartSet::default();
    let url_end = source_bytes.len();
    let mut start_index = 0usize;
    let colon_index = source_bytes
        .iter()
        .position(|source_byte| *source_byte == b':');
    enum NextStep {
        ParsePort(usize),
        ParseHost,
        JustPath,
    }
    let starts_with_slashes = |byte_index: usize| {
        byte_index + 1 < url_end
            && source_bytes[byte_index] == b'/'
            && source_bytes[byte_index + 1] == b'/'
    };
    let mut next_step = match colon_index {
        Some(colon_index) if colon_index != 0 => {
            let is_valid_scheme = source_bytes[..colon_index].iter().all(|scheme_byte| {
                scheme_byte.is_ascii_alphanumeric() || matches!(scheme_byte, b'+' | b'.' | b'-')
            });
            if !is_valid_scheme {
                if colon_index + 1 < url_end
                    && colon_index < find_any_byte(source_bytes, 0, url_end, b"?#")
                {
                    NextStep::ParsePort(colon_index)
                } else if starts_with_slashes(0) {
                    start_index = 2;
                    NextStep::ParseHost
                } else {
                    NextStep::JustPath
                }
            } else if colon_index + 1 == url_end {
                url_parts.scheme_part = Some(clean_url_part(&source_bytes[..colon_index]));
                return Some(url_parts);
            } else if source_bytes[colon_index + 1] != b'/' {
                let mut digit_end = colon_index + 1;
                while digit_end < url_end && source_bytes[digit_end].is_ascii_digit() {
                    digit_end += 1;
                }
                if (digit_end == url_end || source_bytes[digit_end] == b'/')
                    && digit_end - colon_index < 7
                {
                    NextStep::ParsePort(colon_index)
                } else {
                    url_parts.scheme_part = Some(clean_url_part(&source_bytes[..colon_index]));
                    start_index = colon_index + 1;
                    NextStep::JustPath
                }
            } else {
                url_parts.scheme_part = Some(clean_url_part(&source_bytes[..colon_index]));
                if colon_index + 2 < url_end && source_bytes[colon_index + 2] == b'/' {
                    start_index = colon_index + 3;
                    let is_file_scheme = source_bytes[..colon_index].eq_ignore_ascii_case(b"file");
                    if is_file_scheme
                        && colon_index + 3 < url_end
                        && source_bytes[colon_index + 3] == b'/'
                    {
                        if colon_index + 5 < url_end && source_bytes[colon_index + 5] == b':' {
                            start_index = colon_index + 4;
                        }
                        NextStep::JustPath
                    } else {
                        NextStep::ParseHost
                    }
                } else {
                    start_index = colon_index + 1;
                    NextStep::JustPath
                }
            }
        }
        Some(colon_index) => NextStep::ParsePort(colon_index),
        None if starts_with_slashes(0) => {
            start_index = 2;
            NextStep::ParseHost
        }
        None => NextStep::JustPath,
    };
    if let NextStep::ParsePort(colon_index) = next_step {
        let digit_start = colon_index + 1;
        let mut digit_end = digit_start;
        while digit_end < url_end
            && digit_end - digit_start < 6
            && source_bytes[digit_end].is_ascii_digit()
        {
            digit_end += 1;
        }
        let digit_count = digit_end - digit_start;
        next_step = if digit_count > 0
            && digit_count < 6
            && (digit_end == url_end || source_bytes[digit_end] == b'/')
        {
            let port_value: u32 = std::str::from_utf8(&source_bytes[digit_start..digit_end])
                .ok()?
                .parse()
                .ok()?;
            if port_value > 65535 {
                return None;
            }
            url_parts.port_part = Some(port_value as u16);
            if starts_with_slashes(start_index) {
                start_index += 2;
            }
            NextStep::ParseHost
        } else if digit_count == 0 && digit_end == url_end {
            return None;
        } else if starts_with_slashes(start_index) {
            start_index += 2;
            NextStep::ParseHost
        } else {
            NextStep::JustPath
        };
    }
    if let NextStep::ParseHost = next_step {
        let host_end = find_any_byte(source_bytes, start_index, url_end, b"/?#");
        if let Some(at_index) = (start_index..host_end)
            .rev()
            .find(|byte_index| source_bytes[*byte_index] == b'@')
        {
            match (start_index..at_index).find(|byte_index| source_bytes[*byte_index] == b':') {
                Some(colon_index) => {
                    url_parts.user_part =
                        Some(clean_url_part(&source_bytes[start_index..colon_index]));
                    url_parts.pass_part =
                        Some(clean_url_part(&source_bytes[colon_index + 1..at_index]));
                }
                None => {
                    url_parts.user_part = Some(clean_url_part(&source_bytes[start_index..at_index]))
                }
            }
            start_index = at_index + 1;
        }
        let is_ipv6 = start_index < url_end
            && source_bytes[start_index] == b'['
            && host_end > 0
            && source_bytes[host_end - 1] == b']';
        let port_colon = if is_ipv6 {
            None
        } else {
            (start_index..host_end)
                .rev()
                .find(|byte_index| source_bytes[*byte_index] == b':')
        };
        let mut name_end = host_end;
        if let Some(port_colon) = port_colon {
            if url_parts.port_part.is_none() {
                let port_digits = &source_bytes[port_colon + 1..host_end];
                if port_digits.len() > 5 {
                    return None;
                }
                if !port_digits.is_empty() {
                    let digit_length = port_digits
                        .iter()
                        .take_while(|digit_byte| digit_byte.is_ascii_digit())
                        .count();
                    if digit_length == 0 {
                        return None;
                    }
                    let port_value: u32 = std::str::from_utf8(&port_digits[..digit_length])
                        .ok()?
                        .parse()
                        .ok()?;
                    if port_value > 65535 {
                        return None;
                    }
                    url_parts.port_part = Some(port_value as u16);
                }
            }
            name_end = port_colon;
        }
        if name_end <= start_index {
            return None;
        }
        url_parts.host_part = Some(clean_url_part(&source_bytes[start_index..name_end]));
        if host_end == url_end {
            return Some(url_parts);
        }
        start_index = host_end;
    }
    let mut path_end = url_end;
    if let Some(hash_index) =
        (start_index..path_end).find(|byte_index| source_bytes[*byte_index] == b'#')
    {
        url_parts.fragment_part = Some(clean_url_part(&source_bytes[hash_index + 1..path_end]));
        path_end = hash_index;
    }
    if let Some(question_index) =
        (start_index..path_end).find(|byte_index| source_bytes[*byte_index] == b'?')
    {
        url_parts.query_part = Some(clean_url_part(&source_bytes[question_index + 1..path_end]));
        path_end = question_index;
    }
    if start_index < path_end || start_index == url_end {
        url_parts.path_part = Some(clean_url_part(&source_bytes[start_index..path_end]));
    }
    Some(url_parts)
}

/// `parse_url(string $url, int $component = -1): int|string|array|null|false`
pub fn run_parse_url(native_context: &mut dyn NativeContext) -> NativeResult {
    let url_text = native_context.read_string_argument(0);
    let url_component = native_context.read_int_argument(1);
    if !(-1..=7).contains(&url_component) {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "component",
            &format!("must be a valid URL component identifier, {url_component} given"),
        ));
    }
    let Some(url_parts) = parse_url_bytes(url_text.get_byte_slice()) else {
        return Ok(PhpValue::Bool(false));
    };
    let make_part = |part_bytes: &Option<Vec<u8>>| {
        part_bytes
            .as_ref()
            .map_or(PhpValue::Null, |part_bytes| make_string_value(part_bytes))
    };
    Ok(match url_component {
        0 => make_part(&url_parts.scheme_part),
        1 => make_part(&url_parts.host_part),
        2 => url_parts.port_part.map_or(PhpValue::Null, |port_value| {
            PhpValue::Int(i64::from(port_value))
        }),
        3 => make_part(&url_parts.user_part),
        4 => make_part(&url_parts.pass_part),
        5 => make_part(&url_parts.path_part),
        6 => make_part(&url_parts.query_part),
        7 => make_part(&url_parts.fragment_part),
        _ => {
            let mut result_array = PhpArray::create_empty();
            let mut add_part = |part_name: &str, part_value: PhpValue| {
                result_array.set_value(ArrayKey::String(PhpString::from(part_name)), part_value);
            };
            for (part_name, part_bytes) in [
                ("scheme", &url_parts.scheme_part),
                ("host", &url_parts.host_part),
            ] {
                if let Some(part_bytes) = part_bytes {
                    add_part(part_name, make_string_value(part_bytes));
                }
            }
            if let Some(port_value) = url_parts.port_part {
                add_part("port", PhpValue::Int(i64::from(port_value)));
            }
            for (part_name, part_bytes) in [
                ("user", &url_parts.user_part),
                ("pass", &url_parts.pass_part),
                ("path", &url_parts.path_part),
                ("query", &url_parts.query_part),
                ("fragment", &url_parts.fragment_part),
            ] {
                if let Some(part_bytes) = part_bytes {
                    add_part(part_name, make_string_value(part_bytes));
                }
            }
            PhpValue::Array(result_array)
        }
    })
}

/// `http_build_query(array|object $data, string $numeric_prefix = "", ?string $arg_separator = null, int $encoding_type = PHP_QUERY_RFC1738): string`
pub fn run_http_build_query(native_context: &mut dyn NativeContext) -> NativeResult {
    let data_value = native_context.read_argument(0);
    let numeric_prefix = native_context.read_string_argument(1);
    let separator_bytes = native_context
        .read_optional_string_argument(2)
        .filter(|separator_text| !separator_text.is_empty())
        .map_or_else(
            || {
                native_context
                    .read_ini_value("arg_separator.output")
                    .filter(|separator_text| !separator_text.is_empty())
                    .map_or_else(
                        || b"&".to_vec(),
                        |separator_text| separator_text.get_byte_slice().to_vec(),
                    )
            },
            |separator_text| separator_text.get_byte_slice().to_vec(),
        );
    let is_raw = native_context.read_int_argument(3) == 2;
    let (data_table, is_object) = match data_value {
        PhpValue::Array(data_array) => (data_array, false),
        PhpValue::Object(object_handle) => (object_handle.get_property_table(), true),
        _ => return Ok(make_string_value(b"")),
    };
    let mut query_bytes = Vec::new();
    let mut visiting_items = Vec::new();
    append_query_pairs(
        native_context,
        &mut QueryBuild {
            query_bytes: &mut query_bytes,
            separator_bytes: &separator_bytes,
            is_raw,
        },
        &data_table,
        is_object,
        Some(numeric_prefix.get_byte_slice()),
        None,
        &mut visiting_items,
    )?;
    Ok(make_string_value(&query_bytes))
}

struct QueryBuild<'build> {
    query_bytes: &'build mut Vec<u8>,
    separator_bytes: &'build [u8],
    is_raw: bool,
}

fn append_query_pairs(
    native_context: &mut dyn NativeContext,
    query_build: &mut QueryBuild<'_>,
    data_table: &PhpArray,
    is_object: bool,
    numeric_prefix: Option<&[u8]>,
    key_prefix: Option<&[u8]>,
    visiting_items: &mut Vec<usize>,
) -> Result<(), NativeError> {
    if visiting_items.contains(&data_table.get_storage_id()) {
        return Ok(());
    }
    visiting_items.push(data_table.get_storage_id());
    for (array_key, element_value) in data_table.iterate_entry_items() {
        let property_name: Option<Vec<u8>> = match &array_key {
            ArrayKey::String(string_key) => {
                let key_bytes = string_key.get_byte_slice();
                if is_object && key_bytes.first() == Some(&0) {
                    // Only public properties.
                    continue;
                }
                Some(unmangle_property_key(key_bytes).0.to_vec())
            }
            ArrayKey::Int(_) => None,
        };
        let element_value = element_value.resolve_reference();
        if matches!(element_value, PhpValue::Uninitialized) {
            continue;
        }
        let is_nested = match &element_value {
            PhpValue::Array(_) => true,
            PhpValue::Object(object_handle) => !object_handle.is_uncomparable(),
            _ => false,
        };
        if is_nested {
            let key_text: Vec<u8> = match (&property_name, &array_key) {
                (Some(property_name), _) => encode_url_bytes(property_name, query_build.is_raw),
                (None, ArrayKey::Int(int_key)) => int_key.to_string().into_bytes(),
                _ => Vec::new(),
            };
            let mut new_prefix = Vec::new();
            match key_prefix {
                Some(key_prefix) => {
                    new_prefix.extend_from_slice(key_prefix);
                    if property_name.is_none()
                        && let Some(numeric_prefix) = numeric_prefix
                    {
                        new_prefix.extend_from_slice(numeric_prefix);
                    }
                    new_prefix.extend_from_slice(&key_text);
                    new_prefix.extend_from_slice(b"%5D%5B");
                }
                None => {
                    if property_name.is_none()
                        && let Some(numeric_prefix) = numeric_prefix
                    {
                        new_prefix.extend_from_slice(numeric_prefix);
                    }
                    new_prefix.extend_from_slice(&key_text);
                    new_prefix.extend_from_slice(b"%5B");
                }
            }
            let (nested_table, nested_is_object) = match &element_value {
                PhpValue::Array(nested_array) => (nested_array.clone(), false),
                PhpValue::Object(object_handle) => (object_handle.get_property_table(), true),
                _ => unreachable!("checked above"),
            };
            append_query_pairs(
                native_context,
                query_build,
                &nested_table,
                nested_is_object,
                None,
                Some(&new_prefix),
                visiting_items,
            )?;
            continue;
        }
        let value_bytes = match &element_value {
            PhpValue::Null => continue,
            PhpValue::String(string_value) => {
                encode_url_bytes(string_value.get_byte_slice(), query_build.is_raw)
            }
            PhpValue::Int(int_value) => int_value.to_string().into_bytes(),
            PhpValue::Float(float_value) => encode_url_bytes(
                format_float(*float_value, native_context.get_runtime_setting().precision)
                    .as_bytes(),
                query_build.is_raw,
            ),
            PhpValue::Bool(bool_value) => {
                if *bool_value {
                    b"1".to_vec()
                } else {
                    b"0".to_vec()
                }
            }
            PhpValue::Object(object_handle) => {
                match object_handle.read_property(&PhpString::from("value")) {
                    Some(PhpValue::String(case_value)) => {
                        encode_url_bytes(case_value.get_byte_slice(), query_build.is_raw)
                    }
                    Some(PhpValue::Int(case_value)) => case_value.to_string().into_bytes(),
                    _ => {
                        return Err(NativeError::create_value_error(format!(
                            "Unbacked enum {} cannot be converted to a string",
                            object_handle.get_display_class_name()
                        )));
                    }
                }
            }
            _ => continue,
        };
        if !query_build.query_bytes.is_empty() {
            query_build
                .query_bytes
                .extend_from_slice(query_build.separator_bytes);
        }
        if let Some(key_prefix) = key_prefix {
            query_build.query_bytes.extend_from_slice(key_prefix);
        }
        match (&property_name, &array_key) {
            (Some(property_name), _) => query_build
                .query_bytes
                .extend_from_slice(&encode_url_bytes(property_name, query_build.is_raw)),
            (None, ArrayKey::Int(int_key)) => {
                if let Some(numeric_prefix) = numeric_prefix {
                    query_build.query_bytes.extend_from_slice(numeric_prefix);
                }
                query_build
                    .query_bytes
                    .extend_from_slice(int_key.to_string().as_bytes());
            }
            _ => {}
        }
        if key_prefix.is_some() {
            query_build.query_bytes.extend_from_slice(b"%5D");
        }
        query_build.query_bytes.push(b'=');
        query_build.query_bytes.extend_from_slice(&value_bytes);
    }
    visiting_items.pop();
    Ok(())
}

/// `parse_str(string $string, &$result): void`
pub fn run_parse_str(native_context: &mut dyn NativeContext) -> NativeResult {
    let query_text = native_context.read_string_argument(0);
    let mut result_array = PhpArray::create_empty();
    for pair_bytes in query_text
        .get_byte_slice()
        .split(|query_byte| *query_byte == b'&')
    {
        if pair_bytes.is_empty() {
            continue;
        }
        let (name_bytes, value_bytes) = match pair_bytes
            .iter()
            .position(|pair_byte| *pair_byte == b'=')
        {
            Some(equals_index) => (&pair_bytes[..equals_index], &pair_bytes[equals_index + 1..]),
            None => (pair_bytes, &b""[..]),
        };
        let decoded_name = decode_url_bytes(name_bytes, false);
        let decoded_value = decode_url_bytes(value_bytes, false);
        register_query_variable(
            &mut result_array,
            &decoded_name,
            make_string_value(&decoded_value),
        );
    }
    native_context.write_reference_argument(1, PhpValue::Array(result_array));
    Ok(PhpValue::Null)
}

/// php-src's `php_register_variable_ex()`: `a[b][]=1` becomes nested
/// arrays; spaces and dots in the base name become `_`.
pub fn register_query_variable(
    target_array: &mut PhpArray,
    raw_name: &[u8],
    variable_value: PhpValue,
) {
    // The name ends at a NUL byte, as in C.
    let raw_name = &raw_name[..raw_name
        .iter()
        .position(|name_byte| *name_byte == 0)
        .unwrap_or(raw_name.len())];
    let mut name_bytes: Vec<u8> = raw_name
        .iter()
        .copied()
        .skip_while(|name_byte| *name_byte == b' ')
        .collect();
    let mut bracket_index = None;
    for (byte_index, name_byte) in name_bytes.iter_mut().enumerate() {
        if *name_byte == b' ' || *name_byte == b'.' {
            *name_byte = b'_';
        } else if *name_byte == b'[' {
            bracket_index = Some(byte_index);
            break;
        }
    }
    let base_length = bracket_index.unwrap_or(name_bytes.len());
    if base_length == 0 {
        return;
    }
    let mut index_items: Vec<Option<Vec<u8>>> = vec![Some(name_bytes[..base_length].to_vec())];
    if let Some(mut bracket_index) = bracket_index {
        loop {
            if index_items.len() > MAX_INPUT_NESTING_LEVEL {
                return;
            }
            let mut index_start = bracket_index + 1;
            let content_start = index_start;
            if name_bytes
                .get(index_start)
                .is_some_and(|index_byte| index_byte.is_ascii_whitespace())
            {
                index_start += 1;
            }
            if name_bytes.get(index_start) == Some(&b']') {
                index_items.push(None);
                bracket_index = index_start;
            } else {
                match name_bytes[index_start..]
                    .iter()
                    .position(|index_byte| *index_byte == b']')
                {
                    Some(close_offset) => {
                        let close_index = index_start + close_offset;
                        index_items.push(Some(name_bytes[content_start..close_index].to_vec()));
                        bracket_index = close_index;
                    }
                    None => {
                        // Not an index: the `[` and what follows stay in the
                        // name, with ` `, `.` and `[` as `_`.
                        let mut last_name = index_items.pop().flatten().unwrap_or_default();
                        last_name.push(b'_');
                        last_name.extend(name_bytes[content_start..].iter().map(|index_byte| {
                            if matches!(index_byte, b' ' | b'.' | b'[') {
                                b'_'
                            } else {
                                *index_byte
                            }
                        }));
                        index_items.push(Some(last_name));
                        break;
                    }
                }
            }
            if name_bytes.get(bracket_index + 1) == Some(&b'[') {
                bracket_index += 1;
            } else {
                break;
            }
        }
    }
    insert_query_path(target_array, &index_items, variable_value);
}

fn insert_query_path(
    target_array: &mut PhpArray,
    index_items: &[Option<Vec<u8>>],
    variable_value: PhpValue,
) {
    let (first_index, rest_items) = index_items
        .split_first()
        .expect("a name has at least one part");
    if rest_items.is_empty() {
        match first_index {
            Some(index_bytes) => target_array.set_value(
                ArrayKey::create_from_string(PhpString::from(index_bytes.clone())),
                variable_value,
            ),
            None => {
                let _ = target_array.push_value(variable_value);
            }
        }
        return;
    }
    let array_key = match first_index {
        Some(index_bytes) => ArrayKey::create_from_string(PhpString::from(index_bytes.clone())),
        None => {
            let Ok(new_index) = target_array.push_value(PhpValue::Array(PhpArray::create_empty()))
            else {
                return;
            };
            ArrayKey::Int(new_index)
        }
    };
    let mut nested_array = match target_array.get_value(&array_key) {
        Some(PhpValue::Array(nested_array)) => nested_array.clone(),
        _ => PhpArray::create_empty(),
    };
    // Taken out and put back, so the nested array isn't shared.
    target_array.set_value(array_key.clone(), PhpValue::Null);
    insert_query_path(&mut nested_array, rest_items, variable_value);
    target_array.set_value(array_key, PhpValue::Array(nested_array));
}

fn format_hex_digest(digest_bytes: &[u8]) -> String {
    digest_bytes
        .iter()
        .map(|digest_byte| format!("{digest_byte:02x}"))
        .collect()
}

fn make_digest_value(digest_bytes: &[u8], is_binary: bool) -> PhpValue {
    if is_binary {
        make_string_value(digest_bytes)
    } else {
        PhpValue::from(format_hex_digest(digest_bytes).as_str())
    }
}

pub fn run_md5(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let is_binary = native_context.read_bool_argument(1);
    Ok(make_digest_value(
        &md5::Md5::digest(source_text.get_byte_slice()),
        is_binary,
    ))
}

pub fn run_sha1(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let is_binary = native_context.read_bool_argument(1);
    Ok(make_digest_value(
        &sha1::Sha1::digest(source_text.get_byte_slice()),
        is_binary,
    ))
}

/// A file's contents for `md5_file()` and `sha1_file()`, with PHP's
/// warning when it can't be read.
fn read_hashed_file(native_context: &mut dyn NativeContext) -> Option<Vec<u8>> {
    let file_path = native_context.read_string_argument(0);
    match native_context
        .get_file_access()
        .read_file_bytes(std::path::Path::new(&file_path.convert_to_lossy_text()))
    {
        Ok(file_bytes) => {
            nphp_ext_api::php_stream::consume_stream_id();
            Some(file_bytes)
        }
        Err(_) => {
            native_context.report_warning(&format!(
                "{}: Failed to open stream: No such file or directory",
                file_path.convert_to_lossy_text()
            ));
            None
        }
    }
}

pub fn run_md5_file(native_context: &mut dyn NativeContext) -> NativeResult {
    let is_binary = native_context.read_bool_argument(1);
    Ok(match read_hashed_file(native_context) {
        Some(file_bytes) => make_digest_value(&md5::Md5::digest(&file_bytes), is_binary),
        None => PhpValue::Bool(false),
    })
}

pub fn run_sha1_file(native_context: &mut dyn NativeContext) -> NativeResult {
    let is_binary = native_context.read_bool_argument(1);
    Ok(match read_hashed_file(native_context) {
        Some(file_bytes) => make_digest_value(&sha1::Sha1::digest(&file_bytes), is_binary),
        None => PhpValue::Bool(false),
    })
}

pub fn run_crc32(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    Ok(PhpValue::Int(i64::from(crc32fast::hash(
        source_text.get_byte_slice(),
    ))))
}

pub fn run_str_rot13(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    Ok(make_string_value(
        &source_text
            .get_byte_slice()
            .iter()
            .map(|source_byte| match source_byte {
                b'a'..=b'z' => (source_byte - b'a' + 13) % 26 + b'a',
                b'A'..=b'Z' => (source_byte - b'A' + 13) % 26 + b'A',
                other_byte => *other_byte,
            })
            .collect::<Vec<u8>>(),
    ))
}

/// `quoted_printable_encode(string $string): string` (lines of at most 76
/// characters, soft breaks `=\r\n`).
pub fn run_quoted_printable_encode(native_context: &mut dyn NativeContext) -> NativeResult {
    const HEX_DIGIT_ITEMS: &[u8; 16] = b"0123456789ABCDEF";
    let source_text = native_context.read_string_argument(0);
    let source_bytes = source_text.get_byte_slice();
    let mut encoded_bytes = Vec::with_capacity(source_bytes.len() * 3);
    let mut line_length = 0usize;
    let mut scan_index = 0;
    while scan_index < source_bytes.len() {
        let current_byte = source_bytes[scan_index];
        if current_byte == b'\r' && source_bytes.get(scan_index + 1) == Some(&b'\n') {
            encoded_bytes.extend_from_slice(b"\r\n");
            scan_index += 2;
            line_length = 0;
            continue;
        }
        let needs_escape = current_byte.is_ascii_control()
            || current_byte == 0x7F
            || current_byte >= 0x80
            || current_byte == b'='
            || (current_byte == b' ' && source_bytes.get(scan_index + 1) == Some(&b'\r'));
        if needs_escape {
            if line_length + 3 > 75 {
                encoded_bytes.extend_from_slice(b"=\r\n");
                line_length = 0;
            }
            encoded_bytes.push(b'=');
            encoded_bytes.push(HEX_DIGIT_ITEMS[(current_byte >> 4) as usize]);
            encoded_bytes.push(HEX_DIGIT_ITEMS[(current_byte & 15) as usize]);
            line_length += 3;
        } else {
            if line_length + 1 > 75 {
                encoded_bytes.extend_from_slice(b"=\r\n");
                line_length = 0;
            }
            encoded_bytes.push(current_byte);
            line_length += 1;
        }
        scan_index += 1;
    }
    Ok(make_string_value(&encoded_bytes))
}

/// `quoted_printable_decode(string $string): string`
pub fn run_quoted_printable_decode(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let source_bytes = source_text.get_byte_slice();
    let mut decoded_bytes = Vec::with_capacity(source_bytes.len());
    let mut scan_index = 0;
    while scan_index < source_bytes.len() {
        let current_byte = source_bytes[scan_index];
        if current_byte != b'=' {
            decoded_bytes.push(current_byte);
            scan_index += 1;
            continue;
        }
        let hex_pair = (
            source_bytes
                .get(scan_index + 1)
                .and_then(|hex_byte| (*hex_byte as char).to_digit(16)),
            source_bytes
                .get(scan_index + 2)
                .and_then(|hex_byte| (*hex_byte as char).to_digit(16)),
        );
        if let (Some(high_digit), Some(low_digit)) = hex_pair {
            decoded_bytes.push((high_digit * 16 + low_digit) as u8);
            scan_index += 3;
            continue;
        }
        // A soft line break: `=`, optional spaces, then CRLF or LF.
        let mut lookahead_index = scan_index + 1;
        while matches!(source_bytes.get(lookahead_index), Some(b' ' | b'\t')) {
            lookahead_index += 1;
        }
        match source_bytes.get(lookahead_index) {
            Some(b'\r') if source_bytes.get(lookahead_index + 1) == Some(&b'\n') => {
                scan_index = lookahead_index + 2
            }
            Some(b'\n') | Some(b'\r') => scan_index = lookahead_index + 1,
            None => scan_index = lookahead_index,
            _ => {
                decoded_bytes.push(current_byte);
                scan_index += 1;
            }
        }
    }
    Ok(make_string_value(&decoded_bytes))
}
