//! Int arithmetic that overflows into floats, as in PHP.
//!
//! `PHP_INT_MAX + 1` is not an error and doesn't wrap around: the result
//! becomes a float, `9.2233720368547758E+18`. These helpers do the same
//! for `+`, `-` and `*` on two ints.

use crate::php_value::PhpValue;

/// `$left + $right` for two ints.
pub fn add_int_values(left_int: i64, right_int: i64) -> PhpValue {
    match left_int.checked_add(right_int) {
        Some(sum_value) => PhpValue::Int(sum_value),
        None => PhpValue::Float(left_int as f64 + right_int as f64),
    }
}

/// `$left - $right` for two ints.
pub fn subtract_int_values(left_int: i64, right_int: i64) -> PhpValue {
    match left_int.checked_sub(right_int) {
        Some(difference_value) => PhpValue::Int(difference_value),
        None => PhpValue::Float(left_int as f64 - right_int as f64),
    }
}

/// `$left * $right` for two ints.
pub fn multiply_int_values(left_int: i64, right_int: i64) -> PhpValue {
    match left_int.checked_mul(right_int) {
        Some(product_value) => PhpValue::Int(product_value),
        // php-src's ZEND_SIGNED_MULTIPLY_LONG uses a long double product
        // where available; the double product gives the same float for
        // every overflowing pair of 64-bit ints.
        None => PhpValue::Float(left_int as f64 * right_int as f64),
    }
}

/// `-$value` for an int: `-PHP_INT_MIN` overflows into a float.
pub fn negate_int_value(int_value: i64) -> PhpValue {
    match int_value.checked_neg() {
        Some(negated_value) => PhpValue::Int(negated_value),
        None => PhpValue::Float(-(int_value as f64)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_float(php_value: PhpValue) -> f64 {
        match php_value {
            PhpValue::Float(float_value) => float_value,
            other_value => panic!("expected a float, got {other_value:?}"),
        }
    }

    #[test]
    fn test_overflow_to_float() {
        assert_eq!(
            read_float(add_int_values(i64::MAX, 1)),
            9.223372036854776e18
        );
        assert_eq!(
            read_float(subtract_int_values(i64::MIN, 1)),
            -9.223372036854776e18
        );
        assert_eq!(
            read_float(multiply_int_values(i64::MAX, 2)),
            1.8446744073709552e19
        );
        assert_eq!(read_float(negate_int_value(i64::MIN)), 9.223372036854776e18);
        assert!(matches!(add_int_values(1, 2), PhpValue::Int(3)));
    }
}
