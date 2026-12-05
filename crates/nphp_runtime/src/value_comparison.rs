//! Comparing values: PHP's `==`, `===`, `<=>` and `<`.
//!
//! [`compare_value_pair`] is php-src's `zend_compare()`, the rule behind `==`,
//! `<=>`, `<`, `>`, `sort()` and friends. The main cases, in PHP 8:
//!
//! - numbers compare as numbers (an int and a float as floats);
//! - a number and a string compare as numbers when the string is numeric
//!   (`1 == "1.0"`), and as strings otherwise (`0 == "abc"` is false);
//! - two numeric strings compare as numbers (`"10" == "1e1"`), other
//!   strings byte by byte;
//! - null and bool compare as bools against anything, except that null
//!   against a string compares with `""`;
//! - arrays compare by count, then element by element by key;
//!   arrays are greater than anything except null and bool;
//! - NAN is never equal to anything, and `NAN < x` is false.
//!
//! When two values can't be ordered (two arrays with different keys,
//! objects of different classes), the result is 1, as in PHP.

use std::cmp::Ordering;

use crate::float_format::format_float;
use crate::numeric_string::{NumericValue, parse_numeric_string};
use crate::php_array::{ArrayKey, PhpArray};
use crate::php_object::ObjectHandle;
use crate::php_string::PhpString;
use crate::php_value::PhpValue;
use crate::runtime_diagnostic::RuntimeDiagnostic;
use crate::value_conversion::{RuntimeSetting, convert_to_bool, convert_to_float, convert_to_int};

/// Deeper nesting than this is treated as uncomparable (PHP stops with
/// "Nesting level too deep - recursive dependency?").
const MAX_COMPARE_DEPTH: u32 = 256;

/// `$left <=> $right`: -1, 0 or 1.
pub fn compare_value_pair(
    left_value: &PhpValue,
    right_value: &PhpValue,
    runtime_setting: &RuntimeSetting,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> i32 {
    compare_nested_pair(
        left_value,
        right_value,
        runtime_setting,
        diagnostic_items,
        0,
        &mut |_| None,
    )
}

/// [`compare_value_pair`] with the engine's `__toString()`: an object
/// compared with a string, at any depth inside arrays and objects, is
/// its string when `convert_object_text` gives one (php-src's
/// `cast_object` to `IS_STRING`), and uncomparable when it gives `None`.
pub fn compare_value_pair_with_text(
    left_value: &PhpValue,
    right_value: &PhpValue,
    runtime_setting: &RuntimeSetting,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
    convert_object_text: &mut dyn FnMut(&ObjectHandle) -> Option<PhpString>,
) -> i32 {
    compare_nested_pair(
        left_value,
        right_value,
        runtime_setting,
        diagnostic_items,
        0,
        convert_object_text,
    )
}

/// `$left == $right`.
pub fn check_loose_equality(
    left_value: &PhpValue,
    right_value: &PhpValue,
    runtime_setting: &RuntimeSetting,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> bool {
    compare_value_pair(left_value, right_value, runtime_setting, diagnostic_items) == 0
}

/// `$left < $right`. (`$a > $b` is `$b < $a`, as PHP compiles it.)
pub fn check_less_than(
    left_value: &PhpValue,
    right_value: &PhpValue,
    runtime_setting: &RuntimeSetting,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> bool {
    compare_value_pair(left_value, right_value, runtime_setting, diagnostic_items) < 0
}

/// `$left === $right`: same type and same value; arrays need the same
/// key/value pairs in the same order with identical values; objects must
/// be the same object.
pub fn check_strict_identity(left_value: &PhpValue, right_value: &PhpValue) -> bool {
    match (left_value, right_value) {
        (PhpValue::Reference(left_reference), _) => {
            check_strict_identity(&left_reference.get_value(), right_value)
        }
        (_, PhpValue::Reference(right_reference)) => {
            check_strict_identity(left_value, &right_reference.get_value())
        }
        (PhpValue::Null, PhpValue::Null) => true,
        (PhpValue::Bool(left_bool), PhpValue::Bool(right_bool)) => left_bool == right_bool,
        (PhpValue::Int(left_int), PhpValue::Int(right_int)) => left_int == right_int,
        (PhpValue::Float(left_float), PhpValue::Float(right_float)) => left_float == right_float,
        (PhpValue::String(left_string), PhpValue::String(right_string)) => {
            left_string == right_string
        }
        (PhpValue::Array(left_array), PhpValue::Array(right_array)) => {
            check_array_identity(left_array, right_array)
        }
        (PhpValue::Object(left_object), PhpValue::Object(right_object)) => {
            left_object.is_same_object(right_object)
        }
        (PhpValue::Resource(left_resource), PhpValue::Resource(right_resource)) => {
            left_resource.is_same_resource(right_resource)
        }
        _ => false,
    }
}

fn compare_nested_pair(
    left_value: &PhpValue,
    right_value: &PhpValue,
    runtime_setting: &RuntimeSetting,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
    nesting_depth: u32,
    convert_object_text: &mut dyn FnMut(&ObjectHandle) -> Option<PhpString>,
) -> i32 {
    use PhpValue as V;
    match (left_value, right_value) {
        (V::Reference(left_reference), _) => compare_nested_pair(
            &left_reference.get_value(),
            right_value,
            runtime_setting,
            diagnostic_items,
            nesting_depth,
            convert_object_text,
        ),
        (_, V::Reference(right_reference)) => compare_nested_pair(
            left_value,
            &right_reference.get_value(),
            runtime_setting,
            diagnostic_items,
            nesting_depth,
            convert_object_text,
        ),
        (V::Int(left_int), V::Int(right_int)) => order_to_int(left_int.cmp(right_int)),
        (V::Float(left_float), V::Int(right_int)) => {
            compare_float_pair(*left_float, *right_int as f64)
        }
        (V::Int(left_int), V::Float(right_float)) => {
            compare_float_pair(*left_int as f64, *right_float)
        }
        (V::Float(left_float), V::Float(right_float)) => {
            compare_float_pair(*left_float, *right_float)
        }
        (V::Array(left_array), V::Array(right_array)) => compare_array_pair(
            left_array,
            right_array,
            runtime_setting,
            diagnostic_items,
            nesting_depth,
            convert_object_text,
        ),
        (V::Null | V::Bool(false), V::Null | V::Bool(false)) | (V::Bool(true), V::Bool(true)) => 0,
        (V::Null, V::Bool(true)) => -1,
        (V::Bool(true), V::Null) => 1,
        (V::String(left_string), V::String(right_string)) => {
            compare_string_pair(left_string, right_string)
        }
        (V::Null, V::String(right_string)) => -i32::from(!right_string.is_empty()),
        (V::String(left_string), V::Null) => i32::from(!left_string.is_empty()),
        (V::Int(left_int), V::String(right_string)) => {
            compare_int_to_string(*left_int, right_string)
        }
        (V::String(left_string), V::Int(right_int)) => {
            -compare_int_to_string(*right_int, left_string)
        }
        (V::Float(left_float), V::String(right_string)) => {
            if left_float.is_nan() {
                1
            } else {
                compare_float_to_string(
                    *left_float,
                    right_string,
                    runtime_setting,
                    diagnostic_items,
                )
            }
        }
        (V::String(left_string), V::Float(right_float)) => {
            if right_float.is_nan() {
                1
            } else {
                -compare_float_to_string(
                    *right_float,
                    left_string,
                    runtime_setting,
                    diagnostic_items,
                )
            }
        }
        (V::Object(_), V::Null) => 1,
        (V::Null, V::Object(_)) => -1,
        (V::Object(left_object), V::Object(right_object)) => compare_object_pair(
            left_object,
            right_object,
            runtime_setting,
            diagnostic_items,
            nesting_depth,
            convert_object_text,
        ),
        (V::Object(left_object), _) => compare_object_to_scalar(
            left_object,
            right_value,
            true,
            runtime_setting,
            diagnostic_items,
            convert_object_text,
        ),
        (_, V::Object(right_object)) => compare_object_to_scalar(
            right_object,
            left_value,
            false,
            runtime_setting,
            diagnostic_items,
            convert_object_text,
        ),
        _ => compare_mixed_pair(left_value, right_value, runtime_setting, diagnostic_items),
    }
}

/// The remaining pairs of `zend_compare()`: a bool or null against a
/// number or array, a number against an array, and NAN.
fn compare_mixed_pair(
    left_value: &PhpValue,
    right_value: &PhpValue,
    runtime_setting: &RuntimeSetting,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> i32 {
    let is_nan_value = |php_value: &PhpValue| matches!(php_value, PhpValue::Float(float_value) if float_value.is_nan());
    let is_falsy_kind =
        |php_value: &PhpValue| matches!(php_value, PhpValue::Null | PhpValue::Bool(false));
    let is_true_value = |php_value: &PhpValue| matches!(php_value, PhpValue::Bool(true));
    // Bool conversion here never warns in PHP: NAN is handled first.
    let mut silent_diagnostic_items = Vec::new();
    if is_nan_value(left_value) || is_nan_value(right_value) {
        if is_falsy_kind(left_value) {
            return -1;
        }
        if is_true_value(left_value) || is_true_value(right_value) {
            return 0;
        }
        if is_falsy_kind(right_value) {
            return 1;
        }
        // php-src leaves an array as it is here, and then an array is
        // greater than anything.
        if matches!(left_value, PhpValue::Array(_)) {
            return 1;
        }
        if matches!(right_value, PhpValue::Array(_)) {
            return -1;
        }
        // NAN against an int: compare as numbers, which never says
        // "equal".
        let left_number = convert_to_number_silently(left_value);
        let right_number = convert_to_number_silently(right_value);
        return compare_nested_pair(
            &left_number,
            &right_number,
            runtime_setting,
            diagnostic_items,
            0,
            &mut |_| None,
        );
    }
    if is_falsy_kind(left_value) {
        return if convert_to_bool(right_value, &mut silent_diagnostic_items) {
            -1
        } else {
            0
        };
    }
    if is_true_value(left_value) {
        return if convert_to_bool(right_value, &mut silent_diagnostic_items) {
            0
        } else {
            1
        };
    }
    if is_falsy_kind(right_value) {
        return if convert_to_bool(left_value, &mut silent_diagnostic_items) {
            1
        } else {
            0
        };
    }
    if is_true_value(right_value) {
        return if convert_to_bool(left_value, &mut silent_diagnostic_items) {
            0
        } else {
            -1
        };
    }
    // A number against an array: the array is always greater.
    if matches!(left_value, PhpValue::Array(_)) {
        return 1;
    }
    if matches!(right_value, PhpValue::Array(_)) {
        return -1;
    }
    // A resource is its id, against anything else that is left.
    if matches!(left_value, PhpValue::Resource(_)) || matches!(right_value, PhpValue::Resource(_)) {
        let left_number = convert_to_number_silently(left_value);
        let right_number = convert_to_number_silently(right_value);
        return compare_nested_pair(
            &left_number,
            &right_number,
            runtime_setting,
            diagnostic_items,
            0,
            &mut |_| None,
        );
    }
    1
}

/// php-src's `_zendi_convert_scalar_to_number_silent()` for the values
/// that reach it: ints and floats stay, arrays become 0 or 1, a resource
/// is its id, a string is the number it starts with.
fn convert_to_number_silently(php_value: &PhpValue) -> PhpValue {
    let mut silent_diagnostic_items = Vec::new();
    match php_value {
        PhpValue::Int(_) | PhpValue::Float(_) => php_value.clone(),
        PhpValue::Array(_) | PhpValue::Resource(_) => {
            PhpValue::Int(convert_to_int(php_value, &mut silent_diagnostic_items))
        }
        PhpValue::String(string_value) => {
            match parse_numeric_string(string_value.get_byte_slice(), true) {
                Some(numeric_parse) => match numeric_parse.numeric_value {
                    NumericValue::Int(int_value) => PhpValue::Int(int_value),
                    NumericValue::Float(float_value) => PhpValue::Float(float_value),
                },
                None => PhpValue::Int(0),
            }
        }
        _ => PhpValue::Float(convert_to_float(php_value, &mut silent_diagnostic_items)),
    }
}

/// `ZEND_THREEWAY_COMPARE` on floats: NAN compares as 1 (not less, not
/// equal).
fn compare_float_pair(left_float: f64, right_float: f64) -> i32 {
    if left_float == right_float {
        0
    } else if left_float < right_float {
        -1
    } else {
        1
    }
}

fn order_to_int(value_order: Ordering) -> i32 {
    match value_order {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

/// Byte-by-byte comparison, shorter first on a common prefix
/// (`zend_binary_strcmp()`).
fn compare_byte_slice_pair(left_byte_slice: &[u8], right_byte_slice: &[u8]) -> i32 {
    order_to_int(left_byte_slice.cmp(right_byte_slice))
}

/// Two strings: as numbers when both are numeric, else as bytes
/// (`zendi_smart_strcmp()`).
fn compare_string_pair(left_string: &PhpString, right_string: &PhpString) -> i32 {
    let left_byte_slice = left_string.get_byte_slice();
    let right_byte_slice = right_string.get_byte_slice();
    let (Some(left_parse), Some(right_parse)) = (
        parse_numeric_string(left_byte_slice, false),
        parse_numeric_string(right_byte_slice, false),
    ) else {
        return compare_byte_slice_pair(left_byte_slice, right_byte_slice);
    };
    let left_float = read_float_of(left_parse.numeric_value);
    let right_float = read_float_of(right_parse.numeric_value);
    if left_parse.overflow_sign != 0
        && left_parse.overflow_sign == right_parse.overflow_sign
        && left_float - right_float == 0.0
    {
        // Both overflowed the same way; as floats they could look equal
        // while the digits differ.
        return compare_byte_slice_pair(left_byte_slice, right_byte_slice);
    }
    match (left_parse.numeric_value, right_parse.numeric_value) {
        (NumericValue::Int(left_int), NumericValue::Int(right_int)) => {
            order_to_int(left_int.cmp(&right_int))
        }
        (NumericValue::Int(left_int), NumericValue::Float(_)) => {
            if right_parse.overflow_sign != 0 {
                return -i32::from(right_parse.overflow_sign);
            }
            normalize_float_difference(left_int as f64 - right_float)
        }
        (NumericValue::Float(_), NumericValue::Int(right_int)) => {
            if left_parse.overflow_sign != 0 {
                return i32::from(left_parse.overflow_sign);
            }
            normalize_float_difference(left_float - right_int as f64)
        }
        (NumericValue::Float(_), NumericValue::Float(_)) => {
            if left_float == right_float && !left_float.is_finite() {
                return compare_byte_slice_pair(left_byte_slice, right_byte_slice);
            }
            normalize_float_difference(left_float - right_float)
        }
    }
}

/// `ZEND_NORMALIZE_BOOL` on a difference: NAN counts as 0 here, as the C
/// macro's `> 0` and `< 0` tests are both false for it.
fn normalize_float_difference(float_difference: f64) -> i32 {
    if float_difference > 0.0 {
        1
    } else if float_difference < 0.0 {
        -1
    } else {
        0
    }
}

fn read_float_of(numeric_value: NumericValue) -> f64 {
    match numeric_value {
        NumericValue::Int(int_value) => int_value as f64,
        NumericValue::Float(float_value) => float_value,
    }
}

/// An int against a string (`compare_long_to_string()`).
fn compare_int_to_string(int_value: i64, string_value: &PhpString) -> i32 {
    match parse_numeric_string(string_value.get_byte_slice(), false)
        .map(|numeric_parse| numeric_parse.numeric_value)
    {
        Some(NumericValue::Int(string_int)) => order_to_int(int_value.cmp(&string_int)),
        Some(NumericValue::Float(string_float)) => {
            compare_float_pair(int_value as f64, string_float)
        }
        None => compare_byte_slice_pair(
            int_value.to_string().as_bytes(),
            string_value.get_byte_slice(),
        ),
    }
}

/// A float (not NAN) against a string (`compare_double_to_string()`); a
/// non-numeric string compares with the float as `echo` prints it.
fn compare_float_to_string(
    float_value: f64,
    string_value: &PhpString,
    runtime_setting: &RuntimeSetting,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> i32 {
    let _ = diagnostic_items;
    match parse_numeric_string(string_value.get_byte_slice(), false)
        .map(|numeric_parse| numeric_parse.numeric_value)
    {
        Some(NumericValue::Int(string_int)) => compare_float_pair(float_value, string_int as f64),
        Some(NumericValue::Float(string_float)) => compare_float_pair(float_value, string_float),
        None => compare_byte_slice_pair(
            format_float(float_value, runtime_setting.precision).as_bytes(),
            string_value.get_byte_slice(),
        ),
    }
}

/// Two arrays (`zend_compare_symbol_tables()`): the one with more elements
/// is greater; else each key of the left one is looked up in the right
/// one, a missing key makes them uncomparable (1), and the first
/// difference between values decides.
fn compare_array_pair(
    left_array: &PhpArray,
    right_array: &PhpArray,
    runtime_setting: &RuntimeSetting,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
    nesting_depth: u32,
    convert_object_text: &mut dyn FnMut(&ObjectHandle) -> Option<PhpString>,
) -> i32 {
    if left_array.is_same_storage(right_array) {
        return 0;
    }
    if nesting_depth >= MAX_COMPARE_DEPTH {
        return 1;
    }
    let left_length = left_array.get_length();
    let right_length = right_array.get_length();
    if left_length != right_length {
        return if left_length > right_length { 1 } else { -1 };
    }
    for (array_key, left_element) in left_array.iterate_entry_items() {
        let Some(right_element) = right_array.get_value(&array_key) else {
            return 1;
        };
        let element_result = compare_nested_pair(
            left_element,
            right_element,
            runtime_setting,
            diagnostic_items,
            nesting_depth + 1,
            convert_object_text,
        );
        if element_result != 0 {
            return element_result;
        }
    }
    0
}

/// `===` on arrays: the same pairs in the same order, values identical.
fn check_array_identity(left_array: &PhpArray, right_array: &PhpArray) -> bool {
    if left_array.is_same_storage(right_array) {
        return true;
    }
    if left_array.get_length() != right_array.get_length() {
        return false;
    }
    left_array
        .iterate_entry_items()
        .zip(right_array.iterate_entry_items())
        .all(|((left_key, left_element), (right_key, right_element))| {
            left_key == right_key && check_strict_identity(left_element, right_element)
        })
}

/// Two objects: the same object is equal; objects of different classes
/// are uncomparable; otherwise their properties compare like arrays.
fn compare_object_pair(
    left_object: &ObjectHandle,
    right_object: &ObjectHandle,
    runtime_setting: &RuntimeSetting,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
    nesting_depth: u32,
    convert_object_text: &mut dyn FnMut(&ObjectHandle) -> Option<PhpString>,
) -> i32 {
    if left_object.is_same_object(right_object) {
        return 0;
    }
    if left_object.is_uncomparable() || right_object.is_uncomparable() {
        return 1;
    }
    if let (Some(left_payload), Some(right_payload)) = (
        left_object.get_native_payload(),
        right_object.get_native_payload(),
    ) && let Some(payload_result) =
        left_payload.compare_payload(right_payload.as_ref(), diagnostic_items)
    {
        return payload_result;
    }
    let left_class = left_object.get_class_name();
    let right_class = right_object.get_class_name();
    if !left_class
        .get_byte_slice()
        .eq_ignore_ascii_case(right_class.get_byte_slice())
    {
        return 1;
    }
    if let (Some(left_payload), Some(right_payload)) = (
        left_object.get_native_payload(),
        right_object.get_native_payload(),
    ) && let (Some(left_entries), Some(right_entries)) = (
        left_payload.collect_compared_entries(),
        right_payload.collect_compared_entries(),
    ) {
        return compare_array_pair(
            &left_entries,
            &right_entries,
            runtime_setting,
            diagnostic_items,
            nesting_depth + 1,
            convert_object_text,
        );
    }
    // php-src's `zend_std_compare_objects()`: a property uninitialized in
    // both is skipped; in only one, the objects are uncomparable.
    let mut left_table = left_object.get_property_table();
    let mut right_table = right_object.get_property_table();
    let uninitialized_key_items: Vec<ArrayKey> = left_table
        .iterate_entry_items()
        .filter(|(_, property_value)| matches!(property_value, PhpValue::Uninitialized))
        .map(|(property_key, _)| property_key)
        .collect();
    for property_key in uninitialized_key_items {
        if !matches!(
            right_table.get_value(&property_key),
            Some(PhpValue::Uninitialized)
        ) {
            return 1;
        }
        left_table.remove_value(&property_key);
        right_table.remove_value(&property_key);
    }
    if right_table
        .iterate_entry_items()
        .any(|(_, property_value)| matches!(property_value, PhpValue::Uninitialized))
    {
        return 1;
    }
    compare_array_pair(
        &left_table,
        &right_table,
        runtime_setting,
        diagnostic_items,
        nesting_depth + 1,
        convert_object_text,
    )
}

/// An object against a non-null scalar or array: the object is converted
/// to the other value's type. Ints and floats warn and use 1; bools use
/// true. A string is the object's `__toString()`, which only the engine
/// can run (`convert_object_text`); without one, and against an array,
/// the result is "uncomparable".
fn compare_object_to_scalar(
    object_handle: &ObjectHandle,
    other_value: &PhpValue,
    is_object_left: bool,
    runtime_setting: &RuntimeSetting,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
    convert_object_text: &mut dyn FnMut(&ObjectHandle) -> Option<PhpString>,
) -> i32 {
    if object_handle.is_uncomparable() && !matches!(other_value, PhpValue::Bool(_)) {
        return 1;
    }
    let cast_kind = match other_value {
        PhpValue::Bool(_) => Some(crate::php_object::ScalarCastKind::Bool),
        PhpValue::Int(_) => Some(crate::php_object::ScalarCastKind::Int),
        PhpValue::Float(_) => Some(crate::php_object::ScalarCastKind::Float),
        _ => None,
    };
    let cast_value = cast_kind
        .and_then(|cast_kind| crate::php_object::cast_object_scalar(object_handle, cast_kind));
    let converted_value = match (cast_value, other_value) {
        (Some(cast_value), _) => cast_value,
        (None, PhpValue::Bool(_)) => PhpValue::Bool(true),
        (None, PhpValue::Int(_)) => {
            diagnostic_items.push(RuntimeDiagnostic {
                diagnostic_level: crate::runtime_diagnostic::DiagnosticLevel::Notice,
                diagnostic_message: format!(
                    "Object of class {} could not be converted to int",
                    object_handle.get_display_class_name()
                ),
            });
            PhpValue::Int(1)
        }
        (None, PhpValue::Float(_)) => {
            diagnostic_items.push(RuntimeDiagnostic {
                diagnostic_level: crate::runtime_diagnostic::DiagnosticLevel::Notice,
                diagnostic_message: format!(
                    "Object of class {} could not be converted to float",
                    object_handle.get_display_class_name()
                ),
            });
            PhpValue::Float(1.0)
        }
        (None, PhpValue::String(other_string)) => {
            let Some(object_text) = convert_object_text(object_handle) else {
                return if is_object_left { 1 } else { -1 };
            };
            return if is_object_left {
                compare_string_pair(&object_text, other_string)
            } else {
                compare_string_pair(other_string, &object_text)
            };
        }
        _ => return if is_object_left { 1 } else { -1 },
    };
    if is_object_left {
        compare_value_pair(
            &converted_value,
            other_value,
            runtime_setting,
            diagnostic_items,
        )
    } else {
        compare_value_pair(
            other_value,
            &converted_value,
            runtime_setting,
            diagnostic_items,
        )
    }
}
