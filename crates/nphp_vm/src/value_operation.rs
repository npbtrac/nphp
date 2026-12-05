//! PHP's operators on values: arithmetic, concatenation, bitwise,
//! comparison, `!`, `~`, unary minus, and `++`/`--`.
//!
//! Each follows php-src's `zend_operators.c` in PHP 8.5:
//!
//! - numbers and numeric strings work as numbers; a leading-numeric string
//!   (`"12abc"`) works with the warning "A non-numeric value encountered";
//!   any other string, and arrays (except `array + array`), throw a
//!   `TypeError`: "Unsupported operand types: string + int";
//! - `%`, `<<`, `>>`, `&`, `|`, `^` and `~` work on ints; a float with a
//!   fraction becomes an int with the deprecation "Implicit conversion from
//!   float 1.5 to int loses precision";
//! - `&`, `|`, `^` and `~` on strings work byte by byte;
//! - int results that overflow become floats.

use nphp_compiler::bytecode::{BinaryOperator, StepKind, UnaryOperator};
use nphp_runtime::float_format::format_float;
use nphp_runtime::int_arithmetic::{add_int_pair, multiply_int_pair, subtract_int_pair};
use nphp_runtime::numeric_string::{NumericValue, parse_numeric_string};
use nphp_runtime::php_object::{ScalarCastKind, cast_object_scalar};
use nphp_runtime::value_comparison::{
    check_less_than, check_loose_equality, check_strict_identity, compare_value_pair,
};
use nphp_runtime::value_conversion::{
    check_float_fits_int, convert_float_to_int, convert_to_bool, convert_to_string,
};
use nphp_runtime::{PhpArray, PhpString, PhpValue, RuntimeDiagnostic, RuntimeSetting};

/// An exception or error the operation throws (`TypeError`,
/// `DivisionByZeroError`, ...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThrownError {
    pub class_name: &'static str,
    pub error_message: String,
}

impl ThrownError {
    pub fn create_error(class_name: &'static str, error_message: impl Into<String>) -> Self {
        Self {
            class_name,
            error_message: error_message.into(),
        }
    }
}

/// A number read from an operand.
#[derive(Debug, Clone, Copy, PartialEq)]
enum NumberValue {
    Int(i64),
    Float(f64),
}

/// `left op right`.
pub fn compute_binary_operation(
    binary_operator: BinaryOperator,
    left_value: &PhpValue,
    right_value: &PhpValue,
    runtime_setting: &RuntimeSetting,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> Result<PhpValue, ThrownError> {
    use BinaryOperator as B;
    // An object that casts itself (php-src's `cast_object` handler):
    // arithmetic reads it as a number, the int operators as an int.
    if matches!(left_value, PhpValue::Object(_)) || matches!(right_value, PhpValue::Object(_)) {
        let cast_kind = match binary_operator {
            B::Add | B::Subtract | B::Multiply | B::Divide | B::Power => {
                Some(ScalarCastKind::Number)
            }
            B::Modulo | B::ShiftLeft | B::ShiftRight | B::BitAnd | B::BitOr | B::BitXor => {
                Some(ScalarCastKind::Int)
            }
            B::Concat => Some(ScalarCastKind::String),
            _ => None,
        };
        let cast_operand = |php_value: &PhpValue| match (php_value, cast_kind) {
            (PhpValue::Object(object_handle), Some(cast_kind)) => {
                cast_object_scalar(object_handle, cast_kind)
            }
            _ => None,
        };
        let (left_cast, right_cast) = (cast_operand(left_value), cast_operand(right_value));
        if left_cast.is_some() || right_cast.is_some() {
            return compute_binary_operation(
                binary_operator,
                left_cast.as_ref().unwrap_or(left_value),
                right_cast.as_ref().unwrap_or(right_value),
                runtime_setting,
                diagnostic_items,
            );
        }
    }
    if let (PhpValue::Int(left_int), PhpValue::Int(right_int)) = (left_value, right_value) {
        match binary_operator {
            B::Add => return Ok(add_int_pair(*left_int, *right_int)),
            B::Subtract => return Ok(subtract_int_pair(*left_int, *right_int)),
            B::Multiply => return Ok(multiply_int_pair(*left_int, *right_int)),
            B::Modulo => {
                if *right_int == 0 {
                    return Err(ThrownError::create_error(
                        "DivisionByZeroError",
                        "Modulo by zero",
                    ));
                }
                return Ok(PhpValue::Int(left_int.checked_rem(*right_int).unwrap_or(0)));
            }
            B::BitAnd => return Ok(PhpValue::Int(*left_int & *right_int)),
            B::BitOr => return Ok(PhpValue::Int(*left_int | *right_int)),
            B::BitXor => return Ok(PhpValue::Int(*left_int ^ *right_int)),
            B::Equal | B::Identical => return Ok(PhpValue::Bool(*left_int == *right_int)),
            B::NotEqual | B::NotIdentical => return Ok(PhpValue::Bool(*left_int != *right_int)),
            B::Less => return Ok(PhpValue::Bool(*left_int < *right_int)),
            B::LessEqual => return Ok(PhpValue::Bool(*left_int <= *right_int)),
            B::Spaceship => {
                return Ok(PhpValue::Int(match left_int.cmp(right_int) {
                    std::cmp::Ordering::Less => -1,
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => 1,
                }));
            }
            _ => {}
        }
    }
    Ok(match binary_operator {
        B::Add => {
            if let (PhpValue::Array(left_array), PhpValue::Array(right_array)) =
                (left_value, right_value)
            {
                return Ok(PhpValue::Array(merge_array_union(left_array, right_array)));
            }
            let (left_number, right_number) =
                read_number_pair(binary_operator, left_value, right_value, diagnostic_items)?;
            match (left_number, right_number) {
                (NumberValue::Int(left_int), NumberValue::Int(right_int)) => {
                    add_int_pair(left_int, right_int)
                }
                _ => PhpValue::Float(read_float(left_number) + read_float(right_number)),
            }
        }
        B::Subtract => {
            let (left_number, right_number) =
                read_number_pair(binary_operator, left_value, right_value, diagnostic_items)?;
            match (left_number, right_number) {
                (NumberValue::Int(left_int), NumberValue::Int(right_int)) => {
                    subtract_int_pair(left_int, right_int)
                }
                _ => PhpValue::Float(read_float(left_number) - read_float(right_number)),
            }
        }
        B::Multiply => {
            let (left_number, right_number) =
                read_number_pair(binary_operator, left_value, right_value, diagnostic_items)?;
            match (left_number, right_number) {
                (NumberValue::Int(left_int), NumberValue::Int(right_int)) => {
                    multiply_int_pair(left_int, right_int)
                }
                _ => PhpValue::Float(read_float(left_number) * read_float(right_number)),
            }
        }
        B::Divide => {
            let (left_number, right_number) =
                read_number_pair(binary_operator, left_value, right_value, diagnostic_items)?;
            divide_number_pair(left_number, right_number)?
        }
        B::Power => {
            let (left_number, right_number) =
                read_number_pair(binary_operator, left_value, right_value, diagnostic_items)?;
            raise_number_power(left_number, right_number)
        }
        B::Modulo => {
            let (left_int, right_int) =
                read_int_pair(binary_operator, left_value, right_value, diagnostic_items)?;
            if right_int == 0 {
                return Err(ThrownError::create_error(
                    "DivisionByZeroError",
                    "Modulo by zero",
                ));
            }
            // PHP_INT_MIN % -1 would overflow; the result is 0.
            PhpValue::Int(left_int.checked_rem(right_int).unwrap_or(0))
        }
        B::ShiftLeft | B::ShiftRight => {
            let (left_int, right_int) =
                read_int_pair(binary_operator, left_value, right_value, diagnostic_items)?;
            shift_int_value(binary_operator == B::ShiftLeft, left_int, right_int)?
        }
        B::BitAnd | B::BitOr | B::BitXor => {
            if let (PhpValue::String(left_string), PhpValue::String(right_string)) =
                (left_value, right_value)
            {
                return Ok(PhpValue::String(combine_string_bits(
                    binary_operator,
                    left_string,
                    right_string,
                )));
            }
            let (left_int, right_int) =
                read_int_pair(binary_operator, left_value, right_value, diagnostic_items)?;
            PhpValue::Int(match binary_operator {
                B::BitAnd => left_int & right_int,
                B::BitOr => left_int | right_int,
                _ => left_int ^ right_int,
            })
        }
        B::Concat => {
            let mut left_string =
                convert_operand_to_string(left_value, runtime_setting, diagnostic_items)?;
            let right_string =
                convert_operand_to_string(right_value, runtime_setting, diagnostic_items)?;
            left_string.append_byte_slice(right_string.get_byte_slice());
            PhpValue::String(left_string)
        }
        B::LogicalXor => PhpValue::Bool(
            convert_to_bool(left_value, diagnostic_items)
                != convert_to_bool(right_value, diagnostic_items),
        ),
        B::Equal => PhpValue::Bool(check_loose_equality(
            left_value,
            right_value,
            runtime_setting,
            diagnostic_items,
        )),
        B::NotEqual => PhpValue::Bool(!check_loose_equality(
            left_value,
            right_value,
            runtime_setting,
            diagnostic_items,
        )),
        B::Identical => PhpValue::Bool(check_strict_identity(left_value, right_value)),
        B::NotIdentical => PhpValue::Bool(!check_strict_identity(left_value, right_value)),
        B::Less => PhpValue::Bool(check_less_than(
            left_value,
            right_value,
            runtime_setting,
            diagnostic_items,
        )),
        B::LessEqual => PhpValue::Bool(
            compare_value_pair(left_value, right_value, runtime_setting, diagnostic_items) <= 0,
        ),
        B::Spaceship => PhpValue::Int(i64::from(compare_value_pair(
            left_value,
            right_value,
            runtime_setting,
            diagnostic_items,
        ))),
    })
}

/// `op value`.
pub fn compute_unary_operation(
    unary_operator: UnaryOperator,
    php_value: &PhpValue,
    runtime_setting: &RuntimeSetting,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> Result<PhpValue, ThrownError> {
    match unary_operator {
        UnaryOperator::BoolNot => Ok(PhpValue::Bool(!convert_to_bool(
            php_value,
            diagnostic_items,
        ))),
        // PHP compiles `-$x` as `$x * -1` and `+$x` as `$x * 1`.
        UnaryOperator::Negate => compute_binary_operation(
            BinaryOperator::Multiply,
            php_value,
            &PhpValue::Int(-1),
            runtime_setting,
            diagnostic_items,
        ),
        UnaryOperator::Identity => compute_binary_operation(
            BinaryOperator::Multiply,
            php_value,
            &PhpValue::Int(1),
            runtime_setting,
            diagnostic_items,
        ),
        UnaryOperator::BitNot => match php_value.resolve_reference() {
            PhpValue::Int(int_value) => Ok(PhpValue::Int(!int_value)),
            PhpValue::Float(float_value) => Ok(PhpValue::Int(!convert_float_operand_to_int(
                float_value,
                diagnostic_items,
            ))),
            PhpValue::String(string_value) => Ok(PhpValue::String(PhpString::from(
                string_value
                    .get_byte_slice()
                    .iter()
                    .map(|current_byte| !current_byte)
                    .collect::<Vec<u8>>(),
            ))),
            other_value => Err(ThrownError::create_error(
                "TypeError",
                format!(
                    "Cannot perform bitwise not on {}",
                    other_value.get_type_name()
                ),
            )),
        },
    }
}

/// `++` / `--` on a value; returns the new value.
pub fn step_value(
    step_kind: StepKind,
    php_value: &PhpValue,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> Result<PhpValue, ThrownError> {
    if let PhpValue::Int(int_value) = php_value {
        return Ok(
            if matches!(step_kind, StepKind::PreIncrement | StepKind::PostIncrement) {
                add_int_pair(*int_value, 1)
            } else {
                subtract_int_pair(*int_value, 1)
            },
        );
    }
    let is_increment = matches!(step_kind, StepKind::PreIncrement | StepKind::PostIncrement);
    let step_word = if is_increment {
        "Increment"
    } else {
        "Decrement"
    };
    Ok(match php_value.resolve_reference() {
        PhpValue::Null | PhpValue::Uninitialized => {
            if is_increment {
                PhpValue::Int(1)
            } else {
                diagnostic_items.push(RuntimeDiagnostic::create_warning(
                    "Decrement on type null has no effect, this will change in the next major version of PHP",
                ));
                PhpValue::Null
            }
        }
        PhpValue::Bool(bool_value) => {
            diagnostic_items.push(RuntimeDiagnostic::create_warning(format!(
                "{step_word} on type bool has no effect, this will change in the next major version of PHP"
            )));
            PhpValue::Bool(bool_value)
        }
        PhpValue::Int(int_value) => {
            if is_increment {
                add_int_pair(int_value, 1)
            } else {
                subtract_int_pair(int_value, 1)
            }
        }
        PhpValue::Float(float_value) => PhpValue::Float(if is_increment {
            float_value + 1.0
        } else {
            float_value - 1.0
        }),
        PhpValue::String(string_value) => {
            step_string_value(is_increment, &string_value, diagnostic_items)
        }
        PhpValue::Array(_) => {
            return Err(ThrownError::create_error(
                "TypeError",
                format!("Cannot {} array", step_word.to_ascii_lowercase()),
            ));
        }
        // An object whose handler casts it to a number (SimpleXML) steps as
        // that number; any other object is a TypeError like a resource.
        PhpValue::Object(object_handle) => {
            if let Some(cast_value) = cast_object_scalar(&object_handle, ScalarCastKind::Number) {
                return step_value(step_kind, &cast_value, diagnostic_items);
            }
            return Err(ThrownError::create_error(
                "TypeError",
                format!(
                    "Cannot {} {}",
                    step_word.to_ascii_lowercase(),
                    php_value.get_type_name()
                ),
            ));
        }
        PhpValue::Resource(_) | PhpValue::Reference(_) => {
            return Err(ThrownError::create_error(
                "TypeError",
                format!(
                    "Cannot {} {}",
                    step_word.to_ascii_lowercase(),
                    php_value.get_type_name()
                ),
            ));
        }
    })
}

/// A value as a string for `.` and `echo`; objects need `__toString()`,
/// which comes with classes.
pub fn convert_operand_to_string(
    php_value: &PhpValue,
    runtime_setting: &RuntimeSetting,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> Result<PhpString, ThrownError> {
    convert_to_string(php_value, runtime_setting, diagnostic_items).map_err(|_| {
        ThrownError::create_error(
            "Error",
            format!(
                "Object of class {} could not be converted to string",
                php_value.get_type_name()
            ),
        )
    })
}

fn step_string_value(
    is_increment: bool,
    string_value: &PhpString,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> PhpValue {
    if let Some(numeric_parse) = parse_numeric_string(string_value.get_byte_slice(), false) {
        return match (numeric_parse.numeric_value, is_increment) {
            (NumericValue::Int(int_value), true) => add_int_pair(int_value, 1),
            (NumericValue::Int(int_value), false) => subtract_int_pair(int_value, 1),
            (NumericValue::Float(float_value), true) => PhpValue::Float(float_value + 1.0),
            (NumericValue::Float(float_value), false) => PhpValue::Float(float_value - 1.0),
        };
    }
    if !is_increment {
        if string_value.is_empty() {
            diagnostic_items.push(RuntimeDiagnostic::create_deprecation(
                "Decrement on empty string is deprecated as non-numeric",
            ));
            return PhpValue::Int(-1);
        }
        diagnostic_items.push(RuntimeDiagnostic::create_deprecation(
            "Decrement on non-numeric string has no effect and is deprecated",
        ));
        return PhpValue::String(string_value.clone());
    }
    diagnostic_items.push(RuntimeDiagnostic::create_deprecation(
        "Increment on non-numeric string is deprecated, use str_increment() instead",
    ));
    if string_value.is_empty() {
        return PhpValue::String(PhpString::from("1"));
    }
    PhpValue::String(PhpString::from(increment_string_bytes(
        string_value.get_byte_slice(),
    )))
}

/// Perl-style string increment (php-src's `increment_string()`):
/// `"a"` → `"b"`, `"Az"` → `"Ba"`, `"zz"` → `"aaa"`, `"a9"` → `"b0"`.
fn increment_string_bytes(string_byte_slice: &[u8]) -> Vec<u8> {
    #[derive(Clone, Copy)]
    enum CharClass {
        Lower,
        Upper,
        Digit,
    }
    let mut output_byte_items = string_byte_slice.to_vec();
    let mut last_class = None;
    let mut has_carry = false;
    for byte_index in (0..output_byte_items.len()).rev() {
        let current_byte = output_byte_items[byte_index];
        let (char_class, wrap_byte, first_byte) = match current_byte {
            b'a'..=b'z' => (CharClass::Lower, b'z', b'a'),
            b'A'..=b'Z' => (CharClass::Upper, b'Z', b'A'),
            b'0'..=b'9' => (CharClass::Digit, b'9', b'0'),
            _ => {
                has_carry = false;
                break;
            }
        };
        last_class = Some(char_class);
        if current_byte == wrap_byte {
            output_byte_items[byte_index] = first_byte;
            has_carry = true;
        } else {
            output_byte_items[byte_index] = current_byte + 1;
            has_carry = false;
            break;
        }
    }
    if has_carry {
        let prefix_byte = match last_class {
            Some(CharClass::Digit) => b'1',
            Some(CharClass::Upper) => b'A',
            _ => b'a',
        };
        output_byte_items.insert(0, prefix_byte);
    }
    output_byte_items
}

/// Reads both operands of an arithmetic operator as numbers, or throws
/// "Unsupported operand types".
fn read_number_pair(
    binary_operator: BinaryOperator,
    left_value: &PhpValue,
    right_value: &PhpValue,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> Result<(NumberValue, NumberValue), ThrownError> {
    let left_value = left_value.resolve_reference();
    let right_value = right_value.resolve_reference();
    let make_type_error = || {
        ThrownError::create_error(
            "TypeError",
            format!(
                "Unsupported operand types: {} {} {}",
                left_value.get_type_name(),
                binary_operator.get_operator_symbol(),
                right_value.get_type_name()
            ),
        )
    };
    let left_number =
        read_number_operand(&left_value, diagnostic_items).ok_or_else(make_type_error)?;
    let right_number =
        read_number_operand(&right_value, diagnostic_items).ok_or_else(make_type_error)?;
    Ok((left_number, right_number))
}

/// One arithmetic operand as a number, or `None` when PHP throws.
fn read_number_operand(
    php_value: &PhpValue,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> Option<NumberValue> {
    match php_value {
        PhpValue::Null => Some(NumberValue::Int(0)),
        PhpValue::Bool(bool_value) => Some(NumberValue::Int(i64::from(*bool_value))),
        PhpValue::Int(int_value) => Some(NumberValue::Int(*int_value)),
        PhpValue::Float(float_value) => Some(NumberValue::Float(*float_value)),
        PhpValue::String(string_value) => {
            let numeric_parse = parse_numeric_string(string_value.get_byte_slice(), true)?;
            if numeric_parse.has_trailing_data {
                diagnostic_items.push(RuntimeDiagnostic::create_warning(
                    "A non-numeric value encountered",
                ));
            }
            Some(match numeric_parse.numeric_value {
                NumericValue::Int(int_value) => NumberValue::Int(int_value),
                NumericValue::Float(float_value) => NumberValue::Float(float_value),
            })
        }
        _ => None,
    }
}

/// Reads both operands of `%`, `<<`, `>>`, `&`, `|`, `^` as ints.
fn read_int_pair(
    binary_operator: BinaryOperator,
    left_value: &PhpValue,
    right_value: &PhpValue,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> Result<(i64, i64), ThrownError> {
    let (left_number, right_number) =
        read_number_pair(binary_operator, left_value, right_value, diagnostic_items)?;
    let read_int = |number_value: NumberValue, diagnostic_items: &mut Vec<RuntimeDiagnostic>| {
        match number_value {
            NumberValue::Int(int_value) => int_value,
            NumberValue::Float(float_value) => {
                convert_float_operand_to_int(float_value, diagnostic_items)
            }
        }
    };
    let left_int = read_int(left_number, diagnostic_items);
    let right_int = read_int(right_number, diagnostic_items);
    Ok((left_int, right_int))
}

/// A float used where an int is needed (`zend_dval_to_lval` plus the
/// "loses precision" deprecation for fractions).
fn convert_float_operand_to_int(
    float_value: f64,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> i64 {
    let int_value = convert_float_to_int(float_value, diagnostic_items);
    if check_float_fits_int(float_value) && int_value as f64 != float_value {
        diagnostic_items.push(RuntimeDiagnostic::create_deprecation(format!(
            "Implicit conversion from float {} to int loses precision",
            format_float(float_value, -1)
        )));
    }
    int_value
}

fn read_float(number_value: NumberValue) -> f64 {
    match number_value {
        NumberValue::Int(int_value) => int_value as f64,
        NumberValue::Float(float_value) => float_value,
    }
}

fn divide_number_pair(
    left_number: NumberValue,
    right_number: NumberValue,
) -> Result<PhpValue, ThrownError> {
    if read_float(right_number) == 0.0 {
        return Err(ThrownError::create_error(
            "DivisionByZeroError",
            "Division by zero",
        ));
    }
    if let (NumberValue::Int(left_int), NumberValue::Int(right_int)) = (left_number, right_number)
        && let Some(remainder_value) = left_int.checked_rem(right_int)
        && remainder_value == 0
        && let Some(quotient_value) = left_int.checked_div(right_int)
    {
        return Ok(PhpValue::Int(quotient_value));
    }
    Ok(PhpValue::Float(
        read_float(left_number) / read_float(right_number),
    ))
}

/// `**`: an int result when both are ints, the exponent isn't negative and
/// nothing overflows; else a float.
fn raise_number_power(base_number: NumberValue, exponent_number: NumberValue) -> PhpValue {
    if let (NumberValue::Int(base_int), NumberValue::Int(exponent_int)) =
        (base_number, exponent_number)
        && exponent_int >= 0
    {
        let mut result_value: i64 = 1;
        let mut square_value = base_int;
        let mut remaining_exponent = exponent_int;
        let mut has_overflow = false;
        while remaining_exponent > 0 {
            if remaining_exponent & 1 == 1 {
                match result_value.checked_mul(square_value) {
                    Some(product_value) => result_value = product_value,
                    None => {
                        has_overflow = true;
                        break;
                    }
                }
            }
            remaining_exponent >>= 1;
            if remaining_exponent > 0 {
                match square_value.checked_mul(square_value) {
                    Some(product_value) => square_value = product_value,
                    None => {
                        has_overflow = true;
                        break;
                    }
                }
            }
        }
        if !has_overflow {
            return PhpValue::Int(result_value);
        }
        return PhpValue::Float((base_int as f64).powf(exponent_int as f64));
    }
    PhpValue::Float(read_float(base_number).powf(read_float(exponent_number)))
}

fn shift_int_value(
    is_left_shift: bool,
    left_int: i64,
    right_int: i64,
) -> Result<PhpValue, ThrownError> {
    if right_int < 0 {
        return Err(ThrownError::create_error(
            "ArithmeticError",
            "Bit shift by negative number",
        ));
    }
    Ok(PhpValue::Int(if right_int >= 64 {
        if is_left_shift || left_int >= 0 {
            0
        } else {
            -1
        }
    } else if is_left_shift {
        ((left_int as u64) << right_int) as i64
    } else {
        left_int >> right_int
    }))
}

/// `&`, `|`, `^` on two strings: `&` and `^` keep the shorter length, `|`
/// the longer one (the extra bytes are copied).
fn combine_string_bits(
    binary_operator: BinaryOperator,
    left_string: &PhpString,
    right_string: &PhpString,
) -> PhpString {
    let left_byte_slice = left_string.get_byte_slice();
    let right_byte_slice = right_string.get_byte_slice();
    if binary_operator == BinaryOperator::BitOr {
        let (longer_slice, shorter_slice) = if left_byte_slice.len() >= right_byte_slice.len() {
            (left_byte_slice, right_byte_slice)
        } else {
            (right_byte_slice, left_byte_slice)
        };
        let mut output_byte_items = longer_slice.to_vec();
        for (byte_index, shorter_byte) in shorter_slice.iter().enumerate() {
            output_byte_items[byte_index] |= shorter_byte;
        }
        return PhpString::from(output_byte_items);
    }
    PhpString::from(
        left_byte_slice
            .iter()
            .zip(right_byte_slice)
            .map(|(left_byte, right_byte)| {
                if binary_operator == BinaryOperator::BitAnd {
                    left_byte & right_byte
                } else {
                    left_byte ^ right_byte
                }
            })
            .collect::<Vec<u8>>(),
    )
}

/// `array + array`: the left array, plus the right array's elements whose
/// keys the left one doesn't have.
fn merge_array_union(left_array: &PhpArray, right_array: &PhpArray) -> PhpArray {
    let mut merged_array = left_array.clone();
    for (array_key, element_value) in right_array.iterate_entry_items() {
        if !merged_array.contains_key(&array_key) {
            merged_array.set_value(array_key, element_value.clone());
        }
    }
    merged_array
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_string_increment() {
        for (input_text, expected_text) in [
            ("a", "b"),
            ("Az", "Ba"),
            ("zz", "aaa"),
            ("a9", "b0"),
            ("Zz", "AAa"),
            ("-", "-"),
            ("a-z", "a-a"),
        ] {
            assert_eq!(
                increment_string_bytes(input_text.as_bytes()),
                expected_text.as_bytes(),
                "{input_text}"
            );
        }
    }
}
