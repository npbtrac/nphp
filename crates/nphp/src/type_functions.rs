//! PHP's functions that say what a value is, or make it another type
//! (epic 20, story 1): `is_int` and the others, `gettype`, `intval`,
//! `strval`. Called with values it needs no message for, most of them are
//! an instruction ([`find_type_cast`]); a call by a name in a variable, or
//! with another number of values, comes here through
//! `number_functions.rs`, whose tables and rules they share.

use crate::number_functions::{ArgumentReader, GivenNumber, NumberFunction, read_plain_digits};
use crate::php_messages::{NoticeList, ValueNotice};
use crate::value_rules::*;

/// The functions, in the order of their numbers down from
/// [`FIRST_TYPE_FUNCTION`].
pub(crate) const TYPE_FUNCTION_ITEMS: [NumberFunction; 23] = [
    NumberFunction::create_item("is_array", 1, 1, &["value"]),
    NumberFunction::create_item("is_bool", 1, 1, &["value"]),
    NumberFunction::create_item("is_double", 1, 1, &["value"]),
    NumberFunction::create_item("is_float", 1, 1, &["value"]),
    NumberFunction::create_item("is_int", 1, 1, &["value"]),
    NumberFunction::create_item("is_integer", 1, 1, &["value"]),
    NumberFunction::create_item("is_long", 1, 1, &["value"]),
    NumberFunction::create_item("is_null", 1, 1, &["value"]),
    NumberFunction::create_item("is_numeric", 1, 1, &["value"]),
    NumberFunction::create_item("is_object", 1, 1, &["value"]),
    NumberFunction::create_item("is_resource", 1, 1, &["value"]),
    NumberFunction::create_item("is_scalar", 1, 1, &["value"]),
    NumberFunction::create_item("is_string", 1, 1, &["value"]),
    NumberFunction::create_item("is_countable", 1, 1, &["value"]),
    NumberFunction::create_item("is_iterable", 1, 1, &["value"]),
    NumberFunction::create_item("gettype", 1, 1, &["value"]),
    NumberFunction::create_item("get_debug_type", 1, 1, &["value"]),
    NumberFunction::create_item("intval", 1, 2, &["value", "base"]),
    NumberFunction::create_item("floatval", 1, 1, &["value"]),
    NumberFunction::create_item("doubleval", 1, 1, &["value"]),
    NumberFunction::create_item("boolval", 1, 1, &["value"]),
    NumberFunction::create_item("strval", 1, 1, &["value"]),
    NumberFunction::create_item("settype", 2, 2, &["var", "type"]),
];

/// The cast that gives what a function of one value gives: the script then
/// makes no call, as PHP makes none for most of them. `None` for another
/// function.
pub fn find_type_cast(function_number: i64) -> Option<CastKind> {
    Some(match function_number {
        IS_ARRAY_FUNCTION => CastKind::ArrayTest,
        IS_COUNTABLE_FUNCTION | IS_ITERABLE_FUNCTION => CastKind::CountableTest,
        IS_BOOL_FUNCTION => CastKind::BooleanTest,
        IS_DOUBLE_FUNCTION | IS_FLOAT_FUNCTION => CastKind::FloatTest,
        IS_INT_FUNCTION | IS_INTEGER_FUNCTION | IS_LONG_FUNCTION => CastKind::IntegerTest,
        IS_NULL_FUNCTION => CastKind::NullTest,
        IS_NUMERIC_FUNCTION => CastKind::NumericTest,
        IS_OBJECT_FUNCTION => CastKind::ObjectTest,
        // nphp makes no resource yet.
        IS_RESOURCE_FUNCTION => CastKind::ResourceTest,
        IS_SCALAR_FUNCTION => CastKind::ScalarTest,
        IS_STRING_FUNCTION => CastKind::TextTest,
        INTEGER_VALUE_FUNCTION => CastKind::IntegerNumber,
        FLOAT_VALUE_FUNCTION | DOUBLE_VALUE_FUNCTION => CastKind::FloatNumber,
        BOOLEAN_VALUE_FUNCTION => CastKind::BooleanValue,
        TEXT_VALUE_FUNCTION => CastKind::TextBytes,
        _ => return None,
    })
}

/// What `gettype` gives, at each type's [`CastKind::TypeNumber`]: the old
/// names PHP keeps for it. 0 is a variable with no value, after its
/// warning; 8 is no value's.
const OLD_TYPE_NAMES: [&str; 10] = [
    "NULL", "NULL", "boolean", "boolean", "integer", "double", "string", "array", "", "object",
];
/// What `get_debug_type` gives: the names a script gives types.
const DEBUG_TYPE_NAMES: [&str; 10] = [
    "null", "null", "bool", "bool", "int", "float", "string", "array", "", "Closure",
];

/// The names a function that names types gives, at each type's
/// [`CastKind::TypeNumber`]: a call with one value reads its name there.
pub fn find_type_names(function_number: i64) -> Option<&'static [&'static str; 10]> {
    match function_number {
        GET_TYPE_FUNCTION => Some(&OLD_TYPE_NAMES),
        GET_DEBUG_TYPE_FUNCTION => Some(&DEBUG_TYPE_NAMES),
        _ => None,
    }
}

/// A call of one of them whose number of values is right.
pub(crate) fn call_type_function<'value>(
    function_number: i64,
    reader: &ArgumentReader<'_, impl Fn(u32) -> ValueView<'value>>,
    notice_list: &NoticeList,
) -> Result<GivenNumber, FunctionFailure<'static>> {
    let value_view = (reader.read_argument)(0);
    if let Some(type_names) = find_type_names(function_number) {
        return Ok(GivenNumber::NamedText(
            type_names[value_view.find_type_number() as usize],
        ));
    }
    if function_number == INTEGER_VALUE_FUNCTION && reader.argument_count > 1 {
        let base_number = reader.find_integer(1, "int")?;
        if let Some(whole_number) = read_whole_text(value_view, base_number) {
            return Ok(GivenNumber::NumberValue(whole_number));
        }
    }
    let cast_kind = if function_number == SET_TYPE_FUNCTION {
        let found_type = find_set_type(reader, value_view)?;
        if let ValueView::FloatNumber(float_value) = value_view
            && float_value.is_nan()
        {
            match found_type {
                Some(CastKind::ArrayItems) => notice_list.add_notice(ValueNotice::NotNumberArray),
                None => notice_list.add_notice(ValueNotice::NotNumberNull),
                _ => {}
            }
        }
        match found_type {
            Some(cast_kind) => cast_kind,
            None => return Ok(GivenNumber::NullValue),
        }
    } else {
        find_type_cast(function_number).expect("a function on types")
    };
    if cast_kind == CastKind::ArrayItems {
        return Ok(GivenNumber::ArgumentArray(0));
    }
    Ok(match cast_value(cast_kind, value_view, notice_list) {
        Some(ValueView::IntegerNumber(whole_number)) => {
            GivenNumber::NumberValue(NumberValue::IntegerNumber(whole_number))
        }
        Some(ValueView::FloatNumber(float_value)) => {
            GivenNumber::NumberValue(NumberValue::FloatNumber(float_value))
        }
        Some(ValueView::BooleanValue(is_true)) => GivenNumber::BooleanValue(is_true),
        _ => match value_view {
            ValueView::TextBytes(_) => GivenNumber::ArgumentValue(0),
            ValueView::IntegerNumber(whole_number) => {
                GivenNumber::NumberText(NumberValue::IntegerNumber(whole_number))
            }
            ValueView::FloatNumber(float_value) if !float_value.is_nan() => {
                GivenNumber::NumberText(NumberValue::FloatNumber(float_value))
            }
            // `settype` of an object to one.
            ValueView::ClosureItem(_) if cast_kind == CastKind::OwnKey => {
                GivenNumber::ArgumentValue(0)
            }
            ValueView::ClosureItem(_) => return Err(FunctionFailure::ClosureText),
            // `null`, `true`, `false`, NAN and an array, the last two with
            // a warning.
            _ => match format_value(value_view, &mut ValueBuffer::default(), notice_list) {
                b"" => GivenNumber::NamedText(""),
                b"1" => GivenNumber::NamedText("1"),
                b"NAN" => GivenNumber::NamedText("NAN"),
                _ => GivenNumber::NamedText("Array"),
            },
        },
    })
}

/// The cast of `settype` for the name of a type: `Some(None)` for `null`.
/// `None` for a type that fails, and for "object", which nphp makes of no
/// other value.
pub fn find_written_type(type_name: &[u8]) -> Option<Option<CastKind>> {
    let is_type = |type_names: &[&str]| {
        type_names
            .iter()
            .any(|known_name| type_name.eq_ignore_ascii_case(known_name.as_bytes()))
    };
    Some(Some(if is_type(&["integer", "int"]) {
        CastKind::IntegerNumber
    } else if is_type(&["float", "double"]) {
        CastKind::FloatNumber
    } else if is_type(&["string"]) {
        CastKind::TextBytes
    } else if is_type(&["array"]) {
        CastKind::ArrayItems
    } else if is_type(&["bool", "boolean"]) {
        CastKind::BooleanValue
    } else if is_type(&["null"]) {
        return Some(None);
    } else {
        return None;
    }))
}

/// The cast `settype` makes; `None` for `null`.
fn find_set_type<'value>(
    reader: &ArgumentReader<'_, impl Fn(u32) -> ValueView<'value>>,
    value_view: ValueView<'_>,
) -> Result<Option<CastKind>, FunctionFailure<'static>> {
    let mut value_buffer = ValueBuffer::default();
    let type_name = reader.find_text(1, &mut value_buffer)?;
    if let Some(cast_kind) = find_written_type(type_name) {
        return Ok(cast_kind);
    }
    if type_name.eq_ignore_ascii_case(b"object") {
        return match value_view {
            ValueView::ClosureItem(_) => Ok(Some(CastKind::OwnKey)),
            _ => Err(FunctionFailure::MissingForm("settype() to \"object\"")),
        };
    }
    if type_name.eq_ignore_ascii_case(b"resource") {
        return Err(FunctionFailure::ResourceType);
    }
    Err(reader.refuse_value(1, "be a valid type"))
}

/// `intval($value, $base)` of a string in another base than 10; `None`
/// for any other call, which is `(int)`.
pub(crate) fn read_whole_text(value_view: ValueView<'_>, base_number: i64) -> Option<NumberValue> {
    let ValueView::TextBytes(digit_text) = value_view else {
        return None;
    };
    if base_number == 10 {
        return None;
    }
    // Nothing but digits, as nearly every string is: base 0 reads the
    // base's mark, or none, first.
    let plain_number = match (base_number, digit_text) {
        (2..=36, _) => read_plain_digits(digit_text, base_number as u8),
        (0, [b'0', b'x' | b'X', digit_part @ ..]) if !digit_part.is_empty() => {
            read_plain_digits(digit_part, 16)
        }
        (0, [b'1'..=b'9', ..]) => read_plain_digits(digit_text, 10),
        _ => None,
    };
    Some(NumberValue::IntegerNumber(plain_number.unwrap_or_else(
        || read_based_number(digit_text, base_number),
    )))
}

/// `intval($text, $base)` for another base than 10, with the C library's
/// rules for the start of a number (`strtol`): white space, a sign, and
/// the base's own mark. PHP reads the mark `0b` itself, before that.
#[inline(never)]
fn read_based_number(digit_text: &[u8], base_number: i64) -> i64 {
    let start_offset = digit_text
        .iter()
        .position(|&text_byte| !is_space_byte(text_byte))
        .unwrap_or(digit_text.len());
    let trimmed_text = &digit_text[start_offset..];
    let (sign_byte, unsigned_text) = split_sign(trimmed_text);
    match unsigned_text {
        // What the C library gets then is the text with no mark: white
        // space and a sign may come after it, but no second sign.
        [b'0', b'b' | b'B', digit_part @ ..]
            if matches!(base_number, 0 | 2) && trimmed_text.len() > 2 =>
        {
            match sign_byte {
                None => read_library_number(digit_part, 2),
                Some(sign_byte) => read_signed_digits(digit_part, 2, sign_byte == b'-'),
            }
        }
        // It takes the base as a C `int`.
        _ => read_library_number(digit_text, base_number as i32),
    }
}

/// `strtol`.
fn read_library_number(digit_text: &[u8], base_number: i32) -> i64 {
    if base_number != 0 && !(2..=36).contains(&base_number) {
        return 0;
    }
    let start_offset = digit_text
        .iter()
        .position(|&text_byte| !is_space_byte(text_byte))
        .unwrap_or(digit_text.len());
    let (sign_byte, unsigned_text) = split_sign(&digit_text[start_offset..]);
    let (used_base, digit_part) = match unsigned_text {
        [b'0', b'x' | b'X', digit_part @ ..]
            if matches!(base_number, 0 | 16)
                && digit_part.first().is_some_and(u8::is_ascii_hexdigit) =>
        {
            (16, digit_part)
        }
        [b'0', b'b' | b'B', digit_part @ ..]
            if matches!(base_number, 0 | 2) && matches!(digit_part, [b'0' | b'1', ..]) =>
        {
            (2, digit_part)
        }
        [b'0', ..] if base_number == 0 => (8, unsigned_text),
        _ if base_number == 0 => (10, unsigned_text),
        _ => (base_number as u32, unsigned_text),
    };
    read_signed_digits(digit_part, used_base, sign_byte == Some(b'-'))
}

/// The digits a text starts with; a number out of range is the nearest one
/// in it.
fn read_signed_digits(digit_text: &[u8], base_number: u32, is_negative: bool) -> i64 {
    // No base makes a number out of range of so many digits.
    const SAFE_DIGITS: usize = 12;
    let mut whole_number = 0i64;
    let mut rest_text = digit_text;
    for &digit_byte in digit_text.iter().take(SAFE_DIGITS) {
        let digit_value = find_digit_value(digit_byte);
        if digit_value >= base_number {
            break;
        }
        whole_number = whole_number * i64::from(base_number) - i64::from(digit_value);
        rest_text = &rest_text[1..];
    }
    if digit_text.len() - rest_text.len() < SAFE_DIGITS {
        rest_text = b"";
    }
    for &digit_byte in rest_text {
        let Some(digit_value) = char::from(digit_byte).to_digit(base_number) else {
            break;
        };
        // Counted below 0, where the range is one longer.
        whole_number = whole_number
            .saturating_mul(i64::from(base_number))
            .saturating_sub(i64::from(digit_value));
    }
    if is_negative {
        whole_number
    } else {
        whole_number.checked_neg().unwrap_or(i64::MAX)
    }
}

/// What a letter or a digit counts for in bases up to 36; 36 or more for
/// any other byte.
#[inline(always)]
fn find_digit_value(digit_byte: u8) -> u32 {
    let digit_value = u32::from(digit_byte.wrapping_sub(b'0'));
    if digit_value < 10 {
        return digit_value;
    }
    let letter_place = u32::from((digit_byte | 0x20).wrapping_sub(b'a'));
    if letter_place < 26 {
        letter_place + 10
    } else {
        36
    }
}

fn split_sign(digit_text: &[u8]) -> (Option<u8>, &[u8]) {
    match digit_text {
        [sign_byte @ (b'-' | b'+'), unsigned_text @ ..] => (Some(*sign_byte), unsigned_text),
        _ => (None, digit_text),
    }
}

/// What `isspace` takes for white space.
fn is_space_byte(text_byte: u8) -> bool {
    matches!(text_byte, b' ' | 0x09..=0x0D)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_type_functions() {
        for (item_index, type_function) in TYPE_FUNCTION_ITEMS.iter().enumerate() {
            let function_number = FIRST_TYPE_FUNCTION - item_index as i64;
            assert!(is_number_function(function_number, 1));
            assert_eq!(
                find_own_name(function_number),
                Some(type_function.function_name)
            );
            assert_eq!(
                find_type_cast(function_number).is_none(),
                matches!(
                    function_number,
                    GET_TYPE_FUNCTION | GET_DEBUG_TYPE_FUNCTION | SET_TYPE_FUNCTION
                )
            );
        }
        assert_eq!(
            FIRST_TYPE_FUNCTION - TYPE_FUNCTION_ITEMS.len() as i64 + 1,
            SET_TYPE_FUNCTION
        );
    }

    #[test]
    fn read_numbers_in_bases() {
        for (digit_text, base_number, expected_number) in [
            (" 0x1A", 16, 26),
            (" 0x1A", 0, 26),
            ("-0x1A", 0, -26),
            ("0x", 16, 0),
            ("0b11", 0, 3),
            ("0b11", 2, 3),
            ("0b-11", 2, -3),
            ("-0b-11", 2, 0),
            ("0b11", 16, 0xB11),
            ("0b 11", 2, 3),
            ("0b11", 1 << 32, 3),
            ("0b-11", 1 << 32, 0),
            ("0o17", 8, 0),
            ("017", 0, 15),
            ("19", 8, 1),
            ("zz", 36, 35 * 36 + 35),
            ("9999999999999999999", 7, 0),
            ("9999999999999999999", 16, i64::MAX),
            ("-9999999999999999999", 16, i64::MIN),
            ("-8000000000000000", 16, i64::MIN),
            ("12", 1, 0),
            ("12", 37, 0),
            ("12", (1 << 32) + 8, 10),
        ] {
            assert_eq!(
                read_based_number(digit_text.as_bytes(), base_number),
                expected_number,
                "{digit_text} in base {base_number}"
            );
        }
    }
}
