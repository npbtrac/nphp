//! Printing floats exactly as PHP does.
//!
//! PHP prints a float in one of two ways, chosen by an INI setting:
//!
//! - `echo`, string conversion and string concatenation use `precision`
//!   (default 14): the float rounded to that many significant digits, so
//!   `0.1 + 0.2` prints `0.3`;
//! - `var_dump`, `var_export`, `json_encode` and `serialize` use
//!   `serialize_precision` (default -1): the shortest digits that read back
//!   as the same float, so `0.1 + 0.2` prints `0.30000000000000004`.
//!
//! Both then use the same layout (php-src's `zend_gcvt()`): plain digits
//! (`1500`, `0.0001`), or exponent form (`1.0E+25`, `1.0E-5`) when the
//! number is very large or very small.

/// Formats `float_value` with `precision` significant digits, or with the
/// shortest round-trip digits when `precision` is negative (`-1`). A
/// `precision` of 0 is read as 1, as PHP does.
pub fn format_float(float_value: f64, precision: i32) -> String {
    if float_value.is_nan() {
        return "NAN".to_string();
    }
    if float_value.is_infinite() {
        return if float_value < 0.0 { "-INF" } else { "INF" }.to_string();
    }
    let (digit_text, decimal_point, max_digit_count) = if precision < 0 {
        let (digit_text, decimal_point) = find_shortest_digit_items(float_value.abs());
        (digit_text, decimal_point, 17)
    } else {
        let digit_count = precision.max(1);
        let (digit_text, decimal_point) =
            find_rounded_digit_items(float_value.abs(), digit_count as usize);
        (digit_text, decimal_point, digit_count)
    };
    layout_float_digit_items(
        float_value.is_sign_negative(),
        &digit_text,
        decimal_point,
        max_digit_count,
    )
}

/// Formats a float for `var_export`/`var_dump`-style output with
/// `serialize_precision`, adding `.0` to whole numbers (`1.0`, not `1`),
/// like php-src's `smart_str_append_double(..., zero_fraction = true)`.
pub fn format_float_with_zero_fraction(float_value: f64, precision: i32) -> String {
    let mut float_text = format_float(float_value, precision);
    if float_value.is_finite() && !float_text.contains('.') {
        float_text.push_str(".0");
    }
    float_text
}

/// The shortest digits that read back as `positive_value` (dtoa mode 0),
/// and where the decimal point goes: the value is `0.DIGITS × 10^point`.
fn find_shortest_digit_items(positive_value: f64) -> (String, i32) {
    split_scientific_text(&format!("{positive_value:e}"))
}

/// `digit_count` significant digits, correctly rounded, with trailing
/// zeros removed (dtoa mode 2).
fn find_rounded_digit_items(positive_value: f64, digit_count: usize) -> (String, i32) {
    split_scientific_text(&format!("{positive_value:.prec$e}", prec = digit_count - 1))
}

/// Splits Rust's `1.2345e14` into the digits `12345` and the decimal point
/// position `15`; trailing zeros are dropped, and zero is `("0", 1)`.
fn split_scientific_text(scientific_text: &str) -> (String, i32) {
    let (mantissa_text, exponent_text) = scientific_text
        .split_once('e')
        .expect("Rust's {:e} output has an exponent");
    let exponent_value: i32 = exponent_text.parse().expect("the exponent is a number");
    let mut digit_text: String = mantissa_text
        .chars()
        .filter(|mantissa_char| *mantissa_char != '.')
        .collect();
    while digit_text.len() > 1 && digit_text.ends_with('0') {
        digit_text.pop();
    }
    if digit_text == "0" {
        return (digit_text, 1);
    }
    (digit_text, exponent_value + 1)
}

/// php-src's `zend_gcvt()` layout.
fn layout_float_digit_items(
    is_negative: bool,
    digit_text: &str,
    decimal_point: i32,
    max_digit_count: i32,
) -> String {
    let mut output_text = String::new();
    if is_negative {
        output_text.push('-');
    }
    if (decimal_point >= 0 && decimal_point > max_digit_count) || decimal_point < -3 {
        // Exponent form: 1.2345E+13, 1.0E-5.
        let exponent_value = decimal_point - 1;
        output_text.push_str(&digit_text[..1]);
        output_text.push('.');
        if digit_text.len() == 1 {
            output_text.push('0');
        } else {
            output_text.push_str(&digit_text[1..]);
        }
        output_text.push('E');
        output_text.push(if exponent_value < 0 { '-' } else { '+' });
        output_text.push_str(&exponent_value.abs().to_string());
    } else if decimal_point < 0 {
        // 0.000ddd
        output_text.push_str("0.");
        for _ in decimal_point..0 {
            output_text.push('0');
        }
        output_text.push_str(digit_text);
    } else {
        let point_index = decimal_point as usize;
        if digit_text.len() <= point_index {
            output_text.push_str(digit_text);
            for _ in digit_text.len()..point_index {
                output_text.push('0');
            }
        } else {
            if point_index == 0 {
                output_text.push('0');
            } else {
                output_text.push_str(&digit_text[..point_index]);
            }
            output_text.push('.');
            output_text.push_str(&digit_text[point_index..]);
        }
    }
    output_text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_echo_precision() {
        for (float_value, expected_text) in [
            (1e15, "1.0E+15"),
            (1e14, "1.0E+14"),
            (123456789012345.0, "1.2345678901234E+14"),
            (1234567890123456.0, "1.2345678901235E+15"),
            (0.1 + 0.2, "0.3"),
            (0.0001, "0.0001"),
            (0.00001, "1.0E-5"),
            (0.0001234, "0.0001234"),
            (-0.0, "-0"),
            (1.0, "1"),
            (100.0, "100"),
            (1e100, "1.0E+100"),
            (2.5e-300, "2.5E-300"),
            (f64::INFINITY, "INF"),
            (f64::NEG_INFINITY, "-INF"),
            (f64::NAN, "NAN"),
            (0.5, "0.5"),
            (-1.5, "-1.5"),
        ] {
            assert_eq!(
                format_float(float_value, 14),
                expected_text,
                "{float_value:e}"
            );
        }
    }

    #[test]
    fn test_serialize_precision() {
        for (float_value, expected_text) in [
            (1e15, "1000000000000000.0"),
            (1e14, "100000000000000.0"),
            (0.1 + 0.2, "0.30000000000000004"),
            (1e-5, "1.0E-5"),
            (-0.0, "-0.0"),
            (1.0, "1.0"),
            (1e100, "1.0E+100"),
            (9.223372036854776e18, "9.223372036854776E+18"),
        ] {
            assert_eq!(
                format_float_with_zero_fraction(float_value, -1),
                expected_text,
                "{float_value:e}"
            );
        }
    }
}
