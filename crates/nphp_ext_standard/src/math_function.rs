//! Math functions: rounding, `min()`/`max()`, bases, trigonometry.

use nphp_ext_api::{
    ArithmeticOperator, NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpValue,
    make_string_value,
};

/// `PHP_ROUND_HALF_UP` and friends, and the other `RoundingMode` cases.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RoundingKind {
    HalfAwayFromZero,
    HalfTowardsZero,
    HalfEven,
    HalfOdd,
    TowardsZero,
    AwayFromZero,
    NegativeInfinity,
    PositiveInfinity,
}

impl RoundingKind {
    fn from_mode_number(mode_number: i64) -> Option<Self> {
        Some(match mode_number {
            1 => RoundingKind::HalfAwayFromZero,
            2 => RoundingKind::HalfTowardsZero,
            3 => RoundingKind::HalfEven,
            4 => RoundingKind::HalfOdd,
            _ => return None,
        })
    }

    fn from_case_name(case_name: &[u8]) -> Option<Self> {
        Some(match case_name {
            b"HalfAwayFromZero" => RoundingKind::HalfAwayFromZero,
            b"HalfTowardsZero" => RoundingKind::HalfTowardsZero,
            b"HalfEven" => RoundingKind::HalfEven,
            b"HalfOdd" => RoundingKind::HalfOdd,
            b"TowardsZero" => RoundingKind::TowardsZero,
            b"AwayFromZero" => RoundingKind::AwayFromZero,
            b"NegativeInfinity" => RoundingKind::NegativeInfinity,
            b"PositiveInfinity" => RoundingKind::PositiveInfinity,
            _ => return None,
        })
    }
}

/// `10 ** power` as php-src's `php_intpow10()` computes it.
fn compute_power_of_ten(power: i32) -> f64 {
    const POWER_ITEMS: [f64; 23] = [
        1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16,
        1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
    ];
    if !(0..=22).contains(&power) {
        return 10f64.powi(power);
    }
    POWER_ITEMS[power as usize]
}

/// `round()` with PHP's half-up mode number (1 to 4).
pub fn round_float_value(float_value: f64, decimal_places: i32, mode_number: i64) -> f64 {
    round_with_kind(
        float_value,
        decimal_places,
        RoundingKind::from_mode_number(mode_number).unwrap_or(RoundingKind::HalfAwayFromZero),
    )
}

/// php-src's `_php_math_round()` (PHP 8.4): the value is split at the
/// rounding position, and the edge between the two candidates is computed
/// the same way, so `round(1.005, 2)` is 1.01.
pub fn round_with_kind(float_value: f64, decimal_places: i32, rounding_kind: RoundingKind) -> f64 {
    if !float_value.is_finite() || float_value == 0.0 {
        return float_value;
    }
    let decimal_places = decimal_places.max(i32::MIN + 1);
    let exponent_value = compute_power_of_ten(decimal_places.abs());
    let scale_value = |integer_value: f64| {
        if decimal_places > 0 {
            integer_value / exponent_value
        } else {
            integer_value * exponent_value
        }
    };
    let scaled_value = if decimal_places > 0 {
        float_value * exponent_value
    } else {
        float_value / exponent_value
    };
    let (mut integer_value, next_value) = if float_value >= 0.0 {
        let integer_value = scaled_value.floor();
        (integer_value, integer_value + 1.0)
    } else {
        let integer_value = scaled_value.ceil();
        (integer_value, integer_value - 1.0)
    };
    if scale_value(next_value) == float_value {
        integer_value = next_value;
    }
    if integer_value.abs() >= 1e16 {
        return float_value;
    }
    let value_magnitude = float_value.abs();
    let basic_edge = scale_value(integer_value + 0.5f64.copysign(integer_value)).abs();
    let zero_edge = scale_value(integer_value).abs();
    let away_value = integer_value + 1f64.copysign(integer_value);
    integer_value = match rounding_kind {
        RoundingKind::HalfAwayFromZero => {
            if value_magnitude >= basic_edge {
                away_value
            } else {
                integer_value
            }
        }
        RoundingKind::HalfTowardsZero => {
            if value_magnitude > basic_edge {
                away_value
            } else {
                integer_value
            }
        }
        RoundingKind::HalfEven | RoundingKind::HalfOdd => {
            if value_magnitude > basic_edge {
                away_value
            } else if value_magnitude == basic_edge {
                let is_even = integer_value % 2.0 == 0.0;
                if is_even == (rounding_kind == RoundingKind::HalfEven) {
                    integer_value
                } else {
                    away_value
                }
            } else {
                integer_value
            }
        }
        RoundingKind::PositiveInfinity => {
            if float_value > 0.0 && value_magnitude > zero_edge {
                integer_value + 1.0
            } else {
                integer_value
            }
        }
        RoundingKind::NegativeInfinity => {
            if float_value < 0.0 && value_magnitude > zero_edge {
                integer_value - 1.0
            } else {
                integer_value
            }
        }
        RoundingKind::TowardsZero => integer_value,
        RoundingKind::AwayFromZero => {
            if value_magnitude > zero_edge {
                away_value
            } else {
                integer_value
            }
        }
    };
    if decimal_places.abs() < 23 {
        return scale_value(integer_value);
    }
    let rounded_text = format!("{integer_value:15.0}e{}", -decimal_places);
    rounded_text
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|rounded_value| rounded_value.is_finite())
        .unwrap_or(float_value)
}

/// A number argument (`int|float`) as a float.
fn read_number_argument(native_context: &mut dyn NativeContext, parameter_index: usize) -> f64 {
    native_context.read_float_argument(parameter_index)
}

/// `round(int|float $num, int $precision = 0, int|RoundingMode $mode = RoundingMode::HalfAwayFromZero): float`
pub fn run_round(native_context: &mut dyn NativeContext) -> NativeResult {
    let number_value = native_context.read_argument(0);
    let decimal_places = native_context
        .read_int_argument(1)
        .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    let rounding_kind = match native_context.read_argument(2) {
        PhpValue::Int(mode_number) => RoundingKind::from_mode_number(mode_number),
        PhpValue::Object(case_object) => match case_object.read_property(&"name".into()) {
            Some(PhpValue::String(case_name)) => {
                RoundingKind::from_case_name(case_name.get_byte_slice())
            }
            _ => None,
        },
        _ => Some(RoundingKind::HalfAwayFromZero),
    };
    let Some(rounding_kind) = rounding_kind else {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "mode",
            "must be a valid rounding mode (RoundingMode::*)",
        ));
    };
    Ok(PhpValue::Float(match number_value {
        PhpValue::Int(int_value) if decimal_places >= 0 => int_value as f64,
        PhpValue::Int(int_value) => {
            round_with_kind(int_value as f64, decimal_places, rounding_kind)
        }
        PhpValue::Float(float_value) => round_with_kind(float_value, decimal_places, rounding_kind),
        _ => 0.0,
    }))
}

pub fn run_floor(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Float(
        read_number_argument(native_context, 0).floor(),
    ))
}

pub fn run_ceil(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Float(
        read_number_argument(native_context, 0).ceil(),
    ))
}

pub fn run_abs(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(match native_context.read_argument(0) {
        PhpValue::Int(i64::MIN) => PhpValue::Float(-(i64::MIN as f64)),
        PhpValue::Int(int_value) => PhpValue::Int(int_value.abs()),
        PhpValue::Float(float_value) => PhpValue::Float(float_value.abs()),
        other_value => other_value,
    })
}

/// `max()` and `min()`: of an array, or of the arguments. The first of
/// equal values wins.
fn find_extreme(native_context: &mut dyn NativeContext, want_maximum: bool) -> NativeResult {
    let first_value = native_context.read_argument(0);
    let PhpValue::Array(rest_array) = native_context.read_argument(1) else {
        return Ok(PhpValue::Null);
    };
    let candidate_items: Vec<PhpValue> = if rest_array.is_empty() {
        let PhpValue::Array(value_array) = first_value else {
            return Err(native_context.create_argument_error(
                "TypeError",
                1,
                "value",
                &format!(
                    "must be of type array, {} given",
                    first_value.get_type_name()
                ),
            ));
        };
        if value_array.is_empty() {
            return Err(native_context.create_argument_error(
                "ValueError",
                1,
                "value",
                "must contain at least one element",
            ));
        }
        value_array
            .iterate_entry_items()
            .map(|(_, element_value)| element_value.resolve_reference())
            .collect()
    } else {
        std::iter::once(first_value)
            .chain(
                rest_array
                    .iterate_entry_items()
                    .map(|(_, element_value)| element_value.resolve_reference()),
            )
            .collect()
    };
    let mut best_value = candidate_items[0].clone();
    for candidate_value in &candidate_items[1..] {
        let compare_result = native_context.compare_values(candidate_value, &best_value);
        if (want_maximum && compare_result > 0) || (!want_maximum && compare_result < 0) {
            best_value = candidate_value.clone();
        }
    }
    Ok(best_value)
}

pub fn run_max(native_context: &mut dyn NativeContext) -> NativeResult {
    find_extreme(native_context, true)
}

pub fn run_min(native_context: &mut dyn NativeContext) -> NativeResult {
    find_extreme(native_context, false)
}

pub fn run_pow(native_context: &mut dyn NativeContext) -> NativeResult {
    let base_value = native_context.read_argument(0);
    let exponent_value = native_context.read_argument(1);
    native_context.apply_arithmetic(ArithmeticOperator::Power, &base_value, &exponent_value)
}

pub fn run_intdiv(native_context: &mut dyn NativeContext) -> NativeResult {
    let dividend_value = native_context.read_int_argument(0);
    let divisor_value = native_context.read_int_argument(1);
    if divisor_value == 0 {
        return Err(NativeError::create_throw(
            "DivisionByZeroError",
            "Division by zero",
        ));
    }
    if divisor_value == -1 && dividend_value == i64::MIN {
        return Err(NativeError::create_throw(
            "ArithmeticError",
            "Division of PHP_INT_MIN by -1 is not an integer",
        ));
    }
    Ok(PhpValue::Int(dividend_value / divisor_value))
}

pub fn run_fmod(native_context: &mut dyn NativeContext) -> NativeResult {
    let dividend_value = native_context.read_float_argument(0);
    let divisor_value = native_context.read_float_argument(1);
    Ok(PhpValue::Float(dividend_value % divisor_value))
}

pub fn run_fdiv(native_context: &mut dyn NativeContext) -> NativeResult {
    let dividend_value = native_context.read_float_argument(0);
    let divisor_value = native_context.read_float_argument(1);
    Ok(PhpValue::Float(dividend_value / divisor_value))
}

/// A one-argument float function (`sqrt()`, `sin()`, ...).
macro_rules! define_float_function {
    ($($function_name:ident => $float_method:ident),* $(,)?) => {
        $(
            pub fn $function_name(native_context: &mut dyn NativeContext) -> NativeResult {
                Ok(PhpValue::Float(native_context.read_float_argument(0).$float_method()))
            }
        )*
    };
}

define_float_function! {
    run_sqrt => sqrt,
    run_exp => exp,
    run_expm1 => exp_m1,
    run_log10 => log10,
    run_log2 => log2,
    run_log1p => ln_1p,
    run_sin => sin,
    run_cos => cos,
    run_tan => tan,
    run_asin => asin,
    run_acos => acos,
    run_atan => atan,
    run_sinh => sinh,
    run_cosh => cosh,
    run_tanh => tanh,
    run_asinh => asinh,
    run_acosh => acosh,
    run_atanh => atanh,
    run_deg2rad => to_radians,
    run_rad2deg => to_degrees,
}

/// `log(float $num, float $base = M_E): float`
pub fn run_log(native_context: &mut dyn NativeContext) -> NativeResult {
    let number_value = native_context.read_float_argument(0);
    if !native_context.is_argument_passed(1) {
        return Ok(PhpValue::Float(number_value.ln()));
    }
    let log_base = native_context.read_float_argument(1);
    if log_base == 2.0 {
        return Ok(PhpValue::Float(number_value.log2()));
    }
    if log_base == 10.0 {
        return Ok(PhpValue::Float(number_value.log10()));
    }
    if log_base == 1.0 {
        return Ok(PhpValue::Float(f64::NAN));
    }
    if log_base <= 0.0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "base",
            "must be greater than 0",
        ));
    }
    Ok(PhpValue::Float(number_value.ln() / log_base.ln()))
}

pub fn run_atan2(native_context: &mut dyn NativeContext) -> NativeResult {
    let y_value = native_context.read_float_argument(0);
    let x_value = native_context.read_float_argument(1);
    Ok(PhpValue::Float(y_value.atan2(x_value)))
}

pub fn run_hypot(native_context: &mut dyn NativeContext) -> NativeResult {
    let x_value = native_context.read_float_argument(0);
    let y_value = native_context.read_float_argument(1);
    Ok(PhpValue::Float(x_value.hypot(y_value)))
}

pub fn run_pi(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Float(std::f64::consts::PI))
}

pub fn run_is_nan(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        native_context.read_float_argument(0).is_nan(),
    ))
}

pub fn run_is_finite(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        native_context.read_float_argument(0).is_finite(),
    ))
}

pub fn run_is_infinite(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        native_context.read_float_argument(0).is_infinite(),
    ))
}

/// The digits of a number in `number_base`, ignoring other characters
/// (with a deprecation), as `bindec()` and friends read them. Returns an
/// int, or a float when it doesn't fit.
fn read_base_digits(
    native_context: &mut dyn NativeContext,
    digit_bytes: &[u8],
    number_base: u32,
) -> PhpValue {
    let mut int_value: i64 = 0;
    let mut float_value: f64 = 0.0;
    let mut is_float = false;
    let mut has_invalid = false;
    // A prefix (`0x`, `0o`, `0b`) is allowed and skipped.
    let digit_bytes = match (number_base, digit_bytes) {
        (16, [b'0', b'x' | b'X', rest_bytes @ ..])
        | (8, [b'0', b'o' | b'O', rest_bytes @ ..])
        | (2, [b'0', b'b' | b'B', rest_bytes @ ..]) => rest_bytes,
        _ => digit_bytes,
    };
    for digit_byte in digit_bytes {
        let Some(digit_value) = (*digit_byte as char)
            .to_digit(36)
            .filter(|digit_value| *digit_value < number_base)
        else {
            has_invalid = true;
            continue;
        };
        if !is_float {
            match int_value
                .checked_mul(i64::from(number_base))
                .and_then(|shifted_value| shifted_value.checked_add(i64::from(digit_value)))
            {
                Some(next_value) => {
                    int_value = next_value;
                    continue;
                }
                None => {
                    is_float = true;
                    float_value = int_value as f64;
                }
            }
        }
        float_value = float_value * f64::from(number_base) + f64::from(digit_value);
    }
    if has_invalid {
        native_context.report_diagnostic(
            nphp_ext_api::DiagnosticLevel::Deprecated,
            "Invalid characters passed for attempted conversion, these have been ignored"
                .to_string(),
        );
    }
    if is_float {
        PhpValue::Float(float_value)
    } else {
        PhpValue::Int(int_value)
    }
}

pub fn run_bindec(native_context: &mut dyn NativeContext) -> NativeResult {
    let digit_text = native_context.read_string_argument(0);
    Ok(read_base_digits(
        native_context,
        digit_text.get_byte_slice(),
        2,
    ))
}

pub fn run_hexdec(native_context: &mut dyn NativeContext) -> NativeResult {
    let digit_text = native_context.read_string_argument(0);
    Ok(read_base_digits(
        native_context,
        digit_text.get_byte_slice(),
        16,
    ))
}

pub fn run_octdec(native_context: &mut dyn NativeContext) -> NativeResult {
    let digit_text = native_context.read_string_argument(0);
    Ok(read_base_digits(
        native_context,
        digit_text.get_byte_slice(),
        8,
    ))
}

fn format_unsigned_base(int_value: i64, number_base: u32) -> String {
    let mut unsigned_value = int_value as u64;
    if unsigned_value == 0 {
        return "0".to_string();
    }
    let mut digit_items = Vec::new();
    while unsigned_value > 0 {
        let digit_value = (unsigned_value % u64::from(number_base)) as u32;
        digit_items.push(std::char::from_digit(digit_value, 36).unwrap_or('0'));
        unsigned_value /= u64::from(number_base);
    }
    digit_items.iter().rev().collect()
}

pub fn run_decbin(native_context: &mut dyn NativeContext) -> NativeResult {
    let int_value = native_context.read_int_argument(0);
    Ok(PhpValue::from(format_unsigned_base(int_value, 2).as_str()))
}

pub fn run_dechex(native_context: &mut dyn NativeContext) -> NativeResult {
    let int_value = native_context.read_int_argument(0);
    Ok(PhpValue::from(format_unsigned_base(int_value, 16).as_str()))
}

pub fn run_decoct(native_context: &mut dyn NativeContext) -> NativeResult {
    let int_value = native_context.read_int_argument(0);
    Ok(PhpValue::from(format_unsigned_base(int_value, 8).as_str()))
}

/// `base_convert(string $num, int $from_base, int $to_base): string`
pub fn run_base_convert(native_context: &mut dyn NativeContext) -> NativeResult {
    let digit_text = native_context.read_string_argument(0);
    let from_base = native_context.read_int_argument(1);
    let to_base = native_context.read_int_argument(2);
    if !(2..=36).contains(&from_base) {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "from_base",
            "must be between 2 and 36 (inclusive)",
        ));
    }
    if !(2..=36).contains(&to_base) {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "to_base",
            "must be between 2 and 36 (inclusive)",
        ));
    }
    let lower_digits = digit_text.get_byte_slice().to_ascii_lowercase();
    let number_value = read_base_digits(native_context, &lower_digits, from_base as u32);
    Ok(match number_value {
        PhpValue::Int(int_value) => {
            PhpValue::from(format_unsigned_base(int_value, to_base as u32).as_str())
        }
        PhpValue::Float(mut float_value) => {
            // Too big for an int: the digits of the float.
            let mut digit_items = Vec::new();
            loop {
                let digit_value = (float_value % to_base as f64) as u32;
                digit_items.push(std::char::from_digit(digit_value, 36).unwrap_or('0'));
                float_value = (float_value / to_base as f64).floor();
                if float_value < 1.0 {
                    break;
                }
            }
            PhpValue::from(digit_items.iter().rev().collect::<String>().as_str())
        }
        _ => make_string_value(b"0"),
    })
}
