//! Type checks and conversions: `is_*()`, `intval()`, `settype()`, ...

use nphp_ext_api::nphp_runtime::numeric_string::parse_numeric_string;
use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpString, PhpValue,
};

fn check_argument(
    native_context: &mut dyn NativeContext,
    check_value: impl Fn(&PhpValue) -> bool,
) -> NativeResult {
    Ok(PhpValue::Bool(check_value(
        &native_context.read_argument(0),
    )))
}

pub fn run_is_array(native_context: &mut dyn NativeContext) -> NativeResult {
    check_argument(native_context, |php_value| {
        matches!(php_value, PhpValue::Array(_))
    })
}

pub fn run_is_string(native_context: &mut dyn NativeContext) -> NativeResult {
    check_argument(native_context, |php_value| {
        matches!(php_value, PhpValue::String(_))
    })
}

pub fn run_is_int(native_context: &mut dyn NativeContext) -> NativeResult {
    check_argument(native_context, |php_value| {
        matches!(php_value, PhpValue::Int(_))
    })
}

pub fn run_is_float(native_context: &mut dyn NativeContext) -> NativeResult {
    check_argument(native_context, |php_value| {
        matches!(php_value, PhpValue::Float(_))
    })
}

pub fn run_is_bool(native_context: &mut dyn NativeContext) -> NativeResult {
    check_argument(native_context, |php_value| {
        matches!(php_value, PhpValue::Bool(_))
    })
}

pub fn run_is_null(native_context: &mut dyn NativeContext) -> NativeResult {
    check_argument(native_context, |php_value| {
        matches!(php_value, PhpValue::Null)
    })
}

pub fn run_is_object(native_context: &mut dyn NativeContext) -> NativeResult {
    check_argument(native_context, |php_value| {
        matches!(php_value, PhpValue::Object(_))
    })
}

pub fn run_is_scalar(native_context: &mut dyn NativeContext) -> NativeResult {
    check_argument(native_context, |php_value| {
        matches!(
            php_value,
            PhpValue::Bool(_) | PhpValue::Int(_) | PhpValue::Float(_) | PhpValue::String(_)
        )
    })
}

/// `is_resource()`: nphp has no resources yet, so nothing is one.
pub fn run_is_resource(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(false))
}

pub fn run_is_numeric(native_context: &mut dyn NativeContext) -> NativeResult {
    check_argument(native_context, |php_value| match php_value {
        PhpValue::Int(_) | PhpValue::Float(_) => true,
        PhpValue::String(string_value) => {
            parse_numeric_string(string_value.get_byte_slice(), false).is_some()
        }
        _ => false,
    })
}

pub fn run_is_iterable(native_context: &mut dyn NativeContext) -> NativeResult {
    let checked_value = native_context.read_argument(0);
    Ok(PhpValue::Bool(match &checked_value {
        PhpValue::Array(_) => true,
        PhpValue::Object(object_handle) => {
            native_context.is_instance_of(object_handle, "Traversable")
        }
        _ => false,
    }))
}

pub fn run_is_countable(native_context: &mut dyn NativeContext) -> NativeResult {
    let checked_value = native_context.read_argument(0);
    Ok(PhpValue::Bool(match &checked_value {
        PhpValue::Array(_) => true,
        PhpValue::Object(object_handle) => {
            native_context.is_instance_of(object_handle, "Countable")
        }
        _ => false,
    }))
}

/// `intval(mixed $value, int $base = 10): int`
pub fn run_intval(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_value = native_context.read_argument(0);
    let number_base = native_context.read_int_argument(1);
    if number_base != 10
        && let PhpValue::String(source_text) = &source_value
    {
        return Ok(PhpValue::Int(parse_int_with_base(
            source_text.get_byte_slice(),
            number_base,
        )));
    }
    Ok(PhpValue::Int(native_context.convert_to_int(&source_value)))
}

/// `strtol()` as `intval()` uses it for a base other than 10: base 0
/// reads a `0x`, `0o`/`0` or `0b` prefix; out-of-range values saturate.
pub fn parse_int_with_base(source_bytes: &[u8], number_base: i64) -> i64 {
    let mut byte_index = 0;
    while byte_index < source_bytes.len()
        && matches!(
            source_bytes[byte_index],
            b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c
        )
    {
        byte_index += 1;
    }
    let mut is_negative = false;
    if let Some(sign_byte @ (b'-' | b'+')) = source_bytes.get(byte_index) {
        is_negative = *sign_byte == b'-';
        byte_index += 1;
    }
    let mut actual_base = number_base;
    let rest_bytes = &source_bytes[byte_index..];
    let lower_prefix = |prefix_byte: u8| {
        rest_bytes.len() > 1
            && rest_bytes[0] == b'0'
            && rest_bytes[1].eq_ignore_ascii_case(&prefix_byte)
    };
    if (actual_base == 0 || actual_base == 16) && lower_prefix(b'x') {
        actual_base = 16;
        byte_index += 2;
    } else if (actual_base == 0 || actual_base == 8) && lower_prefix(b'o') {
        actual_base = 8;
        byte_index += 2;
    } else if (actual_base == 0 || actual_base == 2) && lower_prefix(b'b') {
        actual_base = 2;
        byte_index += 2;
    } else if actual_base == 0 {
        actual_base = if rest_bytes.first() == Some(&b'0') {
            8
        } else {
            10
        };
    }
    if !(2..=36).contains(&actual_base) {
        return 0;
    }
    let mut accumulated_value: i128 = 0;
    let mut is_overflow = false;
    for digit_byte in &source_bytes[byte_index..] {
        let digit_value = match digit_byte {
            b'0'..=b'9' => i64::from(digit_byte - b'0'),
            b'a'..=b'z' => i64::from(digit_byte - b'a' + 10),
            b'A'..=b'Z' => i64::from(digit_byte - b'A' + 10),
            _ => break,
        };
        if digit_value >= actual_base {
            break;
        }
        accumulated_value = accumulated_value * i128::from(actual_base) + i128::from(digit_value);
        if accumulated_value > i128::from(i64::MAX) + 1 {
            is_overflow = true;
        }
    }
    if is_overflow {
        return if is_negative { i64::MIN } else { i64::MAX };
    }
    if is_negative {
        (-accumulated_value).max(i128::from(i64::MIN)) as i64
    } else {
        accumulated_value.min(i128::from(i64::MAX)) as i64
    }
}

pub fn run_floatval(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_value = native_context.read_argument(0);
    Ok(PhpValue::Float(
        native_context.convert_to_float(&source_value),
    ))
}

pub fn run_boolval(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_value = native_context.read_argument(0);
    Ok(PhpValue::Bool(
        native_context.convert_to_bool(&source_value),
    ))
}

pub fn run_strval(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_value = native_context.read_argument(0);
    Ok(PhpValue::String(
        native_context.convert_to_string(&source_value)?,
    ))
}

/// `settype(mixed &$var, string $type): bool`
pub fn run_settype(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_value = native_context.read_argument(0);
    let type_name = native_context
        .read_string_argument(1)
        .convert_to_lossy_text()
        .to_ascii_lowercase();
    let converted_value = match type_name.as_str() {
        "integer" | "int" => PhpValue::Int(native_context.convert_to_int(&source_value)),
        "float" | "double" => PhpValue::Float(native_context.convert_to_float(&source_value)),
        "string" => PhpValue::String(native_context.convert_to_string(&source_value)?),
        "boolean" | "bool" => PhpValue::Bool(native_context.convert_to_bool(&source_value)),
        "array" => match source_value {
            PhpValue::Array(array_value) => PhpValue::Array(array_value),
            PhpValue::Null => PhpValue::Array(PhpArray::create_empty()),
            PhpValue::Object(object_handle) => PhpValue::Array(object_handle.get_property_table()),
            other_value => PhpValue::Array(PhpArray::create_list(vec![other_value])),
        },
        "null" => PhpValue::Null,
        "object" => match source_value {
            PhpValue::Object(object_handle) => PhpValue::Object(object_handle),
            other_value => {
                let object_handle = native_context.create_object("stdClass", Vec::new())?;
                match other_value {
                    PhpValue::Array(array_value) => {
                        object_handle
                            .update_property_table(|property_table| *property_table = array_value);
                    }
                    PhpValue::Null => {}
                    scalar_value => {
                        object_handle.write_property(PhpString::from("scalar"), scalar_value)
                    }
                }
                PhpValue::Object(object_handle)
            }
        },
        "resource" => {
            return Err(native_context.create_argument_error(
                "ValueError",
                2,
                "type",
                "must be a valid type",
            ));
        }
        _ => {
            return Err(NativeError::create_value_error(
                "settype(): Argument #2 ($type) must be a valid type",
            ));
        }
    };
    native_context.write_reference_argument(0, converted_value);
    Ok(PhpValue::Bool(true))
}
