//! PHP 8.5's rules on values, written once for both modes: interpreter
//! mode builds this file into nphp, and the runtime every compiled
//! program carries builds it too (`runtime/native_runtime.rs`). It uses
//! only `core`, and works on [`ValueView`]s, so it doesn't care how a
//! mode holds its values.
//!
//! When PHP would stop, or warn and go on, the rule gives an
//! [`OperationFailure`], and the script stops with its message.

use core::fmt::Write;

/// A value, as the rules see it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ValueView<'value> {
    NullValue,
    BooleanValue(bool),
    IntegerNumber(i64),
    FloatNumber(f64),
    TextBytes(&'value [u8]),
}

/// A number: what arithmetic gives.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NumberValue {
    IntegerNumber(i64),
    FloatNumber(f64),
}

/// The arithmetic operators, by the number both modes use for them.
// Every name has two words, and each is an operator.
#[allow(clippy::enum_variant_names)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ArithmeticOperator {
    AddOperator = 0,
    SubtractOperator = 1,
    MultiplyOperator = 2,
    DivideOperator = 3,
    ModuloOperator = 4,
}

impl ArithmeticOperator {
    /// The operator for its number; `None` for another number. (The
    /// runtime's: nphp passes the number.)
    #[allow(dead_code)]
    pub fn find_operator(operator_number: u8) -> Option<ArithmeticOperator> {
        [
            ArithmeticOperator::AddOperator,
            ArithmeticOperator::SubtractOperator,
            ArithmeticOperator::MultiplyOperator,
            ArithmeticOperator::DivideOperator,
            ArithmeticOperator::ModuloOperator,
        ]
        .into_iter()
        .find(|arithmetic_operator| *arithmetic_operator as u8 == operator_number)
    }

    /// The operator as PHP writes it.
    pub fn find_symbol(self) -> &'static str {
        match self {
            ArithmeticOperator::AddOperator => "+",
            ArithmeticOperator::SubtractOperator => "-",
            ArithmeticOperator::MultiplyOperator => "*",
            ArithmeticOperator::DivideOperator => "/",
            ArithmeticOperator::ModuloOperator => "%",
        }
    }
}

/// The comparison operators, by the number both modes use for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ComparisonOperator {
    /// `==`
    IsEqual = 0,
    /// `!=`
    NotEqual = 1,
    /// `===`
    IsIdentical = 2,
    /// `!==`
    NotIdentical = 3,
    /// `<`
    IsLess = 4,
    /// `<=`
    IsLessOrEqual = 5,
    /// `>`
    IsGreater = 6,
    /// `>=`
    IsGreaterOrEqual = 7,
}

impl ComparisonOperator {
    /// The operator for its number; `None` for another number. (The
    /// runtime's: nphp passes the number.)
    #[allow(dead_code)]
    pub fn find_operator(operator_number: u8) -> Option<ComparisonOperator> {
        Some(match operator_number {
            0 => ComparisonOperator::IsEqual,
            1 => ComparisonOperator::NotEqual,
            2 => ComparisonOperator::IsIdentical,
            3 => ComparisonOperator::NotIdentical,
            4 => ComparisonOperator::IsLess,
            5 => ComparisonOperator::IsLessOrEqual,
            6 => ComparisonOperator::IsGreater,
            7 => ComparisonOperator::IsGreaterOrEqual,
            _ => return None,
        })
    }
}

/// `left <operator> right`, as PHP 8.5 gives it. `a > b` is `b < a`, as
/// PHP compiles it (it matters for NAN).
pub fn compare_values(
    comparison_operator: ComparisonOperator,
    left_view: ValueView<'_>,
    right_view: ValueView<'_>,
) -> bool {
    match comparison_operator {
        ComparisonOperator::IsEqual => compare_loosely(left_view, right_view) == 0,
        ComparisonOperator::NotEqual => compare_loosely(left_view, right_view) != 0,
        ComparisonOperator::IsIdentical => is_identical(left_view, right_view),
        ComparisonOperator::NotIdentical => !is_identical(left_view, right_view),
        ComparisonOperator::IsLess => compare_loosely(left_view, right_view) < 0,
        ComparisonOperator::IsLessOrEqual => compare_loosely(left_view, right_view) <= 0,
        ComparisonOperator::IsGreater => compare_loosely(right_view, left_view) < 0,
        ComparisonOperator::IsGreaterOrEqual => compare_loosely(right_view, left_view) <= 0,
    }
}

/// `===`: the same type and the same value (`0.0 === -0.0`; NAN is not
/// identical to itself).
pub fn is_identical(left_view: ValueView<'_>, right_view: ValueView<'_>) -> bool {
    match (left_view, right_view) {
        (ValueView::NullValue, ValueView::NullValue) => true,
        (ValueView::BooleanValue(left_boolean), ValueView::BooleanValue(right_boolean)) => {
            left_boolean == right_boolean
        }
        (ValueView::IntegerNumber(left_integer), ValueView::IntegerNumber(right_integer)) => {
            left_integer == right_integer
        }
        (ValueView::FloatNumber(left_float), ValueView::FloatNumber(right_float)) => {
            left_float == right_float
        }
        (ValueView::TextBytes(left_bytes), ValueView::TextBytes(right_bytes)) => {
            left_bytes == right_bytes
        }
        _ => false,
    }
}

/// `++` or `--`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum StepDirection {
    StepUp = 0,
    StepDown = 1,
}

/// Why PHP would stop, or warn and go on: the script stops.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OperationFailure {
    DivisionByZero,
    ModuloByZero,
    /// An operand that is not a number and can't be one, as PHP's
    /// TypeError: the operator and the operands' types.
    UnsupportedOperands(&'static str, &'static str, &'static str),
    /// A float used with `%` that is not a whole number, or doesn't fit
    /// 64 bits (PHP's deprecation message).
    LossyConversion(f64),
    /// `++` or `--` on a value that is not a number.
    UnsupportedStep(StepDirection, &'static str),
    /// NAN printed or joined (PHP warns).
    NotNumberText,
    /// A function's argument of a type it doesn't take: the function and
    /// the type.
    UnsupportedArgument(&'static str, &'static str),
    /// A string that only starts with a number (`'5 apples'`) in
    /// arithmetic (PHP warns).
    NonNumericValue,
    /// A string that would take all strings past `MAX_TEXT_TOTAL`.
    TextTooLarge,
    /// NAN used as a condition, or with `!`, `&&` or `||` (PHP warns).
    NotNumberCondition,
}

impl OperationFailure {
    /// The message, as nphp gives it (after "nphp: error: ").
    pub fn write_message(self, message_writer: &mut impl Write) -> core::fmt::Result {
        match self {
            OperationFailure::DivisionByZero => message_writer.write_str("division by zero"),
            OperationFailure::ModuloByZero => message_writer.write_str("modulo by zero"),
            OperationFailure::UnsupportedOperands(operator_symbol, left_type, right_type) => {
                write!(
                    message_writer,
                    "unsupported operand types: {left_type} {operator_symbol} {right_type}"
                )
            }
            OperationFailure::LossyConversion(float_value) => {
                message_writer.write_str("implicit conversion from float ")?;
                let mut float_buffer = FloatBuffer::default();
                match format_float(float_value, &mut float_buffer) {
                    Ok(float_text) => {
                        message_writer.write_str(core::str::from_utf8(float_text).unwrap_or("?"))?
                    }
                    Err(_) => message_writer.write_str("NAN")?,
                }
                message_writer.write_str(" to int loses precision")
            }
            OperationFailure::UnsupportedStep(step_direction, value_type) => {
                let step_symbol = match step_direction {
                    StepDirection::StepUp => "++",
                    StepDirection::StepDown => "--",
                };
                write!(
                    message_writer,
                    "{step_symbol} on a value of type {value_type}, which nphp doesn't support"
                )
            }
            OperationFailure::NotNumberText => {
                message_writer.write_str("the float NAN can't be printed or joined")
            }
            OperationFailure::UnsupportedArgument(function_name, value_type) => write!(
                message_writer,
                "{function_name}() takes whole numbers, not a value of type {value_type}"
            ),
            OperationFailure::NonNumericValue => message_writer.write_str(
                "a non-numeric value encountered (a string that only starts with a number)",
            ),
            OperationFailure::NotNumberCondition => {
                message_writer.write_str("the float NAN can't be used as a condition")
            }
            OperationFailure::TextTooLarge => {
                message_writer.write_str("the strings would take more than 1 GiB of memory")
            }
        }
    }
}

/// A value's type, as PHP names it in messages.
pub fn find_type_name(value_view: ValueView<'_>) -> &'static str {
    match value_view {
        ValueView::NullValue => "null",
        ValueView::BooleanValue(_) => "bool",
        ValueView::IntegerNumber(_) => "int",
        ValueView::FloatNumber(_) => "float",
        ValueView::TextBytes(_) => "string",
    }
}

/// `left <operator> right`.
pub fn compute_arithmetic(
    arithmetic_operator: ArithmeticOperator,
    left_view: ValueView<'_>,
    right_view: ValueView<'_>,
) -> Result<NumberValue, OperationFailure> {
    let unsupported_failure = OperationFailure::UnsupportedOperands(
        arithmetic_operator.find_symbol(),
        find_type_name(left_view),
        find_type_name(right_view),
    );
    let left_number = convert_operand(left_view, unsupported_failure)?;
    let right_number = convert_operand(right_view, unsupported_failure)?;
    compute_numbers(arithmetic_operator, left_number, right_number)
}

/// An operand of arithmetic as a number: a string must be one whole.
fn convert_operand(
    value_view: ValueView<'_>,
    unsupported_failure: OperationFailure,
) -> Result<NumberValue, OperationFailure> {
    match value_view {
        ValueView::TextBytes(text_bytes) => match parse_numeric_text(text_bytes) {
            TextNumber::WholeText(number_value) => Ok(number_value),
            TextNumber::LeadingNumber(_) => Err(OperationFailure::NonNumericValue),
            TextNumber::NoNumber => Err(unsupported_failure),
        },
        _ => convert_to_number(value_view).ok_or(unsupported_failure),
    }
}

/// What a string is as a number, by PHP's rules for numeric strings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TextNumber {
    /// A number, with white space before or after it at most (`' 5 '`).
    WholeText(NumberValue),
    /// A number followed by something else (`'5 apples'`, `'0x1A'`).
    LeadingNumber(NumberValue),
    /// No number at its start (`'abc'`, `''`).
    NoNumber,
}

/// Reads a string as PHP 8 does when it needs a number: white space,
/// a sign, digits with a `.` and an exponent, white space. A whole number
/// that doesn't fit 64 bits is a float.
pub fn parse_numeric_text(text_bytes: &[u8]) -> TextNumber {
    let is_space = |text_byte: u8| matches!(text_byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C);
    let mut byte_offset = 0;
    while byte_offset < text_bytes.len() && is_space(text_bytes[byte_offset]) {
        byte_offset += 1;
    }
    let number_start = byte_offset;
    if matches!(text_bytes.get(byte_offset), Some(b'+' | b'-')) {
        byte_offset += 1;
    }
    let count_digits = |from_offset: usize| {
        text_bytes[from_offset..]
            .iter()
            .take_while(|text_byte| text_byte.is_ascii_digit())
            .count()
    };
    let integer_digits = count_digits(byte_offset);
    byte_offset += integer_digits;
    let mut is_float = false;
    let mut fraction_digits = 0;
    if text_bytes.get(byte_offset) == Some(&b'.') {
        fraction_digits = count_digits(byte_offset + 1);
        if integer_digits + fraction_digits > 0 {
            is_float = true;
            byte_offset += 1 + fraction_digits;
        }
    }
    if integer_digits + fraction_digits == 0 {
        return TextNumber::NoNumber;
    }
    if matches!(text_bytes.get(byte_offset), Some(b'e' | b'E')) {
        let mut exponent_offset = byte_offset + 1;
        if matches!(text_bytes.get(exponent_offset), Some(b'+' | b'-')) {
            exponent_offset += 1;
        }
        let exponent_digits = count_digits(exponent_offset);
        if exponent_digits > 0 {
            is_float = true;
            byte_offset = exponent_offset + exponent_digits;
        }
    }
    // Only ASCII so far, so this is text.
    let number_text = core::str::from_utf8(&text_bytes[number_start..byte_offset]).unwrap_or("0");
    let number_value = match number_text.parse::<i64>() {
        Ok(integer_value) if !is_float => NumberValue::IntegerNumber(integer_value),
        _ => NumberValue::FloatNumber(number_text.parse::<f64>().unwrap_or(0.0)),
    };
    while byte_offset < text_bytes.len() && is_space(text_bytes[byte_offset]) {
        byte_offset += 1;
    }
    if byte_offset == text_bytes.len() {
        TextNumber::WholeText(number_value)
    } else {
        TextNumber::LeadingNumber(number_value)
    }
}

/// `left <operator> right` on two numbers.
pub fn compute_numbers(
    arithmetic_operator: ArithmeticOperator,
    left_number: NumberValue,
    right_number: NumberValue,
) -> Result<NumberValue, OperationFailure> {
    use NumberValue::{FloatNumber, IntegerNumber};
    match arithmetic_operator {
        ArithmeticOperator::ModuloOperator => {
            let left_integer = convert_for_modulo(left_number)?;
            let right_integer = convert_for_modulo(right_number)?;
            if right_integer == 0 {
                return Err(OperationFailure::ModuloByZero);
            }
            // i64::MIN % -1 is 0 in PHP; wrapping_rem gives it.
            Ok(IntegerNumber(left_integer.wrapping_rem(right_integer)))
        }
        ArithmeticOperator::DivideOperator => match (left_number, right_number) {
            (_, IntegerNumber(0)) => Err(OperationFailure::DivisionByZero),
            // -0.0 too: float patterns compare with ==.
            (_, FloatNumber(0.0)) => Err(OperationFailure::DivisionByZero),
            (IntegerNumber(left_integer), IntegerNumber(right_integer)) => {
                // A whole number when the division is exact (i64::MIN / -1
                // doesn't fit, and is a float).
                match left_integer.checked_rem(right_integer) {
                    Some(0) => Ok(IntegerNumber(left_integer / right_integer)),
                    _ => Ok(FloatNumber(left_integer as f64 / right_integer as f64)),
                }
            }
            _ => Ok(FloatNumber(
                convert_to_float(left_number) / convert_to_float(right_number),
            )),
        },
        _ => {
            if let (IntegerNumber(left_integer), IntegerNumber(right_integer)) =
                (left_number, right_number)
            {
                let integer_result = match arithmetic_operator {
                    ArithmeticOperator::AddOperator => left_integer.checked_add(right_integer),
                    ArithmeticOperator::SubtractOperator => left_integer.checked_sub(right_integer),
                    _ => left_integer.checked_mul(right_integer),
                };
                if let Some(integer_result) = integer_result {
                    return Ok(IntegerNumber(integer_result));
                }
            }
            // A float, also when two whole numbers give one that doesn't
            // fit 64 bits.
            let left_float = convert_to_float(left_number);
            let right_float = convert_to_float(right_number);
            Ok(FloatNumber(match arithmetic_operator {
                ArithmeticOperator::AddOperator => left_float + right_float,
                ArithmeticOperator::SubtractOperator => left_float - right_float,
                _ => left_float * right_float,
            }))
        }
    }
}

/// `$name++` or `$name--` on a number; anything else is not supported.
pub fn step_value(
    step_direction: StepDirection,
    value_view: ValueView<'_>,
) -> Result<NumberValue, OperationFailure> {
    let step_amount = match step_direction {
        StepDirection::StepUp => 1,
        StepDirection::StepDown => -1,
    };
    match value_view {
        ValueView::IntegerNumber(integer_value) => {
            Ok(match integer_value.checked_add(step_amount) {
                Some(stepped_value) => NumberValue::IntegerNumber(stepped_value),
                None => NumberValue::FloatNumber(integer_value as f64 + step_amount as f64),
            })
        }
        ValueView::FloatNumber(float_value) => {
            Ok(NumberValue::FloatNumber(float_value + step_amount as f64))
        }
        // A numeric string steps as its number (`'5'++` is 6).
        ValueView::TextBytes(text_bytes)
            if let TextNumber::WholeText(number_value) = parse_numeric_text(text_bytes) =>
        {
            step_value(step_direction, view_number(number_value))
        }
        // PHP makes `null` 1 on `++`; `null--` only warns, and stays null.
        ValueView::NullValue if step_direction == StepDirection::StepUp => {
            Ok(NumberValue::IntegerNumber(1))
        }
        other_view => Err(OperationFailure::UnsupportedStep(
            step_direction,
            find_type_name(other_view),
        )),
    }
}

/// A value given to a function that takes a whole number (`rand()`):
/// a whole number, a float that is one, or `true` or `false`.
pub fn convert_to_integer_argument(
    function_name: &'static str,
    value_view: ValueView<'_>,
) -> Result<i64, OperationFailure> {
    match value_view {
        ValueView::TextBytes(text_bytes)
            if let TextNumber::WholeText(number_value) = parse_numeric_text(text_bytes) =>
        {
            convert_for_modulo(number_value)
        }
        ValueView::NullValue | ValueView::TextBytes(_) => Err(
            OperationFailure::UnsupportedArgument(function_name, find_type_name(value_view)),
        ),
        _ => match convert_to_number(value_view) {
            Some(number_value) => convert_for_modulo(number_value),
            None => Err(OperationFailure::UnsupportedArgument(
                function_name,
                find_type_name(value_view),
            )),
        },
    }
}

/// Whether a value counts as true in a condition: `false`, `0`, `0.0`,
/// `''`, `'0'` and `null` don't.
pub fn convert_to_boolean(value_view: ValueView<'_>) -> bool {
    match value_view {
        ValueView::NullValue => false,
        ValueView::BooleanValue(boolean_value) => boolean_value,
        ValueView::IntegerNumber(integer_value) => integer_value != 0,
        ValueView::FloatNumber(float_value) => float_value != 0.0,
        ValueView::TextBytes(text_bytes) => !(text_bytes.is_empty() || text_bytes == b"0"),
    }
}

/// A value used as a condition, or with `!`, `&&` or `||`: as
/// [`convert_to_boolean`], but NAN fails (PHP warns).
pub fn test_condition(value_view: ValueView<'_>) -> Result<bool, OperationFailure> {
    match value_view {
        ValueView::FloatNumber(float_value) if float_value.is_nan() => {
            Err(OperationFailure::NotNumberCondition)
        }
        _ => Ok(convert_to_boolean(value_view)),
    }
}

/// PHP 8's comparison of two values (`zend_compare`): below 0 when
/// `left < right`, 0 when they are equal (`==`), above 0 otherwise, and
/// also when a float is NAN (so `<`, `==` and `>` are all false).
pub fn compare_loosely(left_view: ValueView<'_>, right_view: ValueView<'_>) -> i8 {
    use ValueView::{BooleanValue, FloatNumber, IntegerNumber, NullValue, TextBytes};
    match (left_view, right_view) {
        (IntegerNumber(left_integer), IntegerNumber(right_integer)) => {
            compare_ordered(left_integer, right_integer)
        }
        (IntegerNumber(left_integer), FloatNumber(right_float)) => {
            compare_floats(left_integer as f64, right_float)
        }
        (FloatNumber(left_float), IntegerNumber(right_integer)) => {
            compare_floats(left_float, right_integer as f64)
        }
        (FloatNumber(left_float), FloatNumber(right_float)) => {
            compare_floats(left_float, right_float)
        }
        (NullValue, NullValue) => 0,
        // `null` against a string: equal to `''`, below any other.
        (NullValue, TextBytes(right_bytes)) => -i8::from(!right_bytes.is_empty()),
        (TextBytes(left_bytes), NullValue) => i8::from(!left_bytes.is_empty()),
        // `null` or a boolean against anything else: both as booleans.
        (NullValue | BooleanValue(_), _) | (_, NullValue | BooleanValue(_)) => compare_ordered(
            convert_to_boolean(left_view),
            convert_to_boolean(right_view),
        ),
        (TextBytes(left_bytes), TextBytes(right_bytes)) => {
            // As numbers when both are numbers, byte by byte when not.
            match (
                parse_numeric_text(left_bytes),
                parse_numeric_text(right_bytes),
            ) {
                (TextNumber::WholeText(left_number), TextNumber::WholeText(right_number)) => {
                    compare_loosely(view_number(left_number), view_number(right_number))
                }
                _ => compare_ordered(left_bytes, right_bytes),
            }
        }
        // A number against a string: as numbers when the string is one,
        // as the number's text against the string when not.
        // NAN is not comparable to a string either way.
        (TextBytes(_), FloatNumber(right_float)) if right_float.is_nan() => 1,
        (FloatNumber(left_float), TextBytes(_)) if left_float.is_nan() => 1,
        (TextBytes(left_bytes), _) => -compare_number_to_text(right_view, left_bytes),
        (_, TextBytes(right_bytes)) => compare_number_to_text(left_view, right_bytes),
    }
}

/// A whole number or a float against a string.
fn compare_number_to_text(number_view: ValueView<'_>, text_bytes: &[u8]) -> i8 {
    if let TextNumber::WholeText(text_number) = parse_numeric_text(text_bytes) {
        return compare_loosely(number_view, view_number(text_number));
    }
    let mut value_buffer = ValueBuffer::default();
    // Not NAN, so it has a text.
    let number_text = format_value(number_view, &mut value_buffer).unwrap_or(b"");
    compare_ordered(number_text, text_bytes)
}

fn compare_ordered<T: PartialOrd>(left_value: T, right_value: T) -> i8 {
    if left_value < right_value {
        -1
    } else if left_value == right_value {
        0
    } else {
        1
    }
}

/// Two floats: 1 when either is NAN, as PHP's `ZEND_THREEWAY_COMPARE`.
fn compare_floats(left_float: f64, right_float: f64) -> i8 {
    if left_float == right_float {
        0
    } else if left_float < right_float {
        -1
    } else {
        1
    }
}

/// The number a value counts as in arithmetic; `None` when it can't be
/// one.
pub fn convert_to_number(value_view: ValueView<'_>) -> Option<NumberValue> {
    match value_view {
        ValueView::NullValue | ValueView::BooleanValue(false) => {
            Some(NumberValue::IntegerNumber(0))
        }
        ValueView::BooleanValue(true) => Some(NumberValue::IntegerNumber(1)),
        ValueView::IntegerNumber(integer_value) => Some(NumberValue::IntegerNumber(integer_value)),
        ValueView::FloatNumber(float_value) => Some(NumberValue::FloatNumber(float_value)),
        ValueView::TextBytes(text_bytes) => match parse_numeric_text(text_bytes) {
            TextNumber::WholeText(number_value) => Some(number_value),
            _ => None,
        },
    }
}

/// A number, as the rules see a value.
pub fn view_number<'value>(number_value: NumberValue) -> ValueView<'value> {
    match number_value {
        NumberValue::IntegerNumber(integer_value) => ValueView::IntegerNumber(integer_value),
        NumberValue::FloatNumber(float_value) => ValueView::FloatNumber(float_value),
    }
}

/// Room for any value's text but a string's: a whole number or a float.
pub type ValueBuffer = [u8; 32];

/// The text a value prints and joins as: a string's own bytes, a number
/// written in `value_buffer`, `1` for `true`, nothing for `false` and
/// `null`. NAN fails.
pub fn format_value<'value>(
    value_view: ValueView<'value>,
    value_buffer: &'value mut ValueBuffer,
) -> Result<&'value [u8], OperationFailure> {
    match value_view {
        ValueView::IntegerNumber(integer_value) => {
            let integer_buffer: &mut IntegerBuffer =
                (&mut value_buffer[..20]).try_into().expect("20 bytes");
            Ok(format_integer(integer_value, integer_buffer))
        }
        ValueView::FloatNumber(float_value) => format_float(float_value, value_buffer),
        ValueView::BooleanValue(true) => Ok(b"1"),
        ValueView::NullValue | ValueView::BooleanValue(false) => Ok(b""),
        ValueView::TextBytes(text_bytes) => Ok(text_bytes),
    }
}

fn convert_to_float(number_value: NumberValue) -> f64 {
    match number_value {
        NumberValue::IntegerNumber(integer_value) => integer_value as f64,
        NumberValue::FloatNumber(float_value) => float_value,
    }
}

/// A float used with `%` must be a whole number that fits 64 bits.
fn convert_for_modulo(number_value: NumberValue) -> Result<i64, OperationFailure> {
    match number_value {
        NumberValue::IntegerNumber(integer_value) => Ok(integer_value),
        NumberValue::FloatNumber(float_value) => {
            // -2^63 <= value < 2^63, and whole.
            let fits_integer = (-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0)
                .contains(&float_value)
                && float_value as i64 as f64 == float_value;
            if fits_integer {
                Ok(float_value as i64)
            } else {
                Err(OperationFailure::LossyConversion(float_value))
            }
        }
    }
}

/// Room for a float's text: the longest is `-1.7976931348623E+308`.
pub type FloatBuffer = [u8; 32];

/// A float as PHP prints it with `precision` 14 (`php -n`): 14
/// significant digits at most, no zeros at the end, and the form with
/// `E` when the exponent is below -4 or above 14 (PHP's `zend_gcvt`).
/// `INF` and `-INF` as they are; NAN can't be printed.
pub fn format_float(
    float_value: f64,
    float_buffer: &mut FloatBuffer,
) -> Result<&[u8], OperationFailure> {
    let mut text_writer = BufferWriter {
        buffer_bytes: float_buffer,
        written_length: 0,
    };
    if float_value.is_nan() {
        return Err(OperationFailure::NotNumberText);
    }
    if float_value.is_infinite() {
        let infinity_text = if float_value < 0.0 { "-INF" } else { "INF" };
        let _ = text_writer.write_str(infinity_text);
        let written_length = text_writer.written_length;
        return Ok(&float_buffer[..written_length]);
    }
    if float_value == 0.0 {
        let zero_text = if float_value.is_sign_negative() {
            "-0"
        } else {
            "0"
        };
        let _ = text_writer.write_str(zero_text);
        let written_length = text_writer.written_length;
        return Ok(&float_buffer[..written_length]);
    }
    // 14 significant digits, correctly rounded: "d.ddddddddddddde<exp>".
    let mut scientific_buffer = [0u8; 40];
    let mut scientific_writer = BufferWriter {
        buffer_bytes: &mut scientific_buffer,
        written_length: 0,
    };
    let _ = write!(scientific_writer, "{:.13e}", float_value.abs());
    let scientific_length = scientific_writer.written_length;
    let scientific_text = &scientific_buffer[..scientific_length];
    let exponent_offset = scientific_text
        .iter()
        .position(|&text_byte| text_byte == b'e')
        .unwrap_or(scientific_length);
    let mut digit_bytes = [0u8; 14];
    let mut digit_count = 0;
    for &text_byte in &scientific_text[..exponent_offset] {
        if text_byte.is_ascii_digit() && digit_count < digit_bytes.len() {
            digit_bytes[digit_count] = text_byte;
            digit_count += 1;
        }
    }
    while digit_count > 1 && digit_bytes[digit_count - 1] == b'0' {
        digit_count -= 1;
    }
    let digit_text = core::str::from_utf8(&digit_bytes[..digit_count]).unwrap_or("0");
    let exponent_value = parse_exponent(&scientific_text[exponent_offset + 1..]);
    // Where the point goes, counted from the first digit.
    let point_position = exponent_value + 1;
    if float_value < 0.0 {
        let _ = text_writer.write_str("-");
    }
    if !(-3..=14).contains(&point_position) {
        let _ = text_writer.write_str(&digit_text[..1]);
        let _ = text_writer.write_str(".");
        let _ = text_writer.write_str(if digit_count == 1 {
            "0"
        } else {
            &digit_text[1..]
        });
        let exponent_sign = if exponent_value < 0 { '-' } else { '+' };
        let _ = write!(
            text_writer,
            "E{exponent_sign}{}",
            exponent_value.unsigned_abs()
        );
    } else if point_position <= 0 {
        let _ = text_writer.write_str("0.");
        for _ in 0..-point_position {
            let _ = text_writer.write_str("0");
        }
        let _ = text_writer.write_str(digit_text);
    } else {
        let whole_length = point_position as usize;
        if digit_count <= whole_length {
            let _ = text_writer.write_str(digit_text);
            for _ in digit_count..whole_length {
                let _ = text_writer.write_str("0");
            }
        } else {
            let _ = text_writer.write_str(&digit_text[..whole_length]);
            let _ = text_writer.write_str(".");
            let _ = text_writer.write_str(&digit_text[whole_length..]);
        }
    }
    let written_length = text_writer.written_length;
    Ok(&float_buffer[..written_length])
}

fn parse_exponent(exponent_text: &[u8]) -> i32 {
    let (is_negative, digit_text) = match exponent_text.split_first() {
        Some((b'-', digit_text)) => (true, digit_text),
        _ => (false, exponent_text),
    };
    let exponent_value = digit_text.iter().fold(0i32, |exponent_value, &digit_byte| {
        exponent_value * 10 + i32::from(digit_byte - b'0')
    });
    if is_negative {
        -exponent_value
    } else {
        exponent_value
    }
}

/// Room for the longest 64-bit number, `-9223372036854775808`.
pub type IntegerBuffer = [u8; 20];

/// A whole number in decimal, at the end of `integer_buffer`.
pub fn format_integer(integer_value: i64, integer_buffer: &mut IntegerBuffer) -> &[u8] {
    let mut remaining_value = integer_value.unsigned_abs();
    let mut start_offset = integer_buffer.len();
    loop {
        start_offset -= 1;
        integer_buffer[start_offset] = b'0' + (remaining_value % 10) as u8;
        remaining_value /= 10;
        if remaining_value == 0 {
            break;
        }
    }
    if integer_value < 0 {
        start_offset -= 1;
        integer_buffer[start_offset] = b'-';
    }
    &integer_buffer[start_offset..]
}

/// Writes into a byte buffer; what doesn't fit is dropped.
pub struct BufferWriter<'buffer> {
    pub buffer_bytes: &'buffer mut [u8],
    pub written_length: usize,
}

impl Write for BufferWriter<'_> {
    fn write_str(&mut self, written_text: &str) -> core::fmt::Result {
        let end_offset = self.written_length + written_text.len();
        if end_offset > self.buffer_bytes.len() {
            return Err(core::fmt::Error);
        }
        self.buffer_bytes[self.written_length..end_offset].copy_from_slice(written_text.as_bytes());
        self.written_length = end_offset;
        Ok(())
    }
}

/// How deep calls may nest, in both modes: a function that calls itself
/// without end stops there with an error, never with a crash.
pub const MAX_CALL_DEPTH: u32 = 200_000;

/// The memory the frames of the calls that run may take together, in
/// both modes (16 bytes a slot): calls whose frames are large stop at
/// this, with the error of [`CallFailure::FramesTooLarge`], before
/// [`MAX_CALL_DEPTH`].
pub const FRAME_MEMORY_SIZE: u64 = 1024 * 1024 * 1024;

/// Why a call can't be made, in both modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CallFailure {
    /// No file declares the function.
    UndefinedFunction = 0,
    /// Fewer values than the function has parameters.
    TooFewArguments = 1,
    /// Calls nested deeper than [`MAX_CALL_DEPTH`].
    CallsTooDeep = 2,
    /// A file that declares the function is included a second time.
    FunctionRedeclared = 3,
    /// Running calls whose frames would take more than
    /// [`FRAME_MEMORY_SIZE`] together.
    FramesTooLarge = 4,
}

impl CallFailure {
    /// The failure of a number, as compiled code passes it. (The
    /// runtime's: nphp passes the number.)
    #[allow(dead_code)]
    pub fn find_failure(failure_number: u8) -> Option<CallFailure> {
        [
            CallFailure::UndefinedFunction,
            CallFailure::TooFewArguments,
            CallFailure::CallsTooDeep,
            CallFailure::FunctionRedeclared,
            CallFailure::FramesTooLarge,
        ]
        .get(usize::from(failure_number))
        .copied()
    }

    /// The message, the same in both modes (after "nphp: error: ").
    pub fn write_message(
        self,
        function_name: &[u8],
        argument_count: u32,
        parameter_count: u32,
        message_writer: &mut impl Write,
    ) -> core::fmt::Result {
        match self {
            CallFailure::UndefinedFunction => {
                message_writer.write_str("call to undefined function ")?;
                write_lossy_text(function_name, message_writer)?;
                message_writer.write_str("()")
            }
            CallFailure::TooFewArguments => {
                message_writer.write_str("too few arguments to function ")?;
                write_lossy_text(function_name, message_writer)?;
                write!(
                    message_writer,
                    "(), {argument_count} passed and exactly {parameter_count} expected"
                )
            }
            CallFailure::CallsTooDeep => {
                write!(
                    message_writer,
                    "calls nested deeper than {MAX_CALL_DEPTH} levels, in "
                )?;
                write_lossy_text(function_name, message_writer)?;
                message_writer.write_str("()")
            }
            CallFailure::FunctionRedeclared => {
                message_writer.write_str("cannot redeclare function ")?;
                write_lossy_text(function_name, message_writer)?;
                message_writer.write_str("()")
            }
            CallFailure::FramesTooLarge => {
                write!(
                    message_writer,
                    "calls nested so deep that their variables take more than {} MiB, in ",
                    FRAME_MEMORY_SIZE / (1024 * 1024)
                )?;
                write_lossy_text(function_name, message_writer)?;
                message_writer.write_str("()")
            }
        }
    }
}

/// The functions nphp has of its own, as a call by name finds them: a
/// function the script declares is found by its index (0 and up).
pub const RAND_FUNCTION: i64 = -1;
pub const EXISTS_FUNCTION: i64 = -2;
pub const CALLABLE_FUNCTION: i64 = -3;
pub const USER_CALL_FUNCTION: i64 = -4;
pub const COUNT_ARGUMENTS_FUNCTION: i64 = -5;
pub const READ_ARGUMENT_FUNCTION: i64 = -6;
/// A built-in function of PHP that nphp doesn't have yet.
pub const MISSING_FUNCTION: i64 = -7;
pub const DEFINE_FUNCTION: i64 = -8;
pub const DEFINED_FUNCTION: i64 = -9;
pub const CONSTANT_FUNCTION: i64 = -10;
/// Not a function: what compiler mode's runtime gives back once it has
/// worked out what a call of one of nphp's own functions gives.
#[allow(dead_code)]
pub const GIVEN_VALUE: i64 = -11;
/// In a compiled program, the numbers from which a call by name reaches
/// a function code from `eval` declared (by the piece for `eval`'s
/// number for it).
#[allow(dead_code)]
pub const EVAL_FUNCTION_BASE: i64 = 1 << 40;

/// The names of nphp's own functions, in lower case, with what a call by
/// name finds.
pub const OWN_FUNCTION_ITEMS: [(&str, i64); 9] = [
    ("rand", RAND_FUNCTION),
    ("function_exists", EXISTS_FUNCTION),
    ("is_callable", CALLABLE_FUNCTION),
    ("call_user_func", USER_CALL_FUNCTION),
    ("func_num_args", COUNT_ARGUMENTS_FUNCTION),
    ("func_get_arg", READ_ARGUMENT_FUNCTION),
    ("define", DEFINE_FUNCTION),
    ("defined", DEFINED_FUNCTION),
    ("constant", CONSTANT_FUNCTION),
];

/// Whether `sorted_text`, lines sorted by their bytes (each ending with a
/// newline), has the line `wanted_line`: a search that halves the text,
/// with no memory taken.
pub fn find_sorted_line(sorted_text: &str, wanted_line: &[u8]) -> bool {
    let text_bytes = sorted_text.as_bytes();
    let (mut low_offset, mut high_offset) = (0, text_bytes.len());
    while low_offset < high_offset {
        // The line the middle byte is in.
        let middle_offset = low_offset + (high_offset - low_offset) / 2;
        let line_start = text_bytes[low_offset..middle_offset]
            .iter()
            .rposition(|&text_byte| text_byte == b'\n')
            .map_or(low_offset, |newline_offset| low_offset + newline_offset + 1);
        let line_end = text_bytes[line_start..high_offset]
            .iter()
            .position(|&text_byte| text_byte == b'\n')
            .map_or(high_offset, |newline_offset| line_start + newline_offset);
        match text_bytes[line_start..line_end].cmp(wanted_line) {
            core::cmp::Ordering::Equal => return true,
            core::cmp::Ordering::Less => low_offset = line_end + 1,
            core::cmp::Ordering::Greater => high_offset = line_start,
        }
    }
    false
}

/// How many constants `define` may make, in both modes: past it, the
/// script stops with an error instead of taking the machine's memory.
pub const MAX_CONSTANTS: usize = 1 << 20;

/// What a constant's name is looked for by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConstantKind {
    /// `define(name, value)`.
    MakeConstant,
    /// `constant(name)`, or the name written in the script.
    ReadValue,
    /// `defined(name)`.
    CheckExists,
}

/// What a constant's name names, once PHP's rules have been applied.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NamedConstant<'name> {
    /// A constant the script makes with `define`, by this name.
    ScriptConstant(&'name [u8]),
    /// `true`, `false` or `null`, which PHP has as constants too.
    KeywordValue(ValueView<'static>),
    /// One of PHP's own constants, which exists, and which nphp doesn't
    /// have the value of yet.
    PhpConstant,
}

/// What the value of a constant's name names, by PHP's rules: the name
/// is the value's text; `constant` and `defined` take one leading `\`
/// off (`define` keeps it); `true`, `false` and `null` in any case, and
/// PHP's own constants (`is_php_constant`), exist already.
pub fn find_named_constant<'name>(
    name_view: ValueView<'name>,
    constant_kind: ConstantKind,
    value_buffer: &'name mut ValueBuffer,
    is_php_constant: impl FnOnce(&[u8]) -> bool,
) -> Result<NamedConstant<'name>, FunctionFailure<'name>> {
    if name_view == ValueView::NullValue {
        return Err(match constant_kind {
            ConstantKind::MakeConstant => FunctionFailure::NullName("define", "constant_name"),
            ConstantKind::CheckExists => FunctionFailure::NullName("defined", "constant_name"),
            ConstantKind::ReadValue => FunctionFailure::NullName("constant", "name"),
        });
    }
    let name_bytes =
        format_value(name_view, value_buffer).map_err(FunctionFailure::OperationFailed)?;
    let bare_name = match constant_kind {
        ConstantKind::MakeConstant => name_bytes,
        _ => name_bytes.strip_prefix(b"\\").unwrap_or(name_bytes),
    };
    if bare_name.windows(2).any(|name_pair| name_pair == b"::") {
        return Err(match constant_kind {
            ConstantKind::MakeConstant => FunctionFailure::ClassConstantDefined,
            _ => FunctionFailure::ClassConstant(name_bytes),
        });
    }
    if bare_name.contains(&b'\\') {
        return Err(FunctionFailure::NamespacedConstant(name_bytes));
    }
    let keyword_value = if bare_name.eq_ignore_ascii_case(b"true") {
        Some(ValueView::BooleanValue(true))
    } else if bare_name.eq_ignore_ascii_case(b"false") {
        Some(ValueView::BooleanValue(false))
    } else if bare_name.eq_ignore_ascii_case(b"null") {
        Some(ValueView::NullValue)
    } else {
        None
    };
    let is_known = keyword_value.is_some() || is_php_constant(bare_name);
    match (constant_kind, keyword_value) {
        (_, _) if !is_known => Ok(NamedConstant::ScriptConstant(bare_name)),
        (ConstantKind::MakeConstant, _) => Err(FunctionFailure::ConstantDefined(bare_name)),
        (ConstantKind::CheckExists, _) => Ok(NamedConstant::PhpConstant),
        (ConstantKind::ReadValue, Some(keyword_value)) => {
            Ok(NamedConstant::KeywordValue(keyword_value))
        }
        (ConstantKind::ReadValue, None) => Err(FunctionFailure::UnknownPhpConstant(bare_name)),
    }
}

/// How a function is looked for by its name, by the number both modes
/// use for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum FindKind {
    /// `$name(...)`.
    VariableCall = 0,
    /// `call_user_func(name, ...)`.
    UserCall = 1,
    /// `function_exists(name)`.
    ExistsCheck = 2,
    /// `is_callable(value)`.
    CallableCheck = 3,
}

impl FindKind {
    /// The kind of a number, as compiled code passes it. (The
    /// runtime's: nphp passes the number.)
    #[allow(dead_code)]
    pub fn find_kind_of(kind_number: u8) -> Option<FindKind> {
        [
            FindKind::VariableCall,
            FindKind::UserCall,
            FindKind::ExistsCheck,
            FindKind::CallableCheck,
        ]
        .get(usize::from(kind_number))
        .copied()
    }
}

/// Why a function found by its name can't be called, or asked about, in
/// both modes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FunctionFailure<'name> {
    /// `$name(...)` when the value is not a string: its type.
    NotCallable(&'static str),
    /// `$name(...)` with a name no function has.
    UndefinedFunction(&'name [u8]),
    /// `call_user_func(...)` with a value that is not a string.
    NoCallback,
    /// `call_user_func(...)` with a name no function has.
    MissingCallback(&'name [u8]),
    /// A built-in function of PHP that nphp doesn't have yet.
    MissingFunction(&'name [u8]),
    /// `'Name::method'`: a method, which needs classes.
    MethodName(&'name [u8]),
    /// `func_num_args` or `func_get_arg` called by `$name(...)`.
    DynamicCall(&'static str),
    /// `func_num_args` or `func_get_arg` called by `call_user_func`.
    IndirectCall(&'static str),
    /// One of nphp's own functions with a wrong number of values: the
    /// function, what it expects, how many it got.
    WrongCount(&'static str, &'static str, u32),
    /// A form nphp doesn't have yet: `rand()` with no values,
    /// `is_callable()` with more than one.
    MissingForm(&'static str),
    /// `func_num_args` or `func_get_arg` outside a function.
    NoFunctionContext(&'static str),
    /// `func_get_arg` with a position below 0.
    PositionBelowZero,
    /// `func_get_arg` with a position the call didn't give.
    PositionPastEnd,
    /// `null` given as a name: the function and its parameter (PHP warns
    /// that it is deprecated).
    NullName(&'static str, &'static str),
    /// A constant read that no `define` has made.
    UndefinedConstant(&'name [u8]),
    /// `define` of a constant that exists.
    ConstantDefined(&'name [u8]),
    /// `define('A::B', ...)`.
    ClassConstantDefined,
    /// `constant('A::B')`, `defined('A::B')`: needs classes.
    ClassConstant(&'name [u8]),
    /// A constant's name with a namespace (`'space\NAME'`).
    NamespacedConstant(&'name [u8]),
    /// One of PHP's own constants read (`PHP_EOL`).
    UnknownPhpConstant(&'name [u8]),
    /// More than [`MAX_CONSTANTS`] made by `define`.
    TooManyConstants,
    /// An operation on the value failed (a name that is `NAN`).
    OperationFailed(OperationFailure),
}

impl FunctionFailure<'_> {
    /// The message, as nphp gives it (after "nphp: error: ").
    pub fn write_message(self, message_writer: &mut impl Write) -> core::fmt::Result {
        match self {
            FunctionFailure::NotCallable(value_type) => {
                write!(message_writer, "value of type {value_type} is not callable")
            }
            FunctionFailure::UndefinedFunction(function_name) => {
                message_writer.write_str("call to undefined function ")?;
                write_shown_name(function_name, message_writer)?;
                message_writer.write_str("()")
            }
            FunctionFailure::NoCallback => message_writer.write_str(
                "call_user_func(): Argument #1 ($callback) must be a valid callback, no array or string given",
            ),
            FunctionFailure::MissingCallback(function_name) => {
                message_writer.write_str(
                    "call_user_func(): Argument #1 ($callback) must be a valid callback, function \"",
                )?;
                write_shown_name(function_name, message_writer)?;
                message_writer.write_str("\" not found or invalid function name")
            }
            FunctionFailure::MissingFunction(function_name) => {
                message_writer.write_str("the function ")?;
                write_shown_name(function_name, message_writer)?;
                message_writer.write_str("() is not supported by nphp yet")
            }
            FunctionFailure::MethodName(function_name) => {
                message_writer.write_str("a method called by its name (\"")?;
                write_shown_name(function_name, message_writer)?;
                message_writer.write_str("\") is not supported by nphp yet")
            }
            FunctionFailure::DynamicCall(function_name) => {
                write!(message_writer, "cannot call {function_name}() dynamically")
            }
            FunctionFailure::IndirectCall(function_name) => write!(
                message_writer,
                "{function_name}() called by call_user_func() is not supported by nphp yet"
            ),
            FunctionFailure::WrongCount(function_name, expected_text, given_count) => write!(
                message_writer,
                "{function_name}() expects {expected_text}, {given_count} given"
            ),
            FunctionFailure::MissingForm(form_text) => {
                write!(message_writer, "{form_text} is not supported by nphp yet")
            }
            FunctionFailure::NoFunctionContext(function_name) => write!(
                message_writer,
                "{function_name}() must be called from a function context"
            ),
            FunctionFailure::PositionBelowZero => message_writer.write_str(
                "func_get_arg(): Argument #1 ($position) must be greater than or equal to 0",
            ),
            FunctionFailure::PositionPastEnd => message_writer.write_str(
                "func_get_arg(): Argument #1 ($position) must be less than the number of the arguments passed to the currently executed function",
            ),
            FunctionFailure::NullName(function_name, parameter_name) => write!(
                message_writer,
                "{function_name}(): Passing null to parameter #1 (${parameter_name}) of type string is deprecated"
            ),
            FunctionFailure::UndefinedConstant(constant_name) => {
                message_writer.write_str("undefined constant \"")?;
                write_shown_name(constant_name, message_writer)?;
                message_writer.write_str("\"")
            }
            FunctionFailure::ConstantDefined(constant_name) => {
                message_writer.write_str("constant ")?;
                write_shown_name(constant_name, message_writer)?;
                message_writer.write_str(" already defined")
            }
            FunctionFailure::ClassConstantDefined => message_writer.write_str(
                "define(): Argument #1 ($constant_name) cannot be a class constant",
            ),
            FunctionFailure::ClassConstant(constant_name) => {
                message_writer.write_str("a class constant found by its name (\"")?;
                write_shown_name(constant_name, message_writer)?;
                message_writer.write_str("\") is not supported by nphp yet")
            }
            FunctionFailure::NamespacedConstant(constant_name) => {
                message_writer.write_str("a constant in a namespace (\"")?;
                write_shown_name(constant_name, message_writer)?;
                message_writer.write_str("\") is not supported by nphp yet")
            }
            FunctionFailure::UnknownPhpConstant(constant_name) => {
                message_writer.write_str("the constant ")?;
                write_shown_name(constant_name, message_writer)?;
                message_writer.write_str(" is not supported by nphp yet")
            }
            FunctionFailure::TooManyConstants => write!(
                message_writer,
                "more than {MAX_CONSTANTS} constants made by define()"
            ),
            FunctionFailure::OperationFailed(operation_failure) => {
                operation_failure.write_message(message_writer)
            }
        }
    }
}

/// What a value names, when a function is looked for by it: the
/// function's number (its index, or one of nphp's own), `None` when
/// `function_exists` or `is_callable` find nothing, or why the call
/// can't be made. `find_function` finds a name (a leading `\` taken
/// off, in any case) among the functions that are on.
pub fn find_named_function<'name>(
    name_view: ValueView<'name>,
    find_kind: FindKind,
    value_buffer: &'name mut ValueBuffer,
    find_function: impl FnOnce(&[u8]) -> Option<i64>,
) -> Result<Option<i64>, FunctionFailure<'name>> {
    let name_bytes = match (name_view, find_kind) {
        (ValueView::TextBytes(name_bytes), _) => name_bytes,
        (_, FindKind::VariableCall) => {
            return Err(FunctionFailure::NotCallable(find_type_name(name_view)));
        }
        (_, FindKind::UserCall) => return Err(FunctionFailure::NoCallback),
        (_, FindKind::CallableCheck) => return Ok(None),
        (ValueView::NullValue, FindKind::ExistsCheck) => {
            return Err(FunctionFailure::NullName("function_exists", "function"));
        }
        (_, FindKind::ExistsCheck) => {
            format_value(name_view, value_buffer).map_err(FunctionFailure::OperationFailed)?
        }
    };
    let bare_name = name_bytes.strip_prefix(b"\\").unwrap_or(name_bytes);
    if bare_name.windows(2).any(|name_pair| name_pair == b"::") {
        return match find_kind {
            FindKind::ExistsCheck => Ok(None),
            _ => Err(FunctionFailure::MethodName(name_bytes)),
        };
    }
    match (find_function(bare_name), find_kind) {
        (None, FindKind::VariableCall) => Err(FunctionFailure::UndefinedFunction(name_bytes)),
        (None, FindKind::UserCall) => Err(FunctionFailure::MissingCallback(name_bytes)),
        (None, _) => Ok(None),
        (Some(MISSING_FUNCTION), _) => Err(FunctionFailure::MissingFunction(bare_name)),
        (Some(function_number), FindKind::VariableCall | FindKind::UserCall)
            if function_number == COUNT_ARGUMENTS_FUNCTION
                || function_number == READ_ARGUMENT_FUNCTION =>
        {
            let function_name = if function_number == COUNT_ARGUMENTS_FUNCTION {
                "func_num_args"
            } else {
                "func_get_arg"
            };
            Err(if find_kind == FindKind::VariableCall {
                FunctionFailure::DynamicCall(function_name)
            } else {
                FunctionFailure::IndirectCall(function_name)
            })
        }
        (Some(function_number), _) => Ok(Some(function_number)),
    }
}

/// Whether one of nphp's own functions, called by its name, got as many
/// values as it takes (`call_user_func` takes the name off first).
pub fn check_own_count(
    function_number: i64,
    argument_count: u32,
) -> Result<(), FunctionFailure<'static>> {
    match function_number {
        RAND_FUNCTION if argument_count == 0 => {
            Err(FunctionFailure::MissingForm("rand() with no values"))
        }
        RAND_FUNCTION if argument_count != 2 => Err(FunctionFailure::WrongCount(
            "rand",
            "exactly 2 arguments",
            argument_count,
        )),
        EXISTS_FUNCTION if argument_count != 1 => Err(FunctionFailure::WrongCount(
            "function_exists",
            "exactly 1 argument",
            argument_count,
        )),
        CALLABLE_FUNCTION if argument_count == 0 => Err(FunctionFailure::WrongCount(
            "is_callable",
            "at least 1 argument",
            0,
        )),
        CALLABLE_FUNCTION if argument_count > 1 => Err(FunctionFailure::MissingForm(
            "is_callable() with more than one value",
        )),
        USER_CALL_FUNCTION if argument_count == 0 => Err(FunctionFailure::WrongCount(
            "call_user_func",
            "at least 1 argument",
            0,
        )),
        DEFINE_FUNCTION if argument_count < 2 => Err(FunctionFailure::WrongCount(
            "define",
            "at least 2 arguments",
            argument_count,
        )),
        DEFINE_FUNCTION if argument_count > 3 => Err(FunctionFailure::WrongCount(
            "define",
            "at most 3 arguments",
            argument_count,
        )),
        DEFINE_FUNCTION if argument_count == 3 => {
            Err(FunctionFailure::MissingForm("define() with a third value"))
        }
        DEFINED_FUNCTION | CONSTANT_FUNCTION if argument_count != 1 => {
            Err(FunctionFailure::WrongCount(
                if function_number == DEFINED_FUNCTION {
                    "defined"
                } else {
                    "constant"
                },
                "exactly 1 argument",
                argument_count,
            ))
        }
        _ => Ok(()),
    }
}

/// `func_get_arg(position)`: the position, a whole number below
/// `argument_count`.
pub fn check_argument_position(
    position_view: ValueView<'_>,
    argument_count: u64,
) -> Result<u64, FunctionFailure<'static>> {
    let position_number = convert_to_integer_argument("func_get_arg", position_view)
        .map_err(FunctionFailure::OperationFailed)?;
    if position_number < 0 {
        return Err(FunctionFailure::PositionBelowZero);
    }
    if position_number as u64 >= argument_count {
        return Err(FunctionFailure::PositionPastEnd);
    }
    Ok(position_number as u64)
}

/// Compares a name as written with a name in lower case, letters in any
/// case (ASCII, as PHP does for functions).
#[allow(dead_code)]
pub fn compare_function_names(written_name: &[u8], lower_name: &[u8]) -> core::cmp::Ordering {
    let written_bytes = written_name.iter().map(u8::to_ascii_lowercase);
    written_bytes.cmp(lower_name.iter().copied())
}

/// How many variables one scope may make by name (`$$name = ...`), in
/// both modes: past it, the script stops with an error instead of taking
/// the machine's memory.
pub const MAX_NAMED_VARIABLES: usize = 1 << 20;

/// The most bytes of a variable's name that a message shows.
const MAX_SHOWN_NAME: usize = 100;

/// The superglobals: variables PHP gives every scope, which are arrays.
const SUPERGLOBAL_NAMES: [&[u8]; 9] = [
    b"GLOBALS",
    b"_GET",
    b"_POST",
    b"_COOKIE",
    b"_FILES",
    b"_SERVER",
    b"_ENV",
    b"_REQUEST",
    b"_SESSION",
];

/// Why a variable found by its name (`$$name`) can't be read or written,
/// in both modes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NameFailure<'name> {
    /// No variable of the scope has the name, or it has no value (PHP
    /// warns and goes on with `null`).
    UnsetName(&'name [u8]),
    /// `$this` given a value (PHP stops).
    ThisAssigned,
    /// A superglobal, which is an array in PHP.
    SpecialName(&'name [u8]),
    /// A scope would make more than [`MAX_NAMED_VARIABLES`].
    TooManyNames,
}

impl NameFailure<'_> {
    /// The message, as nphp gives it (after "nphp: error: ").
    pub fn write_message(self, message_writer: &mut impl Write) -> core::fmt::Result {
        match self {
            NameFailure::UnsetName(name_bytes) => {
                message_writer.write_str("the variable $")?;
                write_shown_name(name_bytes, message_writer)?;
                message_writer.write_str(" is read before it has a value")
            }
            NameFailure::ThisAssigned => message_writer.write_str("cannot re-assign $this"),
            NameFailure::SpecialName(name_bytes) => {
                message_writer.write_str("the variable $")?;
                write_shown_name(name_bytes, message_writer)?;
                message_writer.write_str(" is an array in PHP, which nphp doesn't support yet")
            }
            NameFailure::TooManyNames => write!(
                message_writer,
                "more than {MAX_NAMED_VARIABLES} variables made by name in one scope"
            ),
        }
    }
}

/// Whether a variable found by its name is one PHP gives a meaning of its
/// own: a superglobal, or `$this` when it is written.
pub fn check_special_name(name_bytes: &[u8], is_written: bool) -> Result<(), NameFailure<'_>> {
    if SUPERGLOBAL_NAMES.contains(&name_bytes) {
        return Err(NameFailure::SpecialName(name_bytes));
    }
    if is_written && name_bytes == b"this" {
        return Err(NameFailure::ThisAssigned);
    }
    Ok(())
}

/// Bytes as text: what is not UTF-8 as U+FFFD.
fn write_lossy_text(text_bytes: &[u8], message_writer: &mut impl Write) -> core::fmt::Result {
    for text_chunk in text_bytes.utf8_chunks() {
        message_writer.write_str(text_chunk.valid())?;
        if !text_chunk.invalid().is_empty() {
            message_writer.write_str("\u{FFFD}")?;
        }
    }
    Ok(())
}

/// A variable's name in a message: its first [`MAX_SHOWN_NAME`] bytes
/// (cut where a character starts) and "...", bytes that are not UTF-8 as
/// U+FFFD.
fn write_shown_name(name_bytes: &[u8], message_writer: &mut impl Write) -> core::fmt::Result {
    let mut shown_length = name_bytes.len().min(MAX_SHOWN_NAME);
    if shown_length < name_bytes.len() {
        let mut stepped_count = 0;
        while stepped_count < 3 && shown_length > 0 && name_bytes[shown_length] & 0xC0 == 0x80 {
            shown_length -= 1;
            stepped_count += 1;
        }
    }
    write_lossy_text(&name_bytes[..shown_length], message_writer)?;
    if shown_length < name_bytes.len() {
        message_writer.write_str("...")?;
    }
    Ok(())
}

#[cfg(test)]
mod value_rules_tests {
    use super::*;

    /// Every line of a sorted list is found, and nothing between them.
    #[test]
    fn finds_sorted_lines() {
        let sorted_text = "b\nbd\nf\nzz\n";
        for wanted_line in ["b", "bd", "f", "zz"] {
            assert!(
                find_sorted_line(sorted_text, wanted_line.as_bytes()),
                "{wanted_line}"
            );
        }
        for missing_line in ["", "a", "bc", "be", "g", "zzz", "b\nbd"] {
            assert!(
                !find_sorted_line(sorted_text, missing_line.as_bytes()),
                "{missing_line}"
            );
        }
        assert!(!find_sorted_line("", b"a"));
    }

    fn format_text(float_value: f64) -> String {
        let mut float_buffer = FloatBuffer::default();
        match format_float(float_value, &mut float_buffer) {
            Ok(float_text) => String::from_utf8(float_text.to_vec()).expect("ASCII"),
            Err(_) => "(NAN)".to_string(),
        }
    }

    /// Each answer is what `php -n` 8.5.13 prints.
    #[test]
    fn prints_floats_like_php() {
        for (float_value, php_text) in [
            (1.0 / 3.0, "0.33333333333333"),
            (0.1 + 0.2, "0.3"),
            (1e25, "1.0E+25"),
            (3.5, "3.5"),
            (-0.0, "-0"),
            (0.0, "0"),
            (1e15, "1.0E+15"),
            (1e14, "1.0E+14"),
            (1e13, "10000000000000"),
            (99_999_999_999_999.0, "99999999999999"),
            (0.0001, "0.0001"),
            (0.00001, "1.0E-5"),
            (-1.5e-7, "-1.5E-7"),
            (30_625_000.5, "30625000.5"),
            (9_223_372_036_854_775_808.0, "9.2233720368548E+18"),
            (f64::INFINITY, "INF"),
            (f64::NEG_INFINITY, "-INF"),
            (f64::MAX, "1.7976931348623E+308"),
            (-f64::MAX, "-1.7976931348623E+308"),
            (5e-324, "4.9406564584125E-324"),
            (123_456_789_012_345.0, "1.2345678901234E+14"),
            (2.5, "2.5"),
            (1e100, "1.0E+100"),
            (0.1, "0.1"),
            (100.0, "100"),
            (1.2345678901234568, "1.2345678901235"),
        ] {
            assert_eq!(format_text(float_value), php_text, "{float_value:e}");
        }
        assert_eq!(format_text(f64::NAN), "(NAN)");
    }

    /// Strings as numbers: `php -n` 8.5.13 adds 0 to each without a
    /// warning (whole), with one (leading), or stops (none).
    #[test]
    fn reads_numeric_strings_like_php() {
        use NumberValue::{FloatNumber, IntegerNumber};
        for (text_bytes, expected_number) in [
            (&b"5"[..], TextNumber::WholeText(IntegerNumber(5))),
            (b" \t\n5 ", TextNumber::WholeText(IntegerNumber(5))),
            (b"-5", TextNumber::WholeText(IntegerNumber(-5))),
            (b"+.5", TextNumber::WholeText(FloatNumber(0.5))),
            (b"5.", TextNumber::WholeText(FloatNumber(5.0))),
            (b"1e3", TextNumber::WholeText(FloatNumber(1000.0))),
            (b"1E-3", TextNumber::WholeText(FloatNumber(0.001))),
            (
                b"9223372036854775808",
                TextNumber::WholeText(FloatNumber(9.223372036854776e18)),
            ),
            (b"5 apples", TextNumber::LeadingNumber(IntegerNumber(5))),
            (b"0x1A", TextNumber::LeadingNumber(IntegerNumber(0))),
            (b"1e", TextNumber::LeadingNumber(IntegerNumber(1))),
            (b"1.5.5", TextNumber::LeadingNumber(FloatNumber(1.5))),
            (b"", TextNumber::NoNumber),
            (b" ", TextNumber::NoNumber),
            (b".", TextNumber::NoNumber),
            (b"-", TextNumber::NoNumber),
            (b"abc", TextNumber::NoNumber),
        ] {
            assert_eq!(
                parse_numeric_text(text_bytes),
                expected_number,
                "{:?}",
                core::str::from_utf8(text_bytes)
            );
        }
        let text_view = ValueView::TextBytes;
        assert_eq!(
            compute_arithmetic(
                ArithmeticOperator::AddOperator,
                text_view(b"abc"),
                ValueView::IntegerNumber(1)
            ),
            Err(OperationFailure::UnsupportedOperands("+", "string", "int"))
        );
        assert_eq!(
            compute_arithmetic(
                ArithmeticOperator::AddOperator,
                text_view(b"5 apples"),
                ValueView::IntegerNumber(1)
            ),
            Err(OperationFailure::NonNumericValue)
        );
        assert_eq!(
            step_value(StepDirection::StepDown, text_view(b"2.5")),
            Ok(FloatNumber(1.5))
        );
        assert_eq!(convert_to_integer_argument("rand", text_view(b" 4")), Ok(4));
        let mut value_buffer = ValueBuffer::default();
        assert_eq!(
            format_value(ValueView::FloatNumber(0.5), &mut value_buffer),
            Ok(&b"0.5"[..])
        );
        assert_eq!(
            format_value(ValueView::BooleanValue(true), &mut value_buffer),
            Ok(&b"1"[..])
        );
        assert_eq!(
            format_value(ValueView::IntegerNumber(i64::MIN), &mut value_buffer),
            Ok(&b"-9223372036854775808"[..])
        );
    }

    /// Every pair of these values, with `==`, `<`, `>`, `<=`, `>=` and
    /// `===` (1 for true): what `php -n` 8.5.13 prints for each.
    #[test]
    fn compares_like_php() {
        let value_items = [
            ValueView::NullValue,
            ValueView::BooleanValue(true),
            ValueView::BooleanValue(false),
            ValueView::IntegerNumber(0),
            ValueView::IntegerNumber(1),
            ValueView::IntegerNumber(-1),
            ValueView::FloatNumber(0.0),
            ValueView::FloatNumber(-0.0),
            ValueView::FloatNumber(1.5),
            ValueView::FloatNumber(f64::NAN),
            ValueView::FloatNumber(f64::INFINITY),
            ValueView::TextBytes(b""),
            ValueView::TextBytes(b"0"),
            ValueView::TextBytes(b"1"),
            ValueView::TextBytes(b"a"),
            ValueView::TextBytes(b"abc"),
            ValueView::TextBytes(b"1e2"),
            ValueView::TextBytes(b" 1"),
            ValueView::TextBytes(b"1 "),
            ValueView::TextBytes(b"10"),
            ValueView::TextBytes(b"9"),
            ValueView::TextBytes(b"9a"),
            ValueView::TextBytes(b"100"),
            ValueView::TextBytes(b"0.0"),
            ValueView::TextBytes(b"-0"),
        ];
        let php_rows = [
            "100111 010100 100110 100110 010100 010100 100110 100110 010100 010100 010100 100110 010100 010100 010100 010100 010100 010100 010100 010100 010100 010100 010100 010100 010100",
            "001010 100111 001010 001010 100110 100110 001010 001010 100110 100110 100110 001010 001010 100110 100110 100110 100110 100110 100110 100110 100110 100110 100110 100110 100110",
            "100110 010100 100111 100110 010100 010100 100110 100110 010100 010100 010100 100110 100110 010100 010100 010100 010100 010100 010100 010100 010100 010100 010100 010100 010100",
            "100110 010100 100110 100111 010100 001010 100110 100110 010100 000000 010100 001010 100110 010100 010100 010100 010100 010100 010100 010100 010100 010100 010100 100110 100110",
            "001010 100110 001010 001010 100111 001010 001010 001010 010100 000000 010100 001010 001010 100110 010100 010100 010100 100110 100110 010100 010100 010100 010100 001010 001010",
            "001010 100110 001010 010100 010100 100111 010100 010100 010100 000000 010100 001010 010100 010100 010100 010100 010100 010100 010100 010100 010100 010100 010100 010100 010100",
            "100110 010100 100110 100110 010100 001010 100111 100111 010100 000000 010100 001010 100110 010100 010100 010100 010100 010100 010100 010100 010100 010100 010100 100110 100110",
            "100110 010100 100110 100110 010100 001010 100111 100111 010100 000000 010100 001010 100110 010100 010100 010100 010100 010100 010100 010100 010100 010100 010100 100110 100110",
            "001010 100110 001010 001010 001010 001010 001010 001010 100111 000000 010100 001010 001010 001010 010100 010100 010100 001010 001010 010100 010100 010100 010100 001010 001010",
            "001010 100110 001010 000000 000000 000000 000000 000000 000000 000000 000000 000000 000000 000000 000000 000000 000000 000000 000000 000000 000000 000000 000000 000000 000000",
            "001010 100110 001010 001010 001010 001010 001010 001010 001010 000000 100111 001010 001010 001010 010100 010100 001010 001010 001010 001010 001010 001010 001010 001010 001010",
            "100110 010100 100110 010100 010100 010100 010100 010100 010100 000000 010100 100111 010100 010100 010100 010100 010100 010100 010100 010100 010100 010100 010100 010100 010100",
            "001010 010100 100110 100110 010100 001010 100110 100110 010100 000000 010100 001010 100111 010100 010100 010100 010100 010100 010100 010100 010100 010100 010100 100110 100110",
            "001010 100110 001010 001010 100110 001010 001010 001010 010100 000000 010100 001010 001010 100111 010100 010100 010100 100110 100110 010100 010100 010100 010100 001010 001010",
            "001010 100110 001010 001010 001010 001010 001010 001010 001010 000000 001010 001010 001010 001010 100111 010100 001010 001010 001010 001010 001010 001010 001010 001010 001010",
            "001010 100110 001010 001010 001010 001010 001010 001010 001010 000000 001010 001010 001010 001010 001010 100111 001010 001010 001010 001010 001010 001010 001010 001010 001010",
            "001010 100110 001010 001010 001010 001010 001010 001010 001010 000000 010100 001010 001010 001010 010100 010100 100111 001010 001010 001010 001010 010100 100110 001010 001010",
            "001010 100110 001010 001010 100110 001010 001010 001010 010100 000000 010100 001010 001010 100110 010100 010100 010100 100111 100110 010100 010100 010100 010100 001010 001010",
            "001010 100110 001010 001010 100110 001010 001010 001010 010100 000000 010100 001010 001010 100110 010100 010100 010100 100110 100111 010100 010100 010100 010100 001010 001010",
            "001010 100110 001010 001010 001010 001010 001010 001010 001010 000000 010100 001010 001010 001010 010100 010100 010100 001010 001010 100111 001010 010100 010100 001010 001010",
            "001010 100110 001010 001010 001010 001010 001010 001010 001010 000000 010100 001010 001010 001010 010100 010100 010100 001010 001010 010100 100111 010100 010100 001010 001010",
            "001010 100110 001010 001010 001010 001010 001010 001010 001010 000000 010100 001010 001010 001010 010100 010100 001010 001010 001010 001010 001010 100111 001010 001010 001010",
            "001010 100110 001010 001010 001010 001010 001010 001010 001010 000000 010100 001010 001010 001010 010100 010100 100110 001010 001010 001010 001010 010100 100111 001010 001010",
            "001010 100110 001010 100110 010100 001010 100110 100110 010100 000000 010100 001010 100110 010100 010100 010100 010100 010100 010100 010100 010100 010100 010100 100111 100110",
            "001010 100110 001010 100110 010100 001010 100110 100110 010100 000000 010100 001010 100110 010100 010100 010100 010100 010100 010100 010100 010100 010100 010100 100110 100111",
        ];
        let operator_items = [
            ComparisonOperator::IsEqual,
            ComparisonOperator::IsLess,
            ComparisonOperator::IsGreater,
            ComparisonOperator::IsLessOrEqual,
            ComparisonOperator::IsGreaterOrEqual,
            ComparisonOperator::IsIdentical,
        ];
        for (left_index, php_row) in php_rows.iter().enumerate() {
            for (right_index, php_answer) in php_row.split(' ').enumerate() {
                let (left_view, right_view) = (value_items[left_index], value_items[right_index]);
                let nphp_answer: String = operator_items
                    .iter()
                    .map(|&comparison_operator| {
                        if compare_values(comparison_operator, left_view, right_view) {
                            '1'
                        } else {
                            '0'
                        }
                    })
                    .collect();
                assert_eq!(
                    nphp_answer, php_answer,
                    "{left_view:?} against {right_view:?}"
                );
                // The negated operators are the opposites.
                assert_eq!(
                    compare_values(ComparisonOperator::NotEqual, left_view, right_view),
                    !compare_values(ComparisonOperator::IsEqual, left_view, right_view)
                );
                assert_eq!(
                    compare_values(ComparisonOperator::NotIdentical, left_view, right_view),
                    !compare_values(ComparisonOperator::IsIdentical, left_view, right_view)
                );
            }
        }
    }

    /// Each answer is what `php -n` 8.5.13 gives.
    #[test]
    fn computes_like_php() {
        use ArithmeticOperator::*;
        use NumberValue::{FloatNumber, IntegerNumber};
        let integer_view = ValueView::IntegerNumber;
        for (arithmetic_operator, left_view, right_view, expected_result) in [
            (
                AddOperator,
                integer_view(i64::MAX),
                integer_view(1),
                Ok(FloatNumber(9.223372036854776e18)),
            ),
            (
                SubtractOperator,
                integer_view(i64::MIN),
                integer_view(1),
                Ok(FloatNumber(-9.223372036854776e18)),
            ),
            (
                MultiplyOperator,
                integer_view(1 << 62),
                integer_view(4),
                Ok(FloatNumber(1.8446744073709552e19)),
            ),
            (
                DivideOperator,
                integer_view(8),
                integer_view(8),
                Ok(IntegerNumber(1)),
            ),
            (
                DivideOperator,
                integer_view(7),
                integer_view(2),
                Ok(FloatNumber(3.5)),
            ),
            (
                DivideOperator,
                integer_view(i64::MIN),
                integer_view(-1),
                Ok(FloatNumber(9.223372036854776e18)),
            ),
            (
                DivideOperator,
                integer_view(1),
                integer_view(0),
                Err(OperationFailure::DivisionByZero),
            ),
            (
                DivideOperator,
                ValueView::FloatNumber(1.0),
                ValueView::FloatNumber(-0.0),
                Err(OperationFailure::DivisionByZero),
            ),
            (
                ModuloOperator,
                integer_view(-7),
                integer_view(3),
                Ok(IntegerNumber(-1)),
            ),
            (
                ModuloOperator,
                integer_view(i64::MIN),
                integer_view(-1),
                Ok(IntegerNumber(0)),
            ),
            (
                ModuloOperator,
                integer_view(1),
                integer_view(0),
                Err(OperationFailure::ModuloByZero),
            ),
            (
                ModuloOperator,
                ValueView::FloatNumber(8.0),
                integer_view(3),
                Ok(IntegerNumber(2)),
            ),
            (
                ModuloOperator,
                ValueView::FloatNumber(7.5),
                integer_view(2),
                Err(OperationFailure::LossyConversion(7.5)),
            ),
            (
                ModuloOperator,
                ValueView::FloatNumber(1e20),
                integer_view(2),
                Err(OperationFailure::LossyConversion(1e20)),
            ),
            (
                AddOperator,
                ValueView::BooleanValue(true),
                ValueView::NullValue,
                Ok(IntegerNumber(1)),
            ),
            (
                AddOperator,
                ValueView::FloatNumber(0.5),
                integer_view(2),
                Ok(FloatNumber(2.5)),
            ),
            (
                MultiplyOperator,
                ValueView::FloatNumber(0.0),
                integer_view(-1),
                Ok(FloatNumber(-0.0)),
            ),
            (
                AddOperator,
                ValueView::TextBytes(b"abc"),
                integer_view(1),
                Err(OperationFailure::UnsupportedOperands("+", "string", "int")),
            ),
        ] {
            let computed_result = compute_arithmetic(arithmetic_operator, left_view, right_view);
            assert_eq!(
                computed_result, expected_result,
                "{left_view:?} {arithmetic_operator:?} {right_view:?}"
            );
            if let (Ok(FloatNumber(computed_float)), Ok(FloatNumber(expected_float))) =
                (computed_result, expected_result)
            {
                assert_eq!(
                    computed_float.is_sign_negative(),
                    expected_float.is_sign_negative()
                );
            }
        }
        assert_eq!(
            step_value(StepDirection::StepUp, integer_view(i64::MAX)),
            Ok(FloatNumber(9.223372036854776e18))
        );
        assert_eq!(
            step_value(StepDirection::StepDown, integer_view(i64::MIN)),
            Ok(FloatNumber(-9.223372036854776e18))
        );
        assert_eq!(
            step_value(StepDirection::StepDown, ValueView::FloatNumber(0.5)),
            Ok(FloatNumber(-0.5))
        );
        assert_eq!(
            step_value(StepDirection::StepUp, ValueView::NullValue),
            Ok(IntegerNumber(1))
        );
        assert_eq!(
            step_value(StepDirection::StepDown, ValueView::NullValue),
            Err(OperationFailure::UnsupportedStep(
                StepDirection::StepDown,
                "null"
            ))
        );
    }

    #[test]
    fn writes_messages() {
        let describe_failure = |operation_failure: OperationFailure| {
            let mut message_text = String::new();
            operation_failure
                .write_message(&mut message_text)
                .expect("a String takes it all");
            message_text
        };
        assert_eq!(
            describe_failure(OperationFailure::LossyConversion(7.5)),
            "implicit conversion from float 7.5 to int loses precision"
        );
        assert_eq!(
            describe_failure(OperationFailure::UnsupportedOperands("*", "string", "int")),
            "unsupported operand types: string * int"
        );
    }
}
