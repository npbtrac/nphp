//! Converting values: PHP's `(bool)`, `(int)`, `(float)` and `(string)`.
//!
//! Each function follows php-src's `zval_get_*()` and `convert_to_*()`,
//! including the warnings PHP 8.5 gives: an out-of-range float cast to int
//! ("The float 1.0E+20 is not representable as an int, cast occurred"),
//! NAN turned into a bool or a string, and "Array to string conversion".
//! Warnings go into `diagnostic_items`; the caller reports them.

use crate::float_format::format_float;
use crate::numeric_string::{
    NumericValue, is_numeric_space, parse_float_prefix, parse_numeric_string,
};
use crate::php_object::{ObjectHandle, ScalarCastKind, cast_object_scalar};
use crate::php_string::PhpString;
use crate::php_value::PhpValue;
use crate::runtime_diagnostic::RuntimeDiagnostic;

/// The INI settings conversions depend on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeSetting {
    /// `precision`: significant digits when a float becomes a string
    /// (`echo`, concatenation). Default 14.
    pub precision: i32,
    /// `serialize_precision`: digits for `var_dump`, `var_export`,
    /// `json_encode`; -1 means the shortest exact form. Default -1.
    pub serialize_precision: i32,
}

impl Default for RuntimeSetting {
    fn default() -> Self {
        Self {
            precision: 14,
            serialize_precision: -1,
        }
    }
}

/// Why a value couldn't be converted to a string by the runtime alone.
#[derive(Debug, Clone)]
pub enum StringConversionError {
    /// An object: the engine must call its `__toString()`, or throw
    /// "Object of class X could not be converted to string".
    ObjectNeedsMethod(ObjectHandle),
}

/// `(bool)$value`: false for null, false, 0, 0.0, -0.0, `""`, `"0"` and
/// `[]`; true for everything else, including NAN (with a warning) and
/// every object.
pub fn convert_to_bool(
    php_value: &PhpValue,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> bool {
    match php_value {
        PhpValue::Null | PhpValue::Uninitialized => false,
        PhpValue::Bool(bool_value) => *bool_value,
        PhpValue::Int(int_value) => *int_value != 0,
        PhpValue::Float(float_value) => {
            if float_value.is_nan() {
                diagnostic_items.push(make_nan_coercion_warning("bool"));
            }
            *float_value != 0.0
        }
        PhpValue::String(string_value) => !matches!(string_value.get_byte_slice(), b"" | b"0"),
        PhpValue::Array(array_value) => !array_value.is_empty(),
        PhpValue::Object(object_handle) => {
            match cast_object_scalar(object_handle, ScalarCastKind::Bool) {
                Some(cast_value) => convert_to_bool(&cast_value, diagnostic_items),
                None => true,
            }
        }
        PhpValue::Resource(_) => true,
        PhpValue::Reference(php_reference) => {
            convert_to_bool(&php_reference.get_value(), diagnostic_items)
        }
    }
}

/// `(int)$value`.
///
/// - A float is truncated toward zero. Out of range, NAN and infinities
///   warn; out-of-range values wrap around modulo 2^64, and NAN and
///   infinities become 0.
/// - A string is read as a number from its start (`"12abc"` is 12, `"abc"`
///   is 0, no warning); a number too big for an int becomes `PHP_INT_MAX`
///   or `PHP_INT_MIN`.
/// - An array is 0 when empty, else 1. An object is 1, with a warning
///   (its id, for a class whose payload says so: curl's handles).
/// - A resource is its id.
pub fn convert_to_int(php_value: &PhpValue, diagnostic_items: &mut Vec<RuntimeDiagnostic>) -> i64 {
    match php_value {
        PhpValue::Null | PhpValue::Uninitialized => 0,
        PhpValue::Bool(bool_value) => i64::from(*bool_value),
        PhpValue::Int(int_value) => *int_value,
        PhpValue::Float(float_value) => convert_float_to_int(*float_value, diagnostic_items),
        PhpValue::String(string_value) => {
            match parse_numeric_string(string_value.get_byte_slice(), true) {
                None => 0,
                Some(numeric_parse) => match numeric_parse.numeric_value {
                    NumericValue::Int(int_value) => int_value,
                    NumericValue::Float(float_value) => cap_float_to_int(float_value),
                },
            }
        }
        PhpValue::Array(array_value) => i64::from(!array_value.is_empty()),
        PhpValue::Object(object_handle) => {
            if object_handle
                .get_native_payload()
                .is_some_and(|native_payload| native_payload.is_int_cast_to_id())
            {
                return i64::from(object_handle.get_object_id());
            }
            if let Some(cast_value) = cast_object_scalar(object_handle, ScalarCastKind::Int) {
                return convert_to_int(&cast_value, diagnostic_items);
            }
            diagnostic_items.push(make_object_conversion_warning(object_handle, "int"));
            1
        }
        PhpValue::Resource(resource_handle) => resource_handle.get_resource_id(),
        PhpValue::Reference(php_reference) => {
            convert_to_int(&php_reference.get_value(), diagnostic_items)
        }
    }
}

/// `(float)$value`. A string is read as a float from its start, after
/// whitespace (`" 1.5abc"` is 1.5, `"abc"` is 0.0).
pub fn convert_to_float(
    php_value: &PhpValue,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> f64 {
    match php_value {
        PhpValue::Null | PhpValue::Uninitialized => 0.0,
        PhpValue::Bool(bool_value) => f64::from(u8::from(*bool_value)),
        PhpValue::Int(int_value) => *int_value as f64,
        PhpValue::Float(float_value) => *float_value,
        PhpValue::String(string_value) => {
            let string_byte_slice = string_value.get_byte_slice();
            let space_count = string_byte_slice
                .iter()
                .take_while(|current_byte| is_numeric_space(**current_byte))
                .count();
            parse_float_prefix(&string_byte_slice[space_count..]).0
        }
        PhpValue::Array(array_value) => {
            if array_value.is_empty() {
                0.0
            } else {
                1.0
            }
        }
        PhpValue::Object(object_handle) => {
            if let Some(cast_value) = cast_object_scalar(object_handle, ScalarCastKind::Float) {
                return convert_to_float(&cast_value, diagnostic_items);
            }
            diagnostic_items.push(make_object_conversion_warning(object_handle, "float"));
            1.0
        }
        PhpValue::Resource(resource_handle) => resource_handle.get_resource_id() as f64,
        PhpValue::Reference(php_reference) => {
            convert_to_float(&php_reference.get_value(), diagnostic_items)
        }
    }
}

/// `(string)$value`. Null and false are `""`, true is `"1"`, a float uses
/// the `precision` setting (see [`format_float`]), an array is `"Array"`
/// with a warning. An object needs the engine (`__toString()`).
pub fn convert_to_string(
    php_value: &PhpValue,
    runtime_setting: &RuntimeSetting,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> Result<PhpString, StringConversionError> {
    Ok(match php_value {
        PhpValue::Null | PhpValue::Uninitialized | PhpValue::Bool(false) => {
            PhpString::create_empty()
        }
        PhpValue::Bool(true) => PhpString::from("1"),
        PhpValue::Int(int_value) => PhpString::from(int_value.to_string()),
        PhpValue::Float(float_value) => PhpString::from(convert_float_to_string(
            *float_value,
            runtime_setting,
            diagnostic_items,
        )),
        PhpValue::String(string_value) => string_value.clone(),
        PhpValue::Array(_) => {
            diagnostic_items.push(RuntimeDiagnostic::create_warning(
                "Array to string conversion",
            ));
            PhpString::from("Array")
        }
        PhpValue::Object(object_handle) => {
            return Err(StringConversionError::ObjectNeedsMethod(
                object_handle.clone(),
            ));
        }
        PhpValue::Resource(resource_handle) => PhpString::from(format!(
            "Resource id #{}",
            resource_handle.get_resource_id()
        )),
        PhpValue::Reference(php_reference) => {
            return convert_to_string(
                &php_reference.get_value(),
                runtime_setting,
                diagnostic_items,
            );
        }
    })
}

/// A float as `echo` prints it: `precision` digits, and a warning for NAN.
pub fn convert_float_to_string(
    float_value: f64,
    runtime_setting: &RuntimeSetting,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> String {
    let float_text = format_float(float_value, runtime_setting.precision);
    if float_value.is_nan() {
        diagnostic_items.push(make_nan_coercion_warning("string"));
    }
    float_text
}

/// `(int)` of a float (php-src's `zend_dval_to_lval()`).
pub fn convert_float_to_int(
    float_value: f64,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> i64 {
    if !float_value.is_finite() {
        diagnostic_items.push(make_out_of_range_warning(float_value));
        return 0;
    }
    if !check_float_fits_int(float_value) {
        diagnostic_items.push(make_out_of_range_warning(float_value));
        return wrap_float_to_int(float_value);
    }
    float_value as i64
}

/// Whether a float is within the int range, `-2^63 <= f < 2^63`.
pub fn check_float_fits_int(float_value: f64) -> bool {
    (-9223372036854775808.0..9223372036854775808.0).contains(&float_value)
}

/// The float modulo 2^64, as a signed int (php-src's
/// `zend_dval_to_lval_slow()`). Only for finite, out-of-range whole values.
fn wrap_float_to_int(float_value: f64) -> i64 {
    let two_pow_64 = 18446744073709551616.0_f64;
    let mut remainder_value = float_value % two_pow_64;
    if remainder_value < 0.0 {
        remainder_value += two_pow_64;
    }
    // `as u64` saturates at u64::MAX; a remainder can't exceed it.
    (remainder_value as u64) as i64
}

/// A float read from a numeric string, capped to the int range
/// (php-src's `zend_dval_to_lval_cap()`).
fn cap_float_to_int(float_value: f64) -> i64 {
    if !float_value.is_finite() {
        0
    } else if !check_float_fits_int(float_value) {
        if float_value > 0.0 {
            i64::MAX
        } else {
            i64::MIN
        }
    } else {
        float_value as i64
    }
}

fn make_out_of_range_warning(float_value: f64) -> RuntimeDiagnostic {
    RuntimeDiagnostic::create_warning(format!(
        "The float {} is not representable as an int, cast occurred",
        format_float(float_value, -1)
    ))
}

fn make_nan_coercion_warning(type_name: &str) -> RuntimeDiagnostic {
    RuntimeDiagnostic::create_warning(format!("unexpected NAN value was coerced to {type_name}"))
}

fn make_object_conversion_warning(
    object_handle: &ObjectHandle,
    type_name: &str,
) -> RuntimeDiagnostic {
    RuntimeDiagnostic::create_warning(format!(
        "Object of class {} could not be converted to {type_name}",
        object_handle.get_display_class_name()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cast_to_int(php_value: PhpValue) -> (i64, Vec<RuntimeDiagnostic>) {
        let mut diagnostic_items = Vec::new();
        let int_value = convert_to_int(&php_value, &mut diagnostic_items);
        (int_value, diagnostic_items)
    }

    #[test]
    fn test_float_to_int_wrap() {
        let (int_value, diagnostic_items) = cast_to_int(PhpValue::Float(1e20));
        assert_eq!(int_value, 7766279631452241920);
        assert_eq!(
            diagnostic_items[0].diagnostic_message,
            "The float 1.0E+20 is not representable as an int, cast occurred"
        );
        assert_eq!(cast_to_int(PhpValue::Float(-1e20)).0, -7766279631452241920);
        assert_eq!(
            cast_to_int(PhpValue::Float(9.223372036854776e18)).0,
            i64::MIN
        );
        assert_eq!(cast_to_int(PhpValue::Float(f64::NAN)).0, 0);
        assert_eq!(cast_to_int(PhpValue::Float(-1.9)), (-1, Vec::new()));
    }

    #[test]
    fn test_string_to_int() {
        for (text_slice, expected_value) in [
            ("1abc", 1),
            ("abc", 0),
            (" 1", 1),
            ("1e1", 10),
            ("0x1A", 0),
            ("9223372036854775808", i64::MAX),
            ("-9223372036854775809", i64::MIN),
            (".5", 0),
            ("1e1000", 0),
        ] {
            assert_eq!(
                cast_to_int(PhpValue::from(text_slice)),
                (expected_value, Vec::new()),
                "{text_slice:?}"
            );
        }
    }

    #[test]
    fn test_string_to_float() {
        let mut diagnostic_items = Vec::new();
        for (text_slice, expected_value) in [
            ("\x0b1", 1.0),
            (" -1e2x", -100.0),
            ("+.5e1", 5.0),
            ("1.e3", 1000.0),
            ("1e", 1.0),
            (".e1", 0.0),
            ("--1", 0.0),
            ("1e1000", f64::INFINITY),
        ] {
            assert_eq!(
                convert_to_float(&PhpValue::from(text_slice), &mut diagnostic_items),
                expected_value,
                "{text_slice:?}"
            );
        }
    }

    #[test]
    fn test_to_string() {
        let runtime_setting = RuntimeSetting::default();
        let mut diagnostic_items = Vec::new();
        let mut cast_to_text = |php_value: PhpValue| {
            convert_to_string(&php_value, &runtime_setting, &mut diagnostic_items)
                .unwrap()
                .convert_to_lossy_text()
        };
        assert_eq!(cast_to_text(PhpValue::Float(0.1 + 0.2)), "0.3");
        assert_eq!(cast_to_text(PhpValue::Bool(true)), "1");
        assert_eq!(cast_to_text(PhpValue::Bool(false)), "");
        assert_eq!(cast_to_text(PhpValue::Int(-5)), "-5");
        assert_eq!(cast_to_text(PhpValue::Float(f64::NAN)), "NAN");
        assert_eq!(
            diagnostic_items[0].diagnostic_message,
            "unexpected NAN value was coerced to string"
        );
    }
}
