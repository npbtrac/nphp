//! `sprintf()` and its family, `number_format()` (php-src's
//! `formatted_print.c` and `math.c`).

use nphp_ext_api::nphp_runtime::float_format::format_float;
use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpValue,
    make_string_value,
};

use crate::math_function::round_float_value;

/// The most digits a float conversion prints after the point.
const MAX_FLOAT_PRECISION: i64 = 53;

/// How a conversion is padded.
struct FormatSpec {
    pad_byte: u8,
    is_left_aligned: bool,
    always_sign: bool,
    field_width: usize,
    precision: Option<usize>,
}

/// Formats `format_bytes` with `argument_items`, as `sprintf()` does.
/// `first_argument_number` is the position of the first value argument
/// in the PHP call (2 for `sprintf()`), for messages.
pub fn format_text(
    native_context: &mut dyn NativeContext,
    format_bytes: &[u8],
    argument_items: &[PhpValue],
    first_argument_number: usize,
    is_array_call: bool,
) -> Result<Vec<u8>, NativeError> {
    let mut result_bytes = Vec::with_capacity(format_bytes.len());
    let mut format_index = 0;
    let mut next_argument = 0usize;
    let mut maximum_argument = 0usize;
    let read_byte = |byte_index: usize| format_bytes.get(byte_index).copied();
    while format_index < format_bytes.len() {
        let current_byte = format_bytes[format_index];
        if current_byte != b'%' {
            result_bytes.push(current_byte);
            format_index += 1;
            continue;
        }
        format_index += 1;
        if read_byte(format_index) == Some(b'%') {
            result_bytes.push(b'%');
            format_index += 1;
            continue;
        }
        // An argument number: `%2$s`.
        let mut argument_position = None;
        let digit_start = format_index;
        let mut scan_index = format_index;
        while read_byte(scan_index).is_some_and(|scan_byte| scan_byte.is_ascii_digit()) {
            scan_index += 1;
        }
        if scan_index > digit_start && read_byte(scan_index) == Some(b'$') {
            let argument_number: usize =
                std::str::from_utf8(&format_bytes[digit_start..scan_index])
                    .ok()
                    .and_then(|digit_text| digit_text.parse().ok())
                    .unwrap_or(usize::MAX);
            if argument_number == 0 || argument_number > i32::MAX as usize {
                return Err(NativeError::create_value_error(
                    "Argument number specifier must be greater than zero and less than 2147483647",
                ));
            }
            argument_position = Some(argument_number - 1);
            format_index = scan_index + 1;
        }
        let mut format_spec = FormatSpec {
            pad_byte: b' ',
            is_left_aligned: false,
            always_sign: false,
            field_width: 0,
            precision: None,
        };
        // Flags.
        loop {
            match read_byte(format_index) {
                Some(b'-') => format_spec.is_left_aligned = true,
                Some(b'+') => format_spec.always_sign = true,
                Some(b' ') => format_spec.pad_byte = b' ',
                Some(b'0') => format_spec.pad_byte = b'0',
                Some(b'\'') => {
                    format_index += 1;
                    match read_byte(format_index) {
                        Some(pad_byte) => format_spec.pad_byte = pad_byte,
                        None => {
                            return Err(NativeError::create_value_error(
                                "Missing padding character",
                            ));
                        }
                    }
                }
                _ => break,
            }
            format_index += 1;
        }
        // Width.
        if read_byte(format_index) == Some(b'*') {
            format_index += 1;
            let width_value = take_star_argument(
                argument_items,
                &mut next_argument,
                &mut maximum_argument,
                first_argument_number,
                is_array_call,
                "Width",
            )?;
            format_spec.field_width = width_value;
        } else {
            let width_start = format_index;
            while read_byte(format_index).is_some_and(|scan_byte| scan_byte.is_ascii_digit()) {
                format_index += 1;
            }
            if format_index > width_start {
                format_spec.field_width =
                    std::str::from_utf8(&format_bytes[width_start..format_index])
                        .ok()
                        .and_then(|width_text| width_text.parse().ok())
                        .filter(|width_value: &usize| *width_value <= i32::MAX as usize)
                        .ok_or_else(|| {
                            NativeError::create_value_error(
                                "Width must be greater than zero and less than 2147483647",
                            )
                        })?;
            }
        }
        // Precision.
        if read_byte(format_index) == Some(b'.') {
            format_index += 1;
            if read_byte(format_index) == Some(b'*') {
                format_index += 1;
                let precision_value = take_star_argument(
                    argument_items,
                    &mut next_argument,
                    &mut maximum_argument,
                    first_argument_number,
                    is_array_call,
                    "Precision",
                )?;
                format_spec.precision = Some(precision_value);
            } else {
                let precision_start = format_index;
                while read_byte(format_index).is_some_and(|scan_byte| scan_byte.is_ascii_digit()) {
                    format_index += 1;
                }
                format_spec.precision = Some(
                    std::str::from_utf8(&format_bytes[precision_start..format_index])
                        .ok()
                        .and_then(|precision_text| precision_text.parse().ok())
                        .unwrap_or(0),
                );
            }
        }
        if read_byte(format_index) == Some(b'l') {
            format_index += 1;
        }
        let Some(specifier_byte) = read_byte(format_index) else {
            return Err(NativeError::create_value_error(
                "Missing format specifier at end of string",
            ));
        };
        format_index += 1;
        let argument_index = match argument_position {
            Some(argument_position) => argument_position,
            None => {
                next_argument += 1;
                next_argument - 1
            }
        };
        maximum_argument = maximum_argument.max(argument_index + 1);
        if !b"sdueEfFgGhHcoxXb".contains(&specifier_byte) {
            return Err(NativeError::create_value_error(format!(
                "Unknown format specifier \"{}\"",
                specifier_byte as char
            )));
        }
        let Some(argument_value) = argument_items.get(argument_index) else {
            return Err(make_argument_count_error(
                maximum_argument,
                argument_items.len(),
                first_argument_number,
                is_array_call,
            ));
        };
        let argument_value = argument_value.resolve_reference();
        append_conversion(
            native_context,
            &mut result_bytes,
            specifier_byte,
            &argument_value,
            &mut format_spec,
        )?;
    }
    Ok(result_bytes)
}

fn make_argument_count_error(
    required_count: usize,
    given_count: usize,
    first_argument_number: usize,
    is_array_call: bool,
) -> NativeError {
    if is_array_call {
        return NativeError::create_value_error(format!(
            "The arguments array must contain {required_count} items, {given_count} given"
        ));
    }
    NativeError::create_throw(
        "ArgumentCountError",
        format!(
            "{} arguments are required, {} given",
            required_count + first_argument_number - 1,
            given_count + first_argument_number - 1
        ),
    )
}

/// The value of a `*` width or precision.
fn take_star_argument(
    argument_items: &[PhpValue],
    next_argument: &mut usize,
    maximum_argument: &mut usize,
    first_argument_number: usize,
    is_array_call: bool,
    kind_word: &str,
) -> Result<usize, NativeError> {
    let argument_index = *next_argument;
    *next_argument += 1;
    *maximum_argument = (*maximum_argument).max(argument_index + 1);
    let Some(argument_value) = argument_items.get(argument_index) else {
        return Err(make_argument_count_error(
            *maximum_argument,
            argument_items.len(),
            first_argument_number,
            is_array_call,
        ));
    };
    match argument_value.resolve_reference() {
        PhpValue::Int(int_value) if (0..=i64::from(i32::MAX)).contains(&int_value) => {
            Ok(int_value as usize)
        }
        PhpValue::Int(_) => Err(NativeError::create_value_error(format!(
            "{kind_word} must be greater than or equal to zero and less than 2147483647"
        ))),
        other_value => Err(NativeError::create_value_error(format!(
            "{kind_word} must be an integer, {} given",
            other_value.get_type_name()
        ))),
    }
}

fn append_conversion(
    native_context: &mut dyn NativeContext,
    result_bytes: &mut Vec<u8>,
    specifier_byte: u8,
    argument_value: &PhpValue,
    format_spec: &mut FormatSpec,
) -> Result<(), NativeError> {
    match specifier_byte {
        b's' => {
            let string_value = native_context.convert_to_string(argument_value)?;
            let mut text_bytes = string_value.get_byte_slice();
            if let Some(precision) = format_spec.precision {
                text_bytes = &text_bytes[..text_bytes.len().min(precision)];
            }
            append_padded(result_bytes, text_bytes, format_spec, false);
        }
        b'd' => {
            let int_value = native_context.convert_to_int(argument_value);
            let mut digit_text = int_value.to_string();
            if format_spec.always_sign && int_value >= 0 {
                digit_text.insert(0, '+');
            }
            append_padded(result_bytes, digit_text.as_bytes(), format_spec, true);
        }
        b'u' => {
            let int_value = native_context.convert_to_int(argument_value);
            append_padded(
                result_bytes,
                (int_value as u64).to_string().as_bytes(),
                format_spec,
                true,
            );
        }
        b'e' | b'E' | b'f' | b'F' | b'g' | b'G' | b'h' | b'H' => {
            let float_value = native_context.convert_to_float(argument_value);
            // Infinity and NaN ignore the width.
            if float_value.is_nan() {
                result_bytes.extend_from_slice(b"NaN");
                return Ok(());
            }
            if float_value.is_infinite() {
                result_bytes.extend_from_slice(if float_value < 0.0 { b"-INF" } else { b"INF" });
                return Ok(());
            }
            let mut precision = format_spec
                .precision
                .map_or(6, |precision| precision as i64);
            if precision > MAX_FLOAT_PRECISION {
                native_context.report_notice(&format!(
                    "Requested precision of {precision} digits was truncated to PHP maximum of {MAX_FLOAT_PRECISION} digits"
                ));
                precision = MAX_FLOAT_PRECISION;
            }
            let mut float_text =
                format_float_conversion(float_value, specifier_byte, precision as usize);
            if format_spec.always_sign && !float_text.starts_with('-') {
                float_text.insert(0, '+');
            }
            append_padded(result_bytes, float_text.as_bytes(), format_spec, true);
        }
        b'c' => {
            let int_value = native_context.convert_to_int(argument_value);
            result_bytes.push(int_value as u8);
        }
        b'o' | b'x' | b'X' | b'b' => {
            let int_value = native_context.convert_to_int(argument_value) as u64;
            let digit_text = match specifier_byte {
                b'o' => format!("{int_value:o}"),
                b'x' => format!("{int_value:x}"),
                b'X' => format!("{int_value:X}"),
                _ => format!("{int_value:b}"),
            };
            append_padded(result_bytes, digit_text.as_bytes(), format_spec, false);
        }
        _ => unreachable!("checked before"),
    }
    Ok(())
}

/// A float as `%e`, `%f`, `%g` (and `%h`, which ignores the locale)
/// print it.
pub fn format_float_conversion(float_value: f64, specifier_byte: u8, precision: usize) -> String {
    match specifier_byte {
        b'f' | b'F' => format!("{float_value:.precision$}"),
        b'e' | b'E' => {
            let exponent_text = format!("{float_value:.precision$e}");
            let (mantissa_text, exponent_part) = exponent_text
                .split_once('e')
                .unwrap_or((&exponent_text, "0"));
            let exponent_value: i32 = exponent_part.parse().unwrap_or(0);
            let exponent_letter = if specifier_byte == b'E' { 'E' } else { 'e' };
            let exponent_sign = if exponent_value < 0 { '-' } else { '+' };
            format!(
                "{mantissa_text}{exponent_letter}{exponent_sign}{}",
                exponent_value.abs()
            )
        }
        _ => {
            let precision = if precision == 0 { 1 } else { precision };
            let general_text = format_float(float_value, precision as i32);
            if matches!(specifier_byte, b'g' | b'h') {
                general_text.replace('E', "e")
            } else {
                general_text
            }
        }
    }
}

/// Pads a converted value to the field width. For a number padded with
/// zeros on the left, the sign stays in front of the zeros.
fn append_padded(
    result_bytes: &mut Vec<u8>,
    value_bytes: &[u8],
    format_spec: &FormatSpec,
    is_number: bool,
) {
    let pad_count = format_spec.field_width.saturating_sub(value_bytes.len());
    if pad_count == 0 {
        result_bytes.extend_from_slice(value_bytes);
        return;
    }
    if format_spec.is_left_aligned {
        result_bytes.extend_from_slice(value_bytes);
        let pad_byte = if is_number && format_spec.pad_byte == b'0' {
            b' '
        } else {
            format_spec.pad_byte
        };
        result_bytes.extend(std::iter::repeat_n(pad_byte, pad_count));
        return;
    }
    if is_number
        && format_spec.pad_byte == b'0'
        && let Some(sign_byte @ (b'-' | b'+')) = value_bytes.first()
    {
        result_bytes.push(*sign_byte);
        result_bytes.extend(std::iter::repeat_n(b'0', pad_count));
        result_bytes.extend_from_slice(&value_bytes[1..]);
        return;
    }
    result_bytes.extend(std::iter::repeat_n(format_spec.pad_byte, pad_count));
    result_bytes.extend_from_slice(value_bytes);
}

/// The values after the format: the variadic arguments.
pub(crate) fn read_variadic_items(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Vec<PhpValue> {
    match native_context.read_argument(parameter_index) {
        PhpValue::Array(argument_array) => argument_array
            .iterate_entry_items()
            .map(|(_, element_value)| element_value.clone())
            .collect(),
        _ => Vec::new(),
    }
}

fn read_array_items(argument_array: &PhpArray) -> Vec<PhpValue> {
    argument_array
        .iterate_entry_items()
        .map(|(_, element_value)| element_value.clone())
        .collect()
}

pub fn run_sprintf(native_context: &mut dyn NativeContext) -> NativeResult {
    let format_text_value = native_context.read_string_argument(0);
    let argument_items = read_variadic_items(native_context, 1);
    let result_bytes = format_text(
        native_context,
        format_text_value.get_byte_slice(),
        &argument_items,
        2,
        false,
    )?;
    Ok(make_string_value(&result_bytes))
}

pub fn run_printf(native_context: &mut dyn NativeContext) -> NativeResult {
    let format_text_value = native_context.read_string_argument(0);
    let argument_items = read_variadic_items(native_context, 1);
    let result_bytes = format_text(
        native_context,
        format_text_value.get_byte_slice(),
        &argument_items,
        2,
        false,
    )?;
    native_context.write_output(&result_bytes);
    Ok(PhpValue::Int(result_bytes.len() as i64))
}

pub fn run_vsprintf(native_context: &mut dyn NativeContext) -> NativeResult {
    let format_text_value = native_context.read_string_argument(0);
    let argument_items = read_array_items(&native_context.read_array_argument(1));
    let result_bytes = format_text(
        native_context,
        format_text_value.get_byte_slice(),
        &argument_items,
        2,
        true,
    )?;
    Ok(make_string_value(&result_bytes))
}

pub fn run_vprintf(native_context: &mut dyn NativeContext) -> NativeResult {
    let format_text_value = native_context.read_string_argument(0);
    let argument_items = read_array_items(&native_context.read_array_argument(1));
    let result_bytes = format_text(
        native_context,
        format_text_value.get_byte_slice(),
        &argument_items,
        2,
        true,
    )?;
    native_context.write_output(&result_bytes);
    Ok(PhpValue::Int(result_bytes.len() as i64))
}

/// `number_format(float $num, int $decimals = 0, ?string $decimal_separator = ".", ?string $thousands_separator = ","): string`
pub fn run_number_format(native_context: &mut dyn NativeContext) -> NativeResult {
    let number_value = native_context.read_argument(0);
    let decimal_count = native_context.read_int_argument(1);
    let decimal_separator = native_context.read_optional_string_argument(2).map_or_else(
        || b".".to_vec(),
        |separator_text| separator_text.get_byte_slice().to_vec(),
    );
    let thousands_separator = native_context.read_optional_string_argument(3).map_or_else(
        || b",".to_vec(),
        |separator_text| separator_text.get_byte_slice().to_vec(),
    );
    let float_value = match number_value {
        PhpValue::Int(int_value) if decimal_count >= 0 => {
            return Ok(make_string_value(&group_number_text(
                int_value.unsigned_abs().to_string().as_bytes(),
                None,
                int_value < 0,
                &decimal_separator,
                &thousands_separator,
                decimal_count as usize,
            )));
        }
        PhpValue::Int(int_value) => int_value as f64,
        PhpValue::Float(float_value) => float_value,
        _ => 0.0,
    };
    Ok(make_string_value(&format_number_bytes(
        float_value,
        decimal_count,
        &decimal_separator,
        &thousands_separator,
    )))
}

/// `number_format()`'s work on a float.
pub fn format_number_bytes(
    float_value: f64,
    decimal_count: i64,
    decimal_separator: &[u8],
    thousands_separator: &[u8],
) -> Vec<u8> {
    let rounded_value = round_float_value(float_value, decimal_count.clamp(-308, 308) as i32, 1);
    if !rounded_value.is_finite() {
        return format_float(rounded_value, 14).into_bytes();
    }
    let decimal_count = decimal_count.max(0) as usize;
    let fixed_text = format!("{:.decimal_count$}", rounded_value.abs());
    let is_negative = rounded_value < 0.0
        && fixed_text
            .bytes()
            .any(|digit_byte| digit_byte.is_ascii_digit() && digit_byte != b'0');
    let (integer_part, fraction_part) = match fixed_text.split_once('.') {
        Some((integer_part, fraction_part)) => (integer_part, Some(fraction_part)),
        None => (fixed_text.as_str(), None),
    };
    group_number_text(
        integer_part.as_bytes(),
        fraction_part.map(str::as_bytes),
        is_negative,
        decimal_separator,
        thousands_separator,
        decimal_count,
    )
}

fn group_number_text(
    integer_digits: &[u8],
    fraction_digits: Option<&[u8]>,
    is_negative: bool,
    decimal_separator: &[u8],
    thousands_separator: &[u8],
    decimal_count: usize,
) -> Vec<u8> {
    let mut result_bytes = Vec::new();
    if is_negative {
        result_bytes.push(b'-');
    }
    for (digit_index, digit_byte) in integer_digits.iter().enumerate() {
        if digit_index > 0 && (integer_digits.len() - digit_index).is_multiple_of(3) {
            result_bytes.extend_from_slice(thousands_separator);
        }
        result_bytes.push(*digit_byte);
    }
    if decimal_count > 0 {
        result_bytes.extend_from_slice(decimal_separator);
        match fraction_digits {
            Some(fraction_digits) => result_bytes.extend_from_slice(fraction_digits),
            None => result_bytes.extend(std::iter::repeat_n(b'0', decimal_count)),
        }
    }
    result_bytes
}
