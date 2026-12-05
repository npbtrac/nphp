//! PHP's `filter` extension: `filter_var()` and friends, with php-src's
//! validation filters (`logical_filters.c`) and sanitizing filters
//! (`sanitizing_filters.c`).
//!
//! The URL and email filters use `parse_url()` and `preg_match()`, so
//! they need the standard and pcre extensions.

use nphp_ext_api::{
    ArrayKey, ExtensionModule, NativeContext, NativeContextShortcut, NativeError, NativeHandler,
    NativeResult, PhpArray, PhpString, PhpValue, check_stack_limit, describe_stack_error,
    make_string_value,
};

/// The `filter` extension.
pub static FILTER_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "filter",
    extension_version: "8.5.13",
    stub_source: include_str!("filter.stub.php"),
    function_items: FILTER_FUNCTION_ITEMS,
    method_items: &[],
    class_items: &[],
    constant_items: None,
    ini_items: &[
        // php-src's `filter.c`: the filter of the request's variables.
        nphp_ext_api::IniEntry {
            setting_name: "filter.default",
            default_value: "unsafe_raw",
            check_value: None,
            setting_deprecation: None,
        },
        nphp_ext_api::IniEntry {
            setting_name: "filter.default_flags",
            default_value: "",
            check_value: None,
            setting_deprecation: None,
        },
    ],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

const FILTER_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("filter_var", run_filter_var),
    ("filter_var_array", run_filter_var_array),
    ("filter_input", run_filter_input),
    ("filter_input_array", run_filter_input_array),
    ("filter_has_var", run_filter_has_var),
    ("filter_list", run_filter_list),
    ("filter_id", run_filter_id),
];

const FILTER_REQUIRE_SCALAR: i64 = 33_554_432;
const FILTER_REQUIRE_ARRAY: i64 = 16_777_216;
const FILTER_FORCE_ARRAY: i64 = 67_108_864;
const FILTER_NULL_ON_FAILURE: i64 = 134_217_728;
const FILTER_THROW_ON_FAILURE: i64 = 268_435_456;
const FILTER_VALIDATE_INT: i64 = 257;
const FILTER_VALIDATE_BOOL: i64 = 258;
const FILTER_VALIDATE_FLOAT: i64 = 259;
const FILTER_VALIDATE_REGEXP: i64 = 272;
const FILTER_VALIDATE_URL: i64 = 273;
const FILTER_VALIDATE_EMAIL: i64 = 274;
const FILTER_VALIDATE_IP: i64 = 275;
const FILTER_VALIDATE_MAC: i64 = 276;
const FILTER_VALIDATE_DOMAIN: i64 = 277;
const FILTER_DEFAULT: i64 = 516;
const FILTER_SANITIZE_STRING: i64 = 513;
const FILTER_SANITIZE_ENCODED: i64 = 514;
const FILTER_SANITIZE_SPECIAL_CHARS: i64 = 515;
const FILTER_SANITIZE_EMAIL: i64 = 517;
const FILTER_SANITIZE_URL: i64 = 518;
const FILTER_SANITIZE_NUMBER_INT: i64 = 519;
const FILTER_SANITIZE_NUMBER_FLOAT: i64 = 520;
const FILTER_SANITIZE_FULL_SPECIAL_CHARS: i64 = 522;
const FILTER_SANITIZE_ADD_SLASHES: i64 = 523;
const FILTER_CALLBACK: i64 = 1024;
const FILTER_FLAG_ALLOW_OCTAL: i64 = 1;
const FILTER_FLAG_ALLOW_HEX: i64 = 2;
const FILTER_FLAG_STRIP_LOW: i64 = 4;
const FILTER_FLAG_STRIP_HIGH: i64 = 8;
const FILTER_FLAG_ENCODE_LOW: i64 = 16;
const FILTER_FLAG_ENCODE_HIGH: i64 = 32;
const FILTER_FLAG_ENCODE_AMP: i64 = 64;
const FILTER_FLAG_NO_ENCODE_QUOTES: i64 = 128;
const FILTER_FLAG_EMPTY_STRING_NULL: i64 = 256;
const FILTER_FLAG_STRIP_BACKTICK: i64 = 512;
const FILTER_FLAG_ALLOW_FRACTION: i64 = 4096;
const FILTER_FLAG_ALLOW_THOUSAND: i64 = 8192;
const FILTER_FLAG_ALLOW_SCIENTIFIC: i64 = 16384;
const FILTER_FLAG_PATH_REQUIRED: i64 = 262_144;
const FILTER_FLAG_QUERY_REQUIRED: i64 = 524_288;
const FILTER_FLAG_IPV4: i64 = 1_048_576;
const FILTER_FLAG_IPV6: i64 = 2_097_152;
const FILTER_FLAG_NO_RES_RANGE: i64 = 4_194_304;
const FILTER_FLAG_NO_PRIV_RANGE: i64 = 8_388_608;
const FILTER_FLAG_GLOBAL_RANGE: i64 = 536_870_912;
const FILTER_FLAG_HOSTNAME: i64 = 1_048_576;
const FILTER_FLAG_EMAIL_UNICODE: i64 = 1_048_576;

/// The filters `filter_list()` names, with their ids.
const FILTER_NAME_ITEMS: &[(&str, i64)] = &[
    ("int", FILTER_VALIDATE_INT),
    ("boolean", FILTER_VALIDATE_BOOL),
    ("bool", FILTER_VALIDATE_BOOL),
    ("float", FILTER_VALIDATE_FLOAT),
    ("validate_regexp", FILTER_VALIDATE_REGEXP),
    ("validate_domain", FILTER_VALIDATE_DOMAIN),
    ("validate_url", FILTER_VALIDATE_URL),
    ("validate_email", FILTER_VALIDATE_EMAIL),
    ("validate_ip", FILTER_VALIDATE_IP),
    ("validate_mac", FILTER_VALIDATE_MAC),
    ("string", FILTER_SANITIZE_STRING),
    ("stripped", FILTER_SANITIZE_STRING),
    ("encoded", FILTER_SANITIZE_ENCODED),
    ("special_chars", FILTER_SANITIZE_SPECIAL_CHARS),
    ("full_special_chars", FILTER_SANITIZE_FULL_SPECIAL_CHARS),
    ("unsafe_raw", FILTER_DEFAULT),
    ("email", FILTER_SANITIZE_EMAIL),
    ("url", FILTER_SANITIZE_URL),
    ("number_int", FILTER_SANITIZE_NUMBER_INT),
    ("number_float", FILTER_SANITIZE_NUMBER_FLOAT),
    ("add_slashes", FILTER_SANITIZE_ADD_SLASHES),
    ("callback", FILTER_CALLBACK),
];

/// The email patterns of php-src's `php_filter_validate_email()`, based on
/// a regex by Michael Rushton (Copyright © Michael Rushton 2009-10,
/// http://squiloople.com/, "Feel free to use and redistribute this code.
/// But please keep this copyright notice.").
const EMAIL_UNICODE_PATTERN: &str = "/^(?!(?:(?:\\x22?\\x5C[\\x00-\\x7E]\\x22?)|(?:\\x22?[^\\x5C\\x22]\\x22?)){255,})(?!(?:(?:\\x22?\\x5C[\\x00-\\x7E]\\x22?)|(?:\\x22?[^\\x5C\\x22]\\x22?)){65,}@)(?:(?:[\\x21\\x23-\\x27\\x2A\\x2B\\x2D\\x2F-\\x39\\x3D\\x3F\\x5E-\\x7E\\pL\\pN]+)|(?:\\x22(?:[\\x01-\\x08\\x0B\\x0C\\x0E-\\x1F\\x21\\x23-\\x5B\\x5D-\\x7F\\pL\\pN]|(?:\\x5C[\\x00-\\x7F]))*\\x22))(?:\\.(?:(?:[\\x21\\x23-\\x27\\x2A\\x2B\\x2D\\x2F-\\x39\\x3D\\x3F\\x5E-\\x7E\\pL\\pN]+)|(?:\\x22(?:[\\x01-\\x08\\x0B\\x0C\\x0E-\\x1F\\x21\\x23-\\x5B\\x5D-\\x7F\\pL\\pN]|(?:\\x5C[\\x00-\\x7F]))*\\x22)))*@(?:(?:(?!.*[^.]{64,})(?:(?:(?:xn--)?[a-z0-9]+(?:-+[a-z0-9]+)*\\.){1,126}){1,}(?:(?:[a-z][a-z0-9]*)|(?:(?:xn--)[a-z0-9]+))(?:-+[a-z0-9]+)*)|(?:\\[(?:(?:IPv6:(?:(?:[a-f0-9]{1,4}(?::[a-f0-9]{1,4}){7})|(?:(?!(?:.*[a-f0-9][:\\]]){7,})(?:[a-f0-9]{1,4}(?::[a-f0-9]{1,4}){0,5})?::(?:[a-f0-9]{1,4}(?::[a-f0-9]{1,4}){0,5})?)))|(?:(?:IPv6:(?:(?:[a-f0-9]{1,4}(?::[a-f0-9]{1,4}){5}:)|(?:(?!(?:.*[a-f0-9]:){5,})(?:[a-f0-9]{1,4}(?::[a-f0-9]{1,4}){0,3})?::(?:[a-f0-9]{1,4}(?::[a-f0-9]{1,4}){0,3}:)?)))?(?:(?:25[0-5])|(?:2[0-4][0-9])|(?:1[0-9]{2})|(?:[1-9]?[0-9]))(?:\\.(?:(?:25[0-5])|(?:2[0-4][0-9])|(?:1[0-9]{2})|(?:[1-9]?[0-9]))){3}))\\]))$/iDu";
const EMAIL_ASCII_PATTERN: &str = "/^(?!(?:(?:\\x22?\\x5C[\\x00-\\x7E]\\x22?)|(?:\\x22?[^\\x5C\\x22]\\x22?)){255,})(?!(?:(?:\\x22?\\x5C[\\x00-\\x7E]\\x22?)|(?:\\x22?[^\\x5C\\x22]\\x22?)){65,}@)(?:(?:[\\x21\\x23-\\x27\\x2A\\x2B\\x2D\\x2F-\\x39\\x3D\\x3F\\x5E-\\x7E]+)|(?:\\x22(?:[\\x01-\\x08\\x0B\\x0C\\x0E-\\x1F\\x21\\x23-\\x5B\\x5D-\\x7F]|(?:\\x5C[\\x00-\\x7F]))*\\x22))(?:\\.(?:(?:[\\x21\\x23-\\x27\\x2A\\x2B\\x2D\\x2F-\\x39\\x3D\\x3F\\x5E-\\x7E]+)|(?:\\x22(?:[\\x01-\\x08\\x0B\\x0C\\x0E-\\x1F\\x21\\x23-\\x5B\\x5D-\\x7F]|(?:\\x5C[\\x00-\\x7F]))*\\x22)))*@(?:(?:(?!.*[^.]{64,})(?:(?:(?:xn--)?[a-z0-9]+(?:-+[a-z0-9]+)*\\.){1,126}){1,}(?:(?:[a-z][a-z0-9]*)|(?:(?:xn--)[a-z0-9]+))(?:-+[a-z0-9]+)*)|(?:\\[(?:(?:IPv6:(?:(?:[a-f0-9]{1,4}(?::[a-f0-9]{1,4}){7})|(?:(?!(?:.*[a-f0-9][:\\]]){7,})(?:[a-f0-9]{1,4}(?::[a-f0-9]{1,4}){0,5})?::(?:[a-f0-9]{1,4}(?::[a-f0-9]{1,4}){0,5})?)))|(?:(?:IPv6:(?:(?:[a-f0-9]{1,4}(?::[a-f0-9]{1,4}){5}:)|(?:(?!(?:.*[a-f0-9]:){5,})(?:[a-f0-9]{1,4}(?::[a-f0-9]{1,4}){0,3})?::(?:[a-f0-9]{1,4}(?::[a-f0-9]{1,4}){0,3}:)?)))?(?:(?:25[0-5])|(?:2[0-4][0-9])|(?:1[0-9]{2})|(?:[1-9]?[0-9]))(?:\\.(?:(?:25[0-5])|(?:2[0-4][0-9])|(?:1[0-9]{2})|(?:[1-9]?[0-9]))){3}))\\]))$/iD";

/// A filter's result: the filtered value, or a failure.
enum FilterOutcome {
    Passed(PhpValue),
    Failed,
}

/// What one filter needs: its flags, options and the function name (for
/// messages).
struct FilterCall<'call> {
    filter_flags: i64,
    option_array: Option<&'call PhpArray>,
    callback_value: Option<&'call PhpValue>,
}

impl FilterCall<'_> {
    fn read_option(&self, option_name: &str) -> Option<PhpValue> {
        self.option_array?
            .get_value(&ArrayKey::String(PhpString::from(option_name)))
            .map(PhpValue::resolve_reference)
    }

    fn read_string_option(&self, option_name: &str) -> Option<Vec<u8>> {
        match self.read_option(option_name) {
            Some(PhpValue::String(option_text)) => Some(option_text.get_byte_slice().to_vec()),
            _ => None,
        }
    }
}

/// PHP's `PHP_FILTER_TRIM_DEFAULT`: spaces, tabs and line ends at both
/// ends.
fn trim_filter_space(source_bytes: &[u8]) -> &[u8] {
    let is_space = |source_byte: &u8| matches!(source_byte, b' ' | b'\t' | b'\r' | 0x0b | b'\n');
    let start_index = source_bytes
        .iter()
        .position(|source_byte| !is_space(source_byte))
        .unwrap_or(source_bytes.len());
    let end_index = source_bytes
        .iter()
        .rposition(|source_byte| !is_space(source_byte))
        .map_or(start_index, |last_index| last_index + 1);
    &source_bytes[start_index..end_index]
}

fn parse_decimal_int(digit_bytes: &[u8]) -> Option<i64> {
    let (is_negative, digit_bytes) = match digit_bytes.first() {
        Some(b'-') => (true, &digit_bytes[1..]),
        Some(b'+') => (false, &digit_bytes[1..]),
        _ => (false, digit_bytes),
    };
    if digit_bytes == b"0" {
        return Some(0);
    }
    if !matches!(digit_bytes.first(), Some(b'1'..=b'9')) || digit_bytes.len() > 19 {
        return None;
    }
    let mut int_value: i64 = 0;
    for digit_byte in digit_bytes {
        if !digit_byte.is_ascii_digit() {
            return None;
        }
        let digit_value = i64::from(digit_byte - b'0');
        int_value = if is_negative {
            int_value.checked_mul(10)?.checked_sub(digit_value)?
        } else {
            int_value.checked_mul(10)?.checked_add(digit_value)?
        };
    }
    Some(int_value)
}

/// php-src's `php_filter_parse_octal()` and `php_filter_parse_hex()`: an
/// unsigned 64-bit value, so `0xFFFFFFFFFFFFFFFF` is -1.
fn parse_radix_int(digit_bytes: &[u8], number_radix: u32) -> Option<i64> {
    let mut int_value: u64 = 0;
    for digit_byte in digit_bytes {
        let digit_value = (*digit_byte as char).to_digit(number_radix)?;
        int_value = int_value
            .checked_mul(u64::from(number_radix))?
            .checked_add(u64::from(digit_value))?;
    }
    Some(int_value as i64)
}

fn validate_int(
    filter_call: &FilterCall<'_>,
    native_context: &mut dyn NativeContext,
    source_bytes: &[u8],
) -> FilterOutcome {
    let trimmed_bytes = trim_filter_space(source_bytes);
    if trimmed_bytes.is_empty() {
        return FilterOutcome::Failed;
    }
    let parsed_value = if trimmed_bytes[0] == b'0' && trimmed_bytes.len() > 1 {
        let rest_bytes = &trimmed_bytes[1..];
        if filter_call.filter_flags & FILTER_FLAG_ALLOW_HEX != 0
            && matches!(rest_bytes[0], b'x' | b'X')
        {
            if rest_bytes.len() == 1 {
                return FilterOutcome::Failed;
            }
            parse_radix_int(&rest_bytes[1..], 16)
        } else if filter_call.filter_flags & FILTER_FLAG_ALLOW_OCTAL != 0 {
            let octal_bytes = if matches!(rest_bytes[0], b'o' | b'O') {
                &rest_bytes[1..]
            } else {
                rest_bytes
            };
            if octal_bytes.is_empty() {
                return FilterOutcome::Failed;
            }
            parse_radix_int(octal_bytes, 8)
        } else {
            None
        }
    } else {
        parse_decimal_int(trimmed_bytes)
    };
    let Some(int_value) = parsed_value else {
        return FilterOutcome::Failed;
    };
    let read_bound = |native_context: &mut dyn NativeContext, option_name: &str| {
        filter_call
            .read_option(option_name)
            .map(|bound_value| native_context.convert_to_int(&bound_value))
    };
    if read_bound(native_context, "min_range").is_some_and(|min_range| int_value < min_range)
        || read_bound(native_context, "max_range").is_some_and(|max_range| int_value > max_range)
    {
        return FilterOutcome::Failed;
    }
    FilterOutcome::Passed(PhpValue::Int(int_value))
}

fn validate_bool(source_bytes: &[u8]) -> Option<bool> {
    let trimmed_bytes = trim_filter_space(source_bytes).to_ascii_lowercase();
    match trimmed_bytes.as_slice() {
        b"" | b"0" | b"no" | b"off" | b"false" => Some(false),
        b"1" | b"on" | b"yes" | b"true" => Some(true),
        _ => None,
    }
}

fn validate_float(
    filter_call: &FilterCall<'_>,
    native_context: &mut dyn NativeContext,
    source_bytes: &[u8],
) -> Result<FilterOutcome, NativeError> {
    let trimmed_bytes = trim_filter_space(source_bytes);
    if trimmed_bytes.is_empty() {
        return Ok(FilterOutcome::Failed);
    }
    let mut decimal_separator = b'.';
    if let Some(decimal_bytes) = filter_call.read_string_option("decimal") {
        if decimal_bytes.len() != 1 {
            return Err(NativeError::create_value_error(format!(
                "{}(): \"decimal\" option must be one character long",
                native_context.get_function_name()
            )));
        }
        decimal_separator = decimal_bytes[0];
    }
    let thousand_separators = match filter_call.read_string_option("thousand") {
        Some(thousand_bytes) if thousand_bytes.is_empty() => {
            return Err(NativeError::create_value_error(format!(
                "{}(): \"thousand\" option must not be empty",
                native_context.get_function_name()
            )));
        }
        Some(thousand_bytes) => thousand_bytes,
        None => b"',.".to_vec(),
    };
    let mut number_bytes = Vec::with_capacity(trimmed_bytes.len());
    let mut scan_index = 0;
    if matches!(trimmed_bytes.first(), Some(b'+' | b'-')) {
        number_bytes.push(trimmed_bytes[0]);
        scan_index += 1;
    }
    let mut is_first_group = true;
    loop {
        let mut digit_count = 0;
        while scan_index < trimmed_bytes.len() && trimmed_bytes[scan_index].is_ascii_digit() {
            digit_count += 1;
            number_bytes.push(trimmed_bytes[scan_index]);
            scan_index += 1;
        }
        let current_byte = trimmed_bytes.get(scan_index).copied();
        if current_byte.is_none()
            || current_byte == Some(decimal_separator)
            || matches!(current_byte, Some(b'e' | b'E'))
        {
            if !is_first_group && digit_count != 3 {
                return Ok(FilterOutcome::Failed);
            }
            if current_byte == Some(decimal_separator) {
                number_bytes.push(b'.');
                scan_index += 1;
                while scan_index < trimmed_bytes.len() && trimmed_bytes[scan_index].is_ascii_digit()
                {
                    number_bytes.push(trimmed_bytes[scan_index]);
                    scan_index += 1;
                }
            }
            if matches!(trimmed_bytes.get(scan_index), Some(b'e' | b'E')) {
                number_bytes.push(trimmed_bytes[scan_index]);
                scan_index += 1;
                if matches!(trimmed_bytes.get(scan_index), Some(b'+' | b'-')) {
                    number_bytes.push(trimmed_bytes[scan_index]);
                    scan_index += 1;
                }
                while scan_index < trimmed_bytes.len() && trimmed_bytes[scan_index].is_ascii_digit()
                {
                    number_bytes.push(trimmed_bytes[scan_index]);
                    scan_index += 1;
                }
            }
            break;
        }
        let current_byte = current_byte.unwrap_or(0);
        if filter_call.filter_flags & FILTER_FLAG_ALLOW_THOUSAND != 0
            && thousand_separators.contains(&current_byte)
        {
            let is_group_valid = if is_first_group {
                (1..=3).contains(&digit_count)
            } else {
                digit_count == 3
            };
            if !is_group_valid {
                return Ok(FilterOutcome::Failed);
            }
            is_first_group = false;
            scan_index += 1;
        } else {
            return Ok(FilterOutcome::Failed);
        }
    }
    if scan_index != trimmed_bytes.len() {
        return Ok(FilterOutcome::Failed);
    }
    let Some(numeric_parse) =
        nphp_ext_api::nphp_runtime::numeric_string::parse_numeric_string(&number_bytes, false)
    else {
        return Ok(FilterOutcome::Failed);
    };
    let float_value = match numeric_parse.numeric_value {
        nphp_ext_api::nphp_runtime::numeric_string::NumericValue::Int(int_value) => {
            int_value as f64
        }
        nphp_ext_api::nphp_runtime::numeric_string::NumericValue::Float(float_value) => {
            if (float_value == 0.0
                && number_bytes.len() > 1
                && number_bytes
                    .iter()
                    .any(|number_byte| (b'1'..=b'9').contains(number_byte)))
                || !float_value.is_finite()
            {
                return Ok(FilterOutcome::Failed);
            }
            float_value
        }
    };
    let read_bound = |native_context: &mut dyn NativeContext, option_name: &str| {
        filter_call
            .read_option(option_name)
            .map(|bound_value| native_context.convert_to_float(&bound_value))
    };
    if read_bound(native_context, "min_range").is_some_and(|min_range| float_value < min_range)
        || read_bound(native_context, "max_range").is_some_and(|max_range| float_value > max_range)
    {
        return Ok(FilterOutcome::Failed);
    }
    Ok(FilterOutcome::Passed(PhpValue::Float(float_value)))
}

/// php-src's `php_filter_validate_domain_ex()`.
fn validate_domain(domain_bytes: &[u8], is_hostname: bool) -> bool {
    let mut domain_bytes = domain_bytes;
    if domain_bytes.last() == Some(&b'.') {
        domain_bytes = &domain_bytes[..domain_bytes.len() - 1];
    }
    if domain_bytes.len() > 253 {
        return false;
    }
    let Some(&first_byte) = domain_bytes.first() else {
        return !is_hostname;
    };
    if first_byte == b'.' || (is_hostname && !first_byte.is_ascii_alphanumeric()) {
        return false;
    }
    let read_byte = |byte_index: usize| domain_bytes.get(byte_index).copied().unwrap_or(0);
    let mut label_length = 1;
    for (byte_index, current_byte) in domain_bytes.iter().enumerate() {
        if *current_byte == b'.' {
            if read_byte(byte_index + 1) == b'.'
                || (is_hostname
                    && (!read_byte(byte_index.wrapping_sub(1)).is_ascii_alphanumeric()
                        || !read_byte(byte_index + 1).is_ascii_alphanumeric()))
            {
                return false;
            }
            label_length = 1;
        } else {
            if label_length > 63
                || (is_hostname
                    && (*current_byte != b'-' || byte_index + 1 == domain_bytes.len())
                    && !current_byte.is_ascii_alphanumeric())
            {
                return false;
            }
            label_length += 1;
        }
    }
    true
}

fn validate_ipv4(address_bytes: &[u8]) -> Option<[u32; 4]> {
    let mut part_items = [0u32; 4];
    let mut part_count = 0;
    let mut scan_index = 0;
    while scan_index < address_bytes.len() {
        if !address_bytes[scan_index].is_ascii_digit() {
            return None;
        }
        let has_leading_zero = address_bytes[scan_index] == b'0';
        let mut digit_count = 1;
        let mut part_value = u32::from(address_bytes[scan_index] - b'0');
        scan_index += 1;
        while scan_index < address_bytes.len() && address_bytes[scan_index].is_ascii_digit() {
            part_value = part_value * 10 + u32::from(address_bytes[scan_index] - b'0');
            scan_index += 1;
            digit_count += 1;
            if part_value > 255 || digit_count > 3 {
                return None;
            }
        }
        if has_leading_zero && (part_value != 0 || digit_count > 1) {
            return None;
        }
        part_items[part_count] = part_value;
        part_count += 1;
        if part_count == 4 {
            return (scan_index == address_bytes.len()).then_some(part_items);
        }
        if scan_index >= address_bytes.len() || address_bytes[scan_index] != b'.' {
            return None;
        }
        scan_index += 1;
    }
    None
}

/// php-src's `_php_filter_validate_ipv6()`; the eight 16-bit blocks.
fn validate_ipv6(address_bytes: &[u8]) -> Option<[u32; 8]> {
    if !address_bytes.contains(&b':') {
        return None;
    }
    let mut block_items = [0i64; 8];
    let mut block_count = 0usize;
    let mut compressed_position: Option<usize> = None;
    let mut address_end = address_bytes.len();
    let mut ipv4_parts = None;
    if let Some(dot_index) = address_bytes
        .iter()
        .position(|address_byte| *address_byte == b'.')
    {
        let mut ipv4_start = dot_index;
        while ipv4_start > 0 && address_bytes[ipv4_start - 1] != b':' {
            ipv4_start -= 1;
        }
        ipv4_parts = Some(validate_ipv4(&address_bytes[ipv4_start..])?);
        address_end = ipv4_start;
        if address_end < 2 {
            return None;
        }
        if address_bytes[ipv4_start - 2] != b':' {
            address_end -= 1;
        }
        block_count = 2;
    }
    let mut scan_index = 0;
    while scan_index < address_end {
        if address_bytes[scan_index] == b':' {
            scan_index += 1;
            if scan_index >= address_end {
                return None;
            }
            if address_bytes[scan_index] == b':' {
                if compressed_position.is_some() {
                    return None;
                }
                if block_count < 8 {
                    block_items[block_count] = -1;
                }
                compressed_position = Some(block_count);
                block_count += 1;
                scan_index += 1;
                if scan_index == address_end {
                    if block_count > 8 {
                        return None;
                    }
                    break;
                }
            } else if scan_index - 1 == 0 {
                return None;
            }
        }
        let mut block_value = 0i64;
        let mut digit_count = 0;
        while scan_index < address_end {
            let Some(digit_value) = (address_bytes[scan_index] as char).to_digit(16) else {
                break;
            };
            block_value = block_value * 16 + i64::from(digit_value);
            digit_count += 1;
            scan_index += 1;
        }
        if block_count < 8 {
            block_items[block_count] = block_value;
        }
        if !(1..=4).contains(&digit_count) {
            return None;
        }
        block_count += 1;
        if block_count > 8 {
            return None;
        }
    }
    let is_valid = (compressed_position.is_some() && block_count <= 8) || block_count == 8;
    if !is_valid {
        return None;
    }
    if let Some(ipv4_parts) = ipv4_parts {
        let mut result_items = [0u32; 8];
        result_items[5] = 0xffff;
        result_items[6] = 256 * ipv4_parts[0] + ipv4_parts[1];
        result_items[7] = 256 * ipv4_parts[2] + ipv4_parts[3];
        return Some(result_items);
    }
    if let Some(compressed_position) = compressed_position {
        let shift_offset = 8 - block_count;
        let mut block_index = 7;
        while block_index > compressed_position + shift_offset {
            block_items[block_index] = block_items[block_index - shift_offset];
            block_index -= 1;
        }
        let zero_end = (compressed_position + shift_offset + 1).min(8);
        if compressed_position < zero_end {
            block_items[compressed_position..zero_end].fill(0);
        }
    }
    Some(block_items.map(|block_value| block_value.max(0) as u32))
}

/// RFC 6890 ranges: (global, reserved, private), or `None` for an
/// ordinary address.
fn classify_ipv4(part_items: &[u32; 4]) -> Option<(bool, bool, bool)> {
    let [first_part, second_part, third_part, _] = *part_items;
    Some(match (first_part, second_part, third_part) {
        (0, _, _) => (false, true, false),
        (10, _, _) => (false, false, true),
        (100, 64..=127, _) => (false, false, false),
        (127, _, _) => (false, true, false),
        (169, 254, _) => (false, true, false),
        (172, 16..=31, _) => (false, false, true),
        (192, 0, 0) | (192, 0, 2) => (false, false, false),
        (192, 88, 99) => (true, false, false),
        (192, 168, _) => (false, false, true),
        (198, 18..=19, _) | (198, 51, 100) | (203, 0, 113) => (false, false, false),
        (240..=255, _, _) => (false, true, false),
        _ => return None,
    })
}

fn classify_ipv6(block_items: &[u32; 8]) -> Option<(bool, bool, bool)> {
    let is_zero_prefix = block_items[..5].iter().all(|block_value| *block_value == 0);
    Some(
        if is_zero_prefix && block_items[5] == 0 && block_items[6] == 0 && block_items[7] <= 1 {
            (false, true, false)
        } else if block_items[0] == 0x0064 && block_items[1] == 0xff9b {
            (true, false, false)
        } else if is_zero_prefix && block_items[5] == 0xffff {
            (false, true, false)
        } else if (block_items[0] == 0x0100
            && block_items[1..4]
                .iter()
                .all(|block_value| *block_value == 0))
            || (block_items[0] == 0x2001 && block_items[1] <= 0x01ff)
            || (block_items[0] == 0x2001 && block_items[1] == 0x0db8)
            || block_items[0] == 0x2002
        {
            (false, false, false)
        } else if (0xfc00..=0xfdff).contains(&block_items[0]) {
            (false, false, true)
        } else if (0xfe80..=0xfebf).contains(&block_items[0]) {
            (false, true, false)
        } else {
            return None;
        },
    )
}

fn validate_ip(filter_flags: i64, address_bytes: &[u8]) -> bool {
    let is_ipv6 = if address_bytes.contains(&b':') {
        true
    } else if address_bytes.contains(&b'.') {
        false
    } else {
        return false;
    };
    let wants_ipv4 = filter_flags & FILTER_FLAG_IPV4 != 0;
    let wants_ipv6 = filter_flags & FILTER_FLAG_IPV6 != 0;
    if !(wants_ipv4 && wants_ipv6) && ((wants_ipv4 && is_ipv6) || (wants_ipv6 && !is_ipv6)) {
        return false;
    }
    let range_flags = if is_ipv6 {
        let Some(block_items) = validate_ipv6(address_bytes) else {
            return false;
        };
        classify_ipv6(&block_items)
    } else {
        let Some(part_items) = validate_ipv4(address_bytes) else {
            return false;
        };
        classify_ipv4(&part_items)
    };
    let Some((is_global, is_reserved, is_private)) = range_flags else {
        return true;
    };
    !((filter_flags & FILTER_FLAG_GLOBAL_RANGE != 0 && !is_global)
        || (filter_flags & FILTER_FLAG_NO_PRIV_RANGE != 0 && is_private)
        || (filter_flags & FILTER_FLAG_NO_RES_RANGE != 0 && is_reserved))
}

fn validate_mac(
    filter_call: &FilterCall<'_>,
    native_context: &mut dyn NativeContext,
    mac_bytes: &[u8],
) -> Result<bool, NativeError> {
    let wanted_separator = filter_call.read_string_option("separator");
    if let Some(separator_bytes) = &wanted_separator
        && separator_bytes.len() != 1
    {
        return Err(NativeError::create_value_error(format!(
            "{}(): \"separator\" option must be one character long",
            native_context.get_function_name()
        )));
    }
    let (token_count, token_length, separator_byte) = match (mac_bytes.len(), mac_bytes.get(2)) {
        (14, _) => (3, 4, b'.'),
        (17, Some(b'-')) => (6, 2, b'-'),
        (17, Some(b':')) => (6, 2, b':'),
        _ => return Ok(false),
    };
    if wanted_separator.is_some_and(|separator_bytes| separator_bytes[0] != separator_byte) {
        return Ok(false);
    }
    for token_index in 0..token_count {
        let token_start = token_index * (token_length + 1);
        if token_index < token_count - 1 && mac_bytes[token_start + token_length] != separator_byte
        {
            return Ok(false);
        }
        if !mac_bytes[token_start..token_start + token_length]
            .iter()
            .all(u8::is_ascii_hexdigit)
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `userinfo` characters RFC 3986 allows (php-src's `is_userinfo_valid()`).
fn check_userinfo(userinfo_bytes: &[u8]) -> bool {
    let mut scan_index = 0;
    while scan_index < userinfo_bytes.len() {
        let current_byte = userinfo_bytes[scan_index];
        if current_byte.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:".contains(&current_byte) {
            scan_index += 1;
        } else if current_byte == b'%'
            && scan_index + 2 < userinfo_bytes.len()
            && userinfo_bytes[scan_index + 1].is_ascii_digit()
            && userinfo_bytes[scan_index + 2].is_ascii_hexdigit()
        {
            scan_index += 3;
        } else {
            return false;
        }
    }
    true
}

/// The bytes RFC 1738 allows in a URL (php-src's `php_filter_url()`).
fn keep_url_bytes(source_bytes: &[u8]) -> Vec<u8> {
    source_bytes
        .iter()
        .copied()
        .filter(|source_byte| {
            source_byte.is_ascii_alphanumeric()
                || b"$-_.+!*'(),{}|\\^~[]`<>#%\";/?:@&=".contains(source_byte)
        })
        .collect()
}

fn validate_url(
    filter_call: &FilterCall<'_>,
    native_context: &mut dyn NativeContext,
    url_bytes: &[u8],
) -> Result<bool, NativeError> {
    if keep_url_bytes(url_bytes).len() != url_bytes.len() {
        return Ok(false);
    }
    let parsed_value = native_context.call_value(
        &PhpValue::from("parse_url"),
        vec![make_string_value(url_bytes)],
    )?;
    let PhpValue::Array(url_parts) = parsed_value else {
        return Ok(false);
    };
    let read_part = |part_name: &str| match url_parts
        .get_value(&ArrayKey::String(PhpString::from(part_name)))
    {
        Some(PhpValue::String(part_text)) => Some(part_text.get_byte_slice().to_vec()),
        _ => None,
    };
    let scheme_part = read_part("scheme");
    let host_part = read_part("host");
    if let Some(scheme_bytes) = &scheme_part
        && (scheme_bytes.eq_ignore_ascii_case(b"http")
            || scheme_bytes.eq_ignore_ascii_case(b"https"))
    {
        let Some(host_bytes) = &host_part else {
            return Ok(false);
        };
        let is_ipv6_host = host_bytes.len() >= 2
            && host_bytes[0] == b'['
            && host_bytes[host_bytes.len() - 1] == b']'
            && validate_ipv6(&host_bytes[1..host_bytes.len() - 1]).is_some();
        if !is_ipv6_host && !validate_domain(host_bytes, true) {
            return Ok(false);
        }
    }
    let Some(scheme_bytes) = scheme_part else {
        return Ok(false);
    };
    if host_part.is_none() && !matches!(scheme_bytes.as_slice(), b"mailto" | b"news" | b"file") {
        return Ok(false);
    }
    if (filter_call.filter_flags & FILTER_FLAG_PATH_REQUIRED != 0 && read_part("path").is_none())
        || (filter_call.filter_flags & FILTER_FLAG_QUERY_REQUIRED != 0
            && read_part("query").is_none())
    {
        return Ok(false);
    }
    if read_part("user").is_some_and(|user_bytes| !check_userinfo(&user_bytes))
        || read_part("pass").is_some_and(|pass_bytes| !check_userinfo(&pass_bytes))
    {
        return Ok(false);
    }
    Ok(true)
}

fn match_pattern(
    native_context: &mut dyn NativeContext,
    pattern_bytes: &[u8],
    subject_bytes: &[u8],
) -> Result<bool, NativeError> {
    let match_value = native_context.call_value(
        &PhpValue::from("preg_match"),
        vec![
            make_string_value(pattern_bytes),
            make_string_value(subject_bytes),
        ],
    )?;
    Ok(matches!(match_value, PhpValue::Int(match_count) if match_count > 0))
}

/// Removes control and high bytes as the strip flags say (php-src's
/// `php_filter_strip()`).
fn strip_bytes(source_bytes: &[u8], filter_flags: i64) -> Vec<u8> {
    source_bytes
        .iter()
        .copied()
        .filter(|source_byte| {
            !((*source_byte >= 127 && filter_flags & FILTER_FLAG_STRIP_HIGH != 0)
                || (*source_byte < 32 && filter_flags & FILTER_FLAG_STRIP_LOW != 0)
                || (*source_byte == b'`' && filter_flags & FILTER_FLAG_STRIP_BACKTICK != 0))
        })
        .collect()
}

/// `&#NN;` for the marked bytes (php-src's `php_filter_encode_html()`).
fn encode_html_bytes(source_bytes: &[u8], encode_mask: &[bool; 256]) -> Vec<u8> {
    let mut result_bytes = Vec::with_capacity(source_bytes.len());
    for source_byte in source_bytes {
        if encode_mask[*source_byte as usize] {
            result_bytes.extend_from_slice(format!("&#{source_byte};").as_bytes());
        } else {
            result_bytes.push(*source_byte);
        }
    }
    result_bytes
}

fn apply_encode_flags(encode_mask: &mut [bool; 256], filter_flags: i64) {
    if filter_flags & FILTER_FLAG_ENCODE_AMP != 0 {
        encode_mask[b'&' as usize] = true;
    }
    if filter_flags & FILTER_FLAG_ENCODE_LOW != 0 {
        encode_mask[..32]
            .iter_mut()
            .for_each(|mask_entry| *mask_entry = true);
    }
    if filter_flags & FILTER_FLAG_ENCODE_HIGH != 0 {
        encode_mask[127..]
            .iter_mut()
            .for_each(|mask_entry| *mask_entry = true);
    }
}

fn keep_allowed_bytes(source_bytes: &[u8], allowed_bytes: &[u8]) -> Vec<u8> {
    source_bytes
        .iter()
        .copied()
        .filter(|source_byte| allowed_bytes.contains(source_byte) || source_byte.is_ascii_digit())
        .collect()
}

/// Runs one filter on a string.
fn apply_filter(
    native_context: &mut dyn NativeContext,
    filter_id: i64,
    filter_call: &FilterCall<'_>,
    source_text: PhpString,
) -> Result<FilterOutcome, NativeError> {
    let source_bytes = source_text.get_byte_slice();
    let filter_flags = filter_call.filter_flags;
    let validated_text = |is_valid: bool| {
        if is_valid {
            FilterOutcome::Passed(PhpValue::String(source_text.clone()))
        } else {
            FilterOutcome::Failed
        }
    };
    Ok(match filter_id {
        FILTER_VALIDATE_INT => validate_int(filter_call, native_context, source_bytes),
        FILTER_VALIDATE_BOOL => match validate_bool(source_bytes) {
            Some(bool_value) => FilterOutcome::Passed(PhpValue::Bool(bool_value)),
            None => FilterOutcome::Failed,
        },
        FILTER_VALIDATE_FLOAT => validate_float(filter_call, native_context, source_bytes)?,
        FILTER_VALIDATE_REGEXP => {
            let Some(pattern_bytes) = filter_call.read_string_option("regexp") else {
                return Err(NativeError::create_value_error(format!(
                    "{}(): \"regexp\" option is missing",
                    native_context.get_function_name()
                )));
            };
            validated_text(match_pattern(native_context, &pattern_bytes, source_bytes)?)
        }
        FILTER_VALIDATE_DOMAIN => validated_text(validate_domain(
            source_bytes,
            filter_flags & FILTER_FLAG_HOSTNAME != 0,
        )),
        FILTER_VALIDATE_URL => {
            validated_text(validate_url(filter_call, native_context, source_bytes)?)
        }
        FILTER_VALIDATE_EMAIL => {
            if source_bytes.len() > 320 {
                FilterOutcome::Failed
            } else {
                let pattern_text = if filter_flags & FILTER_FLAG_EMAIL_UNICODE != 0 {
                    EMAIL_UNICODE_PATTERN
                } else {
                    EMAIL_ASCII_PATTERN
                };
                validated_text(match_pattern(
                    native_context,
                    pattern_text.as_bytes(),
                    source_bytes,
                )?)
            }
        }
        FILTER_VALIDATE_IP => validated_text(validate_ip(filter_flags, source_bytes)),
        FILTER_VALIDATE_MAC => {
            validated_text(validate_mac(filter_call, native_context, source_bytes)?)
        }
        FILTER_SANITIZE_STRING => {
            let mut encode_mask = [false; 256];
            if filter_flags & FILTER_FLAG_NO_ENCODE_QUOTES == 0 {
                encode_mask[b'\'' as usize] = true;
                encode_mask[b'"' as usize] = true;
            }
            apply_encode_flags(&mut encode_mask, filter_flags);
            let encoded_bytes =
                encode_html_bytes(&strip_bytes(source_bytes, filter_flags), &encode_mask);
            let stripped_bytes = nphp_ext_standard::strip_tag_bytes(&encoded_bytes, None, true);
            if stripped_bytes.is_empty() && filter_flags & FILTER_FLAG_EMPTY_STRING_NULL != 0 {
                FilterOutcome::Passed(PhpValue::Null)
            } else {
                FilterOutcome::Passed(make_string_value(&stripped_bytes))
            }
        }
        FILTER_SANITIZE_ENCODED => {
            let stripped_bytes = strip_bytes(source_bytes, filter_flags);
            let mut encoded_bytes = Vec::with_capacity(stripped_bytes.len() * 3);
            for source_byte in stripped_bytes {
                if source_byte.is_ascii_alphanumeric() || b"-._".contains(&source_byte) {
                    encoded_bytes.push(source_byte);
                } else {
                    encoded_bytes.extend_from_slice(format!("%{source_byte:02X}").as_bytes());
                }
            }
            FilterOutcome::Passed(make_string_value(&encoded_bytes))
        }
        FILTER_SANITIZE_SPECIAL_CHARS => {
            let mut encode_mask = [false; 256];
            for special_byte in [b'\'', b'"', b'<', b'>', b'&', 0] {
                encode_mask[special_byte as usize] = true;
            }
            encode_mask[..32]
                .iter_mut()
                .for_each(|mask_entry| *mask_entry = true);
            if filter_flags & FILTER_FLAG_ENCODE_HIGH != 0 {
                encode_mask[127..]
                    .iter_mut()
                    .for_each(|mask_entry| *mask_entry = true);
            }
            FilterOutcome::Passed(make_string_value(&encode_html_bytes(
                &strip_bytes(source_bytes, filter_flags),
                &encode_mask,
            )))
        }
        FILTER_SANITIZE_FULL_SPECIAL_CHARS => {
            let quote_flags = if filter_flags & FILTER_FLAG_NO_ENCODE_QUOTES == 0 {
                3
            } else {
                0
            };
            let encoded_value = native_context.call_value(
                &PhpValue::from("htmlentities"),
                vec![
                    PhpValue::String(source_text.clone()),
                    PhpValue::Int(quote_flags),
                    PhpValue::Null,
                    PhpValue::Bool(false),
                ],
            )?;
            FilterOutcome::Passed(encoded_value)
        }
        FILTER_SANITIZE_EMAIL => FilterOutcome::Passed(make_string_value(
            &source_bytes
                .iter()
                .copied()
                .filter(|source_byte| {
                    source_byte.is_ascii_alphanumeric()
                        || b"!#$%&'*+-=?^_`{|}~@.[]".contains(source_byte)
                })
                .collect::<Vec<u8>>(),
        )),
        FILTER_SANITIZE_URL => {
            FilterOutcome::Passed(make_string_value(&keep_url_bytes(source_bytes)))
        }
        FILTER_SANITIZE_NUMBER_INT => {
            FilterOutcome::Passed(make_string_value(&keep_allowed_bytes(source_bytes, b"+-")))
        }
        FILTER_SANITIZE_NUMBER_FLOAT => {
            let mut allowed_bytes = b"+-".to_vec();
            if filter_flags & FILTER_FLAG_ALLOW_FRACTION != 0 {
                allowed_bytes.push(b'.');
            }
            if filter_flags & FILTER_FLAG_ALLOW_THOUSAND != 0 {
                allowed_bytes.push(b',');
            }
            if filter_flags & FILTER_FLAG_ALLOW_SCIENTIFIC != 0 {
                allowed_bytes.extend_from_slice(b"eE");
            }
            FilterOutcome::Passed(make_string_value(&keep_allowed_bytes(
                source_bytes,
                &allowed_bytes,
            )))
        }
        FILTER_SANITIZE_ADD_SLASHES => FilterOutcome::Passed(native_context.call_value(
            &PhpValue::from("addslashes"),
            vec![PhpValue::String(source_text.clone())],
        )?),
        FILTER_CALLBACK => {
            let Some(callback_value) = filter_call
                .callback_value
                .filter(|callback_value| native_context.check_callable(callback_value))
            else {
                return Err(NativeError::create_type_error(format!(
                    "{}(): Option must be a valid callback",
                    native_context.get_function_name()
                )));
            };
            FilterOutcome::Passed(
                native_context
                    .call_value(callback_value, vec![PhpValue::String(source_text.clone())])?,
            )
        }
        _ => {
            // FILTER_UNSAFE_RAW (the default).
            if filter_flags != 0 && !source_bytes.is_empty() {
                let mut encode_mask = [false; 256];
                apply_encode_flags(&mut encode_mask, filter_flags);
                FilterOutcome::Passed(make_string_value(&encode_html_bytes(
                    &strip_bytes(source_bytes, filter_flags),
                    &encode_mask,
                )))
            } else if filter_flags & FILTER_FLAG_EMPTY_STRING_NULL != 0 && source_bytes.is_empty() {
                FilterOutcome::Passed(PhpValue::Null)
            } else {
                FilterOutcome::Passed(PhpValue::String(source_text.clone()))
            }
        }
    })
}

fn find_filter_name(filter_id: i64) -> &'static str {
    FILTER_NAME_ITEMS
        .iter()
        .find(|(_, item_id)| *item_id == filter_id)
        .map_or("unsafe_raw", |(filter_name, _)| filter_name)
}

/// php-src's `PHP_FILTER_ID_EXISTS()`.
fn check_filter_id(filter_id: i64) -> bool {
    FILTER_NAME_ITEMS
        .iter()
        .any(|(_, item_id)| *item_id == filter_id)
}

fn throw_filter_failure(failure_message: String) -> NativeError {
    NativeError::create_throw("Filter\\FilterFailedException", failure_message)
}

/// php-src's `php_zval_filter()`: one scalar through one filter (an
/// unknown id is the default filter), then the `default` option when the
/// result is the failure value.
fn filter_scalar(
    native_context: &mut dyn NativeContext,
    filter_id: i64,
    filter_call: &FilterCall<'_>,
    scalar_value: PhpValue,
) -> NativeResult {
    let filter_id = if check_filter_id(filter_id) {
        filter_id
    } else {
        FILTER_DEFAULT
    };
    let filter_flags = filter_call.filter_flags;
    let is_null_on_failure = filter_flags & FILTER_NULL_ON_FAILURE != 0;
    let failure_value = if is_null_on_failure {
        PhpValue::Null
    } else {
        PhpValue::Bool(false)
    };
    let filtered_value = match &scalar_value {
        PhpValue::Object(object_handle)
            if !native_context.has_method(object_handle, "__toString") =>
        {
            if filter_flags & FILTER_THROW_ON_FAILURE != 0 {
                return Err(throw_filter_failure(format!(
                    "filter validation failed: object of type {} has no __toString() method",
                    object_handle.get_display_class_name()
                )));
            }
            failure_value
        }
        other_value => {
            let source_text = native_context.convert_to_string(other_value)?;
            match apply_filter(native_context, filter_id, filter_call, source_text.clone())? {
                FilterOutcome::Passed(filtered_value) => filtered_value,
                FilterOutcome::Failed => {
                    if filter_flags & FILTER_THROW_ON_FAILURE != 0 {
                        let source_bytes = source_text.get_byte_slice();
                        let shown_bytes = &source_bytes[..source_bytes
                            .iter()
                            .position(|source_byte| *source_byte == 0)
                            .unwrap_or(source_bytes.len())];
                        return Err(throw_filter_failure(format!(
                            "filter validation failed: filter {} not satisfied by '{}'",
                            find_filter_name(filter_id),
                            String::from_utf8_lossy(shown_bytes)
                        )));
                    }
                    failure_value
                }
            }
        }
    };
    let is_failure_value = if is_null_on_failure {
        matches!(filtered_value, PhpValue::Null)
    } else {
        matches!(filtered_value, PhpValue::Bool(false))
    };
    if is_failure_value && let Some(default_value) = filter_call.read_option("default") {
        return Ok(default_value);
    }
    Ok(filtered_value)
}

/// php-src's `php_zval_filter_recursive()`.
fn filter_recursively(
    native_context: &mut dyn NativeContext,
    filter_id: i64,
    filter_call: &FilterCall<'_>,
    filtered_value: PhpValue,
) -> NativeResult {
    let PhpValue::Array(source_array) = filtered_value else {
        return filter_scalar(native_context, filter_id, filter_call, filtered_value);
    };
    if let Some(maximum_size) = check_stack_limit(native_context) {
        return Err(NativeError::create_throw(
            "Error",
            describe_stack_error(maximum_size),
        ));
    }
    let mut result_array = PhpArray::create_empty();
    for (array_key, element_value) in source_array.iterate_entry_items() {
        let filtered_element = filter_recursively(
            native_context,
            filter_id,
            filter_call,
            element_value.resolve_reference(),
        )?;
        result_array.set_value(array_key, filtered_element);
    }
    Ok(PhpValue::Array(result_array))
}

/// The filter arguments of a call: an array (`filter`, `flags`,
/// `options`), or flags (or, for the array functions, a filter id).
enum FilterArgument {
    Settings(PhpArray),
    Number(i64),
}

/// php-src's `php_filter_call()`. A `filter_id` of -1 means the id comes
/// from the arguments (the array functions).
fn call_filter(
    native_context: &mut dyn NativeContext,
    filtered_value: PhpValue,
    mut filter_id: i64,
    filter_argument: &FilterArgument,
    mut filter_flags: i64,
    options_argument: usize,
) -> NativeResult {
    let mut option_array: Option<PhpArray> = None;
    let mut callback_value: Option<PhpValue> = None;
    match filter_argument {
        FilterArgument::Number(argument_number) => {
            if filter_id != -1 {
                filter_flags = *argument_number;
                if filter_flags & (FILTER_REQUIRE_ARRAY | FILTER_FORCE_ARRAY) == 0 {
                    filter_flags |= FILTER_REQUIRE_SCALAR;
                }
            } else {
                filter_id = *argument_number;
            }
        }
        FilterArgument::Settings(argument_array) => {
            let read_entry = |entry_name: &str| {
                argument_array
                    .get_value(&ArrayKey::String(PhpString::from(entry_name)))
                    .map(PhpValue::resolve_reference)
            };
            if let Some(filter_value) = read_entry("filter") {
                filter_id = native_context.convert_to_int(&filter_value);
            }
            if let Some(options_value) = read_entry("options") {
                if filter_id != FILTER_CALLBACK {
                    if let PhpValue::Array(options_array) = options_value {
                        option_array = Some(options_array);
                    }
                } else {
                    callback_value = Some(options_value);
                    filter_flags = 0;
                }
            }
            if let Some(flags_value) = read_entry("flags") {
                filter_flags = native_context.convert_to_int(&flags_value);
                if filter_flags & (FILTER_REQUIRE_ARRAY | FILTER_FORCE_ARRAY) == 0 {
                    filter_flags |= FILTER_REQUIRE_SCALAR;
                }
            }
        }
    }
    if filter_flags & FILTER_NULL_ON_FAILURE != 0 && filter_flags & FILTER_THROW_ON_FAILURE != 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            options_argument,
            "options",
            "cannot use both FILTER_NULL_ON_FAILURE and FILTER_THROW_ON_FAILURE",
        ));
    }
    let filter_call = FilterCall {
        filter_flags,
        option_array: option_array.as_ref(),
        callback_value: callback_value.as_ref(),
    };
    let failure_value = if filter_flags & FILTER_NULL_ON_FAILURE != 0 {
        PhpValue::Null
    } else {
        PhpValue::Bool(false)
    };
    if let PhpValue::Array(_) = &filtered_value {
        if filter_flags & FILTER_REQUIRE_SCALAR != 0 {
            if filter_flags & FILTER_THROW_ON_FAILURE != 0 {
                return Err(throw_filter_failure(
                    "filter validation failed: not a scalar value (got an array)".to_string(),
                ));
            }
            return Ok(failure_value);
        }
        return filter_recursively(native_context, filter_id, &filter_call, filtered_value);
    }
    if filter_flags & FILTER_REQUIRE_ARRAY != 0 {
        if filter_flags & FILTER_THROW_ON_FAILURE != 0 {
            return Err(throw_filter_failure(format!(
                "filter validation failed: not an array (got {})",
                describe_value_name(&filtered_value)
            )));
        }
        return Ok(failure_value);
    }
    let filtered_result = filter_scalar(native_context, filter_id, &filter_call, filtered_value)?;
    if filter_flags & FILTER_FORCE_ARRAY != 0 {
        return Ok(PhpValue::Array(PhpArray::create_list(vec![
            filtered_result,
        ])));
    }
    Ok(filtered_result)
}

/// php-src's `zend_zval_value_name()`.
fn describe_value_name(php_value: &PhpValue) -> String {
    match php_value {
        PhpValue::Null | PhpValue::Uninitialized => "null".to_string(),
        PhpValue::Bool(true) => "true".to_string(),
        PhpValue::Bool(false) => "false".to_string(),
        PhpValue::Int(_) => "int".to_string(),
        PhpValue::Float(_) => "float".to_string(),
        PhpValue::String(_) => "string".to_string(),
        PhpValue::Array(_) => "array".to_string(),
        PhpValue::Object(object_handle) => object_handle.get_display_class_name(),
        PhpValue::Resource(_) => "resource".to_string(),
        PhpValue::Reference(php_reference) => describe_value_name(&php_reference.get_value()),
    }
}

fn read_filter_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> FilterArgument {
    match native_context.read_argument(parameter_index) {
        PhpValue::Array(argument_array) => FilterArgument::Settings(argument_array),
        other_value => FilterArgument::Number(native_context.convert_to_int(&other_value)),
    }
}

/// `filter_var(mixed $value, int $filter = FILTER_DEFAULT, array|int $options = 0): mixed`
fn run_filter_var(native_context: &mut dyn NativeContext) -> NativeResult {
    let filtered_value = native_context.read_argument(0).resolve_reference();
    let filter_id = native_context.read_int_argument(1);
    let filter_argument = read_filter_argument(native_context, 2);
    if !check_filter_id(filter_id) {
        native_context.report_warning(&format!("Unknown filter with ID {filter_id}"));
        return Ok(PhpValue::Bool(false));
    }
    call_filter(
        native_context,
        filtered_value,
        filter_id,
        &filter_argument,
        FILTER_REQUIRE_SCALAR,
        3,
    )
}

/// php-src's `php_filter_array_handler()`.
fn filter_array_values(
    native_context: &mut dyn NativeContext,
    source_array: &PhpArray,
    filter_argument: &FilterArgument,
    add_empty: bool,
) -> NativeResult {
    let FilterArgument::Settings(definition_array) = filter_argument else {
        return call_filter(
            native_context,
            PhpValue::Array(source_array.clone()),
            -1,
            filter_argument,
            FILTER_REQUIRE_ARRAY,
            2,
        );
    };
    let mut result_array = PhpArray::create_empty();
    for (definition_key, definition_entry) in definition_array.iterate_entry_items() {
        let ArrayKey::String(key_name) = &definition_key else {
            return Err(native_context.create_argument_error(
                "TypeError",
                2,
                "options",
                "must contain only string keys",
            ));
        };
        if key_name.is_empty() {
            return Err(native_context.create_argument_error(
                "ValueError",
                2,
                "options",
                "cannot contain empty keys",
            ));
        }
        let Some(element_value) = source_array
            .get_value(&definition_key)
            .map(PhpValue::resolve_reference)
        else {
            if add_empty {
                result_array.set_value(definition_key, PhpValue::Null);
            }
            continue;
        };
        let definition_entry = definition_entry.resolve_reference();
        let entry_argument = match definition_entry {
            PhpValue::Array(entry_array) => FilterArgument::Settings(entry_array),
            other_value => {
                let filter_id = native_context.convert_to_int(&other_value);
                if !check_filter_id(filter_id) {
                    native_context.report_warning(&format!("Unknown filter with ID {filter_id}"));
                }
                FilterArgument::Number(filter_id)
            }
        };
        let filtered_value = call_filter(
            native_context,
            element_value,
            -1,
            &entry_argument,
            FILTER_REQUIRE_SCALAR,
            2,
        )?;
        result_array.set_value(definition_key, filtered_value);
    }
    Ok(PhpValue::Array(result_array))
}

/// `filter_var_array(array $array, array|int $options = FILTER_DEFAULT, bool $add_empty = true): array|false|null`
fn run_filter_var_array(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let filter_argument = read_filter_argument(native_context, 1);
    let add_empty = native_context.read_bool_argument(2);
    if let FilterArgument::Number(filter_id) = filter_argument
        && !check_filter_id(filter_id)
    {
        native_context.report_warning(&format!("Unknown filter with ID {filter_id}"));
        return Ok(PhpValue::Bool(false));
    }
    filter_array_values(native_context, &source_array, &filter_argument, add_empty)
}

/// `filter_input()`: the CLI has no request input, so every variable is
/// missing.
fn run_filter_input(native_context: &mut dyn NativeContext) -> NativeResult {
    let input_type = native_context.read_int_argument(0);
    if !matches!(input_type, 0 | 1 | 2 | 4 | 5) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "type",
            "must be an INPUT_* constant",
        ));
    }
    let option_value = native_context.read_argument(3);
    let option_flags = match &option_value {
        PhpValue::Array(option_array) => {
            match option_array.get_value(&ArrayKey::String(PhpString::from("flags"))) {
                Some(flags_value) => native_context.convert_to_int(flags_value),
                None => 0,
            }
        }
        other_value => native_context.convert_to_int(other_value),
    };
    if let PhpValue::Array(option_array) = &option_value
        && let Some(PhpValue::Array(inner_options)) =
            option_array.get_value(&ArrayKey::String(PhpString::from("options")))
        && let Some(default_value) =
            inner_options.get_value(&ArrayKey::String(PhpString::from("default")))
    {
        return Ok(default_value.clone());
    }
    Ok(if option_flags & FILTER_NULL_ON_FAILURE != 0 {
        PhpValue::Bool(false)
    } else {
        PhpValue::Null
    })
}

fn run_filter_input_array(native_context: &mut dyn NativeContext) -> NativeResult {
    let input_type = native_context.read_int_argument(0);
    if !matches!(input_type, 0 | 1 | 2 | 4 | 5) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "type",
            "must be an INPUT_* constant",
        ));
    }
    Ok(PhpValue::Null)
}

fn run_filter_has_var(native_context: &mut dyn NativeContext) -> NativeResult {
    let input_type = native_context.read_int_argument(0);
    if !matches!(input_type, 0 | 1 | 2 | 4 | 5) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "input_type",
            "must be an INPUT_* constant",
        ));
    }
    Ok(PhpValue::Bool(false))
}

fn run_filter_list(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Array(PhpArray::create_list(
        FILTER_NAME_ITEMS
            .iter()
            .filter(|(filter_name, _)| *filter_name != "bool")
            .map(|(filter_name, _)| PhpValue::from(*filter_name))
            .collect(),
    )))
}

fn run_filter_id(native_context: &mut dyn NativeContext) -> NativeResult {
    let filter_name = native_context.read_string_argument(0);
    Ok(FILTER_NAME_ITEMS
        .iter()
        .find(|(item_name, _)| item_name.as_bytes() == filter_name.get_byte_slice())
        .map_or(PhpValue::Bool(false), |(_, filter_id)| {
            PhpValue::Int(*filter_id)
        }))
}
