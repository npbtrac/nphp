//! Numeric strings: when PHP reads a string as a number.
//!
//! A string is *numeric* when, after optional leading whitespace, it is an
//! integer (`"42"`, `"-7"`, `"+3"`, `"007"`) or a float (`"1.5"`, `".5"`,
//! `"5."`, `"1e3"`), optionally followed by whitespace. `"0x1A"`, `"1_000"`
//! and `"abc"` are not numeric. A *leading-numeric* string starts like a
//! number and then has other text (`"12abc"`): casts read its number, and
//! arithmetic reads it with a warning.
//!
//! This is php-src's `_is_numeric_string_ex()`, byte for byte.

/// What [`parse_numeric_string`] found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NumericParse {
    pub numeric_value: NumericValue,
    /// The integer part didn't fit in an int: `1` when too big, `-1` when
    /// too small, else `0`. The value is then a float.
    pub overflow_sign: i8,
    /// Only with `allow_trailing_data`: the number was followed by other
    /// text (`"12abc"`).
    pub has_trailing_data: bool,
}

/// The number in a numeric string.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NumericValue {
    Int(i64),
    Float(f64),
}

/// Digits in `i64::MIN` without the sign; a 19-digit number at or above
/// it doesn't fit in an int.
const LONG_MIN_DIGIT_TEXT: &[u8] = b"9223372036854775808";
/// PHP's `MAX_LENGTH_OF_LONG` on 64-bit systems.
const MAX_LONG_LENGTH: usize = 20;

/// Reads `string_byte_slice` as a number, like `is_numeric_string_ex()`.
///
/// Returns `None` when the string isn't numeric. With
/// `allow_trailing_data`, a leading-numeric string (`"12abc"`) is accepted
/// too, with `has_trailing_data` set.
pub fn parse_numeric_string(
    string_byte_slice: &[u8],
    allow_trailing_data: bool,
) -> Option<NumericParse> {
    let read_byte = |byte_index: usize| string_byte_slice.get(byte_index).copied().unwrap_or(0);
    let mut start_index = 0;
    while is_numeric_space(read_byte(start_index)) {
        start_index += 1;
    }
    let mut scan_index = start_index;
    let is_negative = read_byte(scan_index) == b'-';
    if matches!(read_byte(scan_index), b'-' | b'+') {
        scan_index += 1;
    }

    let mut is_float = false;
    let mut overflow_sign = 0i8;
    let mut int_magnitude = 0u64;
    if read_byte(scan_index).is_ascii_digit() {
        while read_byte(scan_index) == b'0' {
            scan_index += 1;
        }
        let mut digit_count = 0;
        loop {
            if digit_count >= MAX_LONG_LENGTH {
                overflow_sign = if is_negative { -1 } else { 1 };
                is_float = true;
                break;
            }
            let current_byte = read_byte(scan_index);
            if current_byte.is_ascii_digit() {
                int_magnitude = int_magnitude
                    .wrapping_mul(10)
                    .wrapping_add(u64::from(current_byte - b'0'));
                digit_count += 1;
                scan_index += 1;
                continue;
            }
            if current_byte == b'.' {
                is_float = true;
            } else if matches!(current_byte, b'e' | b'E') {
                let mut exponent_index = scan_index + 1;
                if matches!(read_byte(exponent_index), b'-' | b'+') {
                    exponent_index += 1;
                }
                if read_byte(exponent_index).is_ascii_digit() {
                    is_float = true;
                }
            }
            break;
        }
        if !is_float && digit_count == MAX_LONG_LENGTH - 1 {
            let digit_slice = &string_byte_slice[scan_index - digit_count..scan_index];
            let is_too_big = digit_slice > LONG_MIN_DIGIT_TEXT
                || (digit_slice == LONG_MIN_DIGIT_TEXT && !is_negative);
            if is_too_big {
                is_float = true;
                overflow_sign = if is_negative { -1 } else { 1 };
            }
        }
    } else if read_byte(scan_index) == b'.' && read_byte(scan_index + 1).is_ascii_digit() {
        is_float = true;
    } else {
        return None;
    }

    let numeric_value = if is_float {
        let (float_value, float_end) = parse_float_prefix(&string_byte_slice[start_index..]);
        scan_index = start_index + float_end;
        NumericValue::Float(float_value)
    } else {
        let signed_value = if is_negative {
            (int_magnitude as i64).wrapping_neg()
        } else {
            int_magnitude as i64
        };
        NumericValue::Int(signed_value)
    };

    let mut has_trailing_data = false;
    if scan_index != string_byte_slice.len() {
        let mut end_index = scan_index;
        while end_index < string_byte_slice.len() && is_numeric_space(string_byte_slice[end_index])
        {
            end_index += 1;
        }
        if end_index != string_byte_slice.len() {
            if !allow_trailing_data {
                return None;
            }
            has_trailing_data = true;
        }
    }
    Some(NumericParse {
        numeric_value,
        overflow_sign,
        has_trailing_data,
    })
}

/// Reads the longest float at the start of `text_byte_slice` (an optional sign,
/// digits with an optional `.`, and an optional exponent), like
/// `zend_strtod()`. Returns the value and how many bytes it used; `(0.0,
/// 0)` when there is no number.
pub fn parse_float_prefix(text_byte_slice: &[u8]) -> (f64, usize) {
    let read_byte = |byte_index: usize| text_byte_slice.get(byte_index).copied().unwrap_or(0);
    let mut scan_index = 0;
    if matches!(read_byte(scan_index), b'-' | b'+') {
        scan_index += 1;
    }
    let mantissa_start = scan_index;
    while read_byte(scan_index).is_ascii_digit() {
        scan_index += 1;
    }
    let mut digit_count = scan_index - mantissa_start;
    if read_byte(scan_index) == b'.' {
        let fraction_start = scan_index + 1;
        let mut fraction_end = fraction_start;
        while read_byte(fraction_end).is_ascii_digit() {
            fraction_end += 1;
        }
        digit_count += fraction_end - fraction_start;
        if digit_count > 0 {
            scan_index = fraction_end;
        }
    }
    if digit_count == 0 {
        return (0.0, 0);
    }
    if matches!(read_byte(scan_index), b'e' | b'E') {
        let mut exponent_index = scan_index + 1;
        if matches!(read_byte(exponent_index), b'-' | b'+') {
            exponent_index += 1;
        }
        if read_byte(exponent_index).is_ascii_digit() {
            while read_byte(exponent_index).is_ascii_digit() {
                exponent_index += 1;
            }
            scan_index = exponent_index;
        }
    }
    // The bytes are ASCII digits, signs, '.' and 'e', so this is valid
    // UTF-8, and Rust's parser rounds correctly, as zend_strtod does.
    let number_text = std::str::from_utf8(&text_byte_slice[..scan_index]).unwrap_or("0");
    let parsed_value = number_text
        .trim_end_matches('.')
        .parse::<f64>()
        .or_else(|_| {
            number_text
                .replace(".e", "e")
                .replace(".E", "E")
                .parse::<f64>()
        })
        .unwrap_or(0.0);
    (parsed_value, scan_index)
}

/// The whitespace PHP allows around numeric strings: space, `\t`, `\n`,
/// `\r`, `\v` and `\f`.
pub fn is_numeric_space(current_byte: u8) -> bool {
    matches!(current_byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_full_number(text_slice: &str) -> Option<NumericValue> {
        parse_numeric_string(text_slice.as_bytes(), false)
            .map(|numeric_parse| numeric_parse.numeric_value)
    }

    #[test]
    fn test_integer_string() {
        assert_eq!(read_full_number("42"), Some(NumericValue::Int(42)));
        assert_eq!(read_full_number("-7"), Some(NumericValue::Int(-7)));
        assert_eq!(read_full_number("+3"), Some(NumericValue::Int(3)));
        assert_eq!(read_full_number("007"), Some(NumericValue::Int(7)));
        assert_eq!(read_full_number(" \t\n1 \n"), Some(NumericValue::Int(1)));
        assert_eq!(
            read_full_number("-9223372036854775808"),
            Some(NumericValue::Int(i64::MIN))
        );
        assert_eq!(
            read_full_number("9223372036854775807"),
            Some(NumericValue::Int(i64::MAX))
        );
    }

    #[test]
    fn test_float_string() {
        assert_eq!(read_full_number("1.5"), Some(NumericValue::Float(1.5)));
        assert_eq!(read_full_number(".5"), Some(NumericValue::Float(0.5)));
        assert_eq!(read_full_number("5."), Some(NumericValue::Float(5.0)));
        assert_eq!(read_full_number("1e3"), Some(NumericValue::Float(1000.0)));
        assert_eq!(read_full_number("-1E-2"), Some(NumericValue::Float(-0.01)));
    }

    #[test]
    fn test_int_overflow() {
        let numeric_parse = parse_numeric_string(b"9223372036854775808", false).unwrap();
        assert_eq!(
            numeric_parse.numeric_value,
            NumericValue::Float(9223372036854775808.0)
        );
        assert_eq!(numeric_parse.overflow_sign, 1);
        let numeric_parse = parse_numeric_string(b"-99999999999999999999", false).unwrap();
        assert_eq!(numeric_parse.overflow_sign, -1);
    }

    #[test]
    fn test_non_numeric_string() {
        for text_slice in [
            "", " ", "abc", "0x1A", "1_000", "-", ".", "1e", "1 2", "1\0",
        ] {
            assert_eq!(read_full_number(text_slice), None, "{text_slice:?}");
        }
    }

    #[test]
    fn test_leading_numeric_string() {
        let numeric_parse = parse_numeric_string(b"12abc", true).unwrap();
        assert_eq!(numeric_parse.numeric_value, NumericValue::Int(12));
        assert!(numeric_parse.has_trailing_data);
        let numeric_parse = parse_numeric_string(b"1e5x", true).unwrap();
        assert_eq!(numeric_parse.numeric_value, NumericValue::Float(100000.0));
        let numeric_parse = parse_numeric_string(b"1e", true).unwrap();
        assert_eq!(numeric_parse.numeric_value, NumericValue::Int(1));
        assert!(numeric_parse.has_trailing_data);
    }
}
